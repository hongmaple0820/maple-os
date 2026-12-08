import http from "node:http";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, it } from "node:test";
import {
  DaemonAlreadyRunningError,
  WHATWG_BAD_PORTS,
  isFetchSafePort,
  listenAvoidingBadPorts,
  readDaemonLock,
  startDaemon,
} from "../src/index.mjs";

const activeDaemons = [];
const tempDirs = [];

function makeTempHome() {
  const dir = mkdtempSync(path.join(os.tmpdir(), "magpie-deck-server-test-"));
  tempDirs.push(dir);
  return dir;
}

afterEach(async () => {
  while (activeDaemons.length > 0) {
    const d = activeDaemons.pop();
    await d.stop().catch(() => {});
  }
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    rmSync(dir, { recursive: true, force: true });
  }
});

async function apiJson(daemon, routePath, { method = "GET", body, token = daemon.token, authMode = "bearer" } = {}) {
  const headers = {};
  if (token) {
    if (authMode === "bearer") headers.Authorization = `Bearer ${token}`;
    else if (authMode === "x-magpie") headers["x-magpie-token"] = token;
  }
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  const res = await fetch(`${daemon.baseUrl}${routePath}`, {
    method,
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  const data = await res.json();
  return { status: res.status, data };
}

describe("daemon HTTP + Auth + SSE + ApprovalGate", () => {
  it("enforces local IPC token auth while keeping /health public and token-free", async () => {
    const homeDir = makeTempHome();
    const daemon = await startDaemon({ homeDir, port: 0 });
    activeDaemons.push(daemon);

    // Public /health works without token and never leaks token
    const healthRes = await fetch(`${daemon.baseUrl}/health`);
    assert.equal(healthRes.status, 200);
    const health = await healthRes.json();
    assert.equal(health.ok, true);
    assert.equal(health.version, "0.1.0");
    assert.equal(health.pid, process.pid);
    assert.equal(health.environmentId, daemon.environmentId);
    assert.equal(JSON.stringify(health).includes(daemon.token), false);

    // Protected /api/* rejects missing & wrong tokens
    const noToken = await apiJson(daemon, "/api/sessions", { token: "" });
    assert.equal(noToken.status, 401);
    assert.equal(noToken.data.code, "UNAUTHORIZED");

    const badToken = await apiJson(daemon, "/api/sessions", { token: "wrong-token" });
    assert.equal(badToken.status, 401);

    // Accepts both Authorization: Bearer and x-magpie-token
    const bearerOk = await apiJson(daemon, "/api/sessions", { authMode: "bearer" });
    assert.equal(bearerOk.status, 200);
    assert.equal(bearerOk.data.ok, true);

    const headerOk = await apiJson(daemon, "/api/sessions", { authMode: "x-magpie" });
    assert.equal(headerOk.status, 200);
    assert.equal(headerOk.data.ok, true);

    // Dual-start on same MAGPIE_DECK_HOME throws DaemonAlreadyRunningError
    await assert.rejects(
      () => startDaemon({ homeDir, port: 0 }),
      (err) => err instanceof DaemonAlreadyRunningError,
    );

    // Clean stop removes daemon.lock
    assert.ok(readDaemonLock(homeDir));
    await daemon.stop();
    assert.equal(existsSync(daemon.lockPath), false);
  });

  it("streams SSE ready + live domain events and cleans up disconnected clients", async () => {
    const homeDir = makeTempHome();
    const daemon = await startDaemon({ homeDir, port: 0 });
    activeDaemons.push(daemon);

    const controller = new AbortController();
    const sseRes = await fetch(`${daemon.baseUrl}/api/events`, {
      headers: { Authorization: `Bearer ${daemon.token}` },
      signal: controller.signal,
    });
    assert.equal(sseRes.status, 200);
    assert.match(sseRes.headers.get("content-type") ?? "", /text\/event-stream/);

    const reader = sseRes.body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";

    async function readUntil(predicate, timeoutMs = 3000) {
      const deadline = Date.now() + timeoutMs;
      while (!predicate(buffer)) {
        if (Date.now() > deadline) {
          throw new Error(`Timed out waiting for SSE event. Buffer so far:\n${buffer}`);
        }
        const chunk = await reader.read();
        if (chunk.done) break;
        buffer += decoder.decode(chunk.value, { stream: true });
      }
      return buffer;
    }

    await readUntil((txt) => txt.includes("event: ready"));
    assert.equal(daemon.sseClients.size, 1);

    // Trigger session.updated via POST /api/sessions
    const upRes = await apiJson(daemon, "/api/sessions", {
      method: "POST",
      body: {
        id: "sess-sse-1",
        environmentId: daemon.environmentId,
        hostLabel: "test-host",
        client: "codex",
        originMode: "attached-external",
        title: "SSE probe",
        projectPath: "/workspace/demo",
        phase: "running",
        source: { kind: "events", verified: true, observedAt: Date.now(), seq: 1 },
      },
    });
    assert.equal(upRes.status, 200);

    await readUntil((txt) => txt.includes("event: session.updated") && txt.includes("sess-sse-1"));

    // Abort client and wait briefly for server close cleanup
    controller.abort();
    await reader.cancel().catch(() => {});
    await new Promise((r) => setTimeout(r, 50));
    assert.equal(daemon.sseClients.size, 0, "disconnected SSE client must be removed");
  });

  it("enforces truth honesty on POST /api/sessions and never leaks private keys on /api/mesh", async () => {
    const homeDir = makeTempHome();
    const daemon = await startDaemon({ homeDir, port: 0 });
    activeDaemons.push(daemon);

    const bogus = await apiJson(daemon, "/api/sessions", {
      method: "POST",
      body: {
        id: "sess-mtime-bad",
        environmentId: daemon.environmentId,
        hostLabel: "test-host",
        client: "codex",
        originMode: "attached-external",
        title: "Bogus mtime",
        projectPath: "/workspace/demo",
        phase: "running",
        source: { kind: "mtime", verified: false, observedAt: Date.now() },
      },
    });
    assert.equal(bogus.status, 400);
    assert.equal(bogus.data.code, "HONESTY_VIOLATION");

    const usageRes = await apiJson(daemon, "/api/usage", {
      method: "POST",
      body: {
        sessionId: "sess-1",
        provider: "unknown-provider",
        model: "unpriced-model",
        tokensIn: 1200,
        tokensOut: 300,
      },
    });
    assert.equal(usageRes.status, 201);
    assert.equal(usageRes.data.entry.costUsd, null);
    assert.equal(usageRes.data.entry.costQuality, "unknown");

    const meshRes = await apiJson(daemon, "/api/mesh");
    assert.equal(meshRes.status, 200);
    assert.equal(meshRes.data.identity.environmentId, daemon.environmentId);
    assert.ok(meshRes.data.identity.publicKeyHex);
    assert.equal("privateKeyPem" in meshRes.data.identity, false);
  });

  it("enforces HTTP 409 concurrent fenceToken idempotency & HTTP 403 high-risk circuit breaker on /api/approvals/:askId/decide", async () => {
    const homeDir = makeTempHome();
    const daemon = await startDaemon({ homeDir, port: 0 });
    activeDaemons.push(daemon);

    // Seed parent session first (FK constraint)
    await apiJson(daemon, "/api/sessions", {
      method: "POST",
      body: {
        id: "sess-app-1",
        environmentId: daemon.environmentId,
        hostLabel: "test-host",
        client: "claude-code",
        originMode: "attached-external",
        title: "Approval test session",
        projectPath: "/workspace/demo",
        phase: "waiting",
        source: { kind: "events", verified: true, observedAt: Date.now(), seq: 1 },
      },
    });

    // 1. Low-risk ask concurrent replay -> one 200, one 409 FENCE_CONFLICT
    const lowCreate = await apiJson(daemon, "/api/approvals", {
      method: "POST",
      body: {
        askId: "ask-low-1",
        sessionId: "sess-app-1",
        toolName: "read_file",
        summary: "Read package.json",
        rawArguments: "git status",
      },
    });
    assert.equal(lowCreate.status, 201);
    const ft1 = lowCreate.data.ask.fenceToken;

    const [rA, rB] = await Promise.all([
      apiJson(daemon, "/api/approvals/ask-low-1/decide", {
        method: "POST",
        body: { fenceToken: ft1, action: "allow-once", bySurface: "vela", actorId: "watch-1" },
      }),
      apiJson(daemon, "/api/approvals/ask-low-1/decide", {
        method: "POST",
        body: { fenceToken: ft1, action: "allow-once", bySurface: "wecom", actorId: "im-1" },
      }),
    ]);

    const statuses = [rA.status, rB.status].sort((a, b) => a - b);
    assert.deepEqual(statuses, [200, 409]);
    const conflictResp = rA.status === 409 ? rA : rB;
    assert.equal(conflictResp.data.code, "FENCE_CONFLICT");

    // 2. Critical-risk ask -> wearable/IM allow returns 403 HIGH_RISK_CIRCUIT_BREAKER without consuming ask
    const critCreate = await apiJson(daemon, "/api/approvals", {
      method: "POST",
      body: {
        askId: "ask-crit-1",
        sessionId: "sess-app-1",
        toolName: "bash",
        summary: "Dangerous rm -rf",
        rawArguments: "rm -rf /tmp/sensitive-data",
      },
    });
    assert.equal(critCreate.status, 201);
    assert.equal(critCreate.data.ask.riskLevel, "critical");
    const ftCrit = critCreate.data.ask.fenceToken;

    const wearableAllow = await apiJson(daemon, "/api/approvals/ask-crit-1/decide", {
      method: "POST",
      body: { fenceToken: ftCrit, action: "allow-once", bySurface: "vela", actorId: "watch-1" },
    });
    assert.equal(wearableAllow.status, 403);
    assert.equal(wearableAllow.data.code, "HIGH_RISK_CIRCUIT_BREAKER");

    const imAllow = await apiJson(daemon, "/api/approvals/ask-crit-1/decide", {
      method: "POST",
      body: { fenceToken: ftCrit, action: "allow-always", bySurface: "wecom", actorId: "im-1" },
    });
    assert.equal(imAllow.status, 403);
    assert.equal(imAllow.data.code, "HIGH_RISK_CIRCUIT_BREAKER");

    // Ask is still pending and can be denied from IM or approved from desktop-hud
    const desktopApprove = await apiJson(daemon, "/api/approvals/ask-crit-1/decide", {
      method: "POST",
      body: { fenceToken: ftCrit, action: "deny", bySurface: "wecom", actorId: "im-1" },
    });
    assert.equal(desktopApprove.status, 200);
    assert.equal(desktopApprove.data.action, "deny");

    // Unknown askId returns 404
    const missingAsk = await apiJson(daemon, "/api/approvals/ask-missing/decide", {
      method: "POST",
      body: { fenceToken: 1, action: "deny", bySurface: "desktop-hud" },
    });
    assert.equal(missingAsk.status, 404);
    assert.equal(missingAsk.data.code, "ASK_NOT_FOUND");
  });

  it("avoids WHATWG Fetch BAD_PORTS on ephemeral bind and retries until fetch-safe port is acquired", async () => {
    assert.equal(WHATWG_BAD_PORTS.has(6000), true);
    assert.equal(isFetchSafePort(6000), false);
    assert.equal(isFetchSafePort(6665), false);
    assert.equal(isFetchSafePort(10080), false);
    assert.equal(isFetchSafePort(18080), true);

    const seenPorts = [];
    const srv = http.createServer((_req, res) => res.end("ok"));
    try {
      const chosen = await listenAvoidingBadPorts(srv, {
        host: "127.0.0.1",
        port: 0,
        isSafePort: (p) => {
          seenPorts.push(p);
          return seenPorts.length >= 3 && isFetchSafePort(p);
        },
      });
      assert.ok(seenPorts.length >= 3);
      assert.equal(isFetchSafePort(chosen), true);
      const res = await fetch(`http://127.0.0.1:${chosen}/`);
      assert.equal(res.status, 200);
    } finally {
      await new Promise((resolve) => {
        srv.closeAllConnections?.();
        srv.close(() => resolve());
      });
    }
  });

  it("tracks plugin bridge handshakes, MCP toolCall counters, and returns authenticated network-info", async () => {
    const homeDir = makeTempHome();
    const daemon = await startDaemon({ homeDir, port: 0 });
    activeDaemons.push(daemon);

    const handshake = await apiJson(daemon, "/api/bridge/handshake", {
      method: "POST",
      body: { protocolVersion: 1, clientPlugin: "magpie-hud" },
    });
    assert.equal(handshake.status, 200);

    const mcpCall = await apiJson(daemon, "/api/mcp/list_sessions", {
      method: "POST",
      body: {},
    });
    assert.equal(mcpCall.status, 200);

    const hudSnap = await apiJson(daemon, "/api/hud/snapshot");
    assert.equal(hudSnap.status, 200);
    assert.ok(Array.isArray(hudSnap.data.bridgeClients));
    const hudClient = hudSnap.data.bridgeClients.find((c) => c.clientPlugin === "magpie-hud");
    assert.ok(hudClient, "magpie-hud must appear in bridgeClients");
    assert.equal(hudClient.toolCalls, 1);
    assert.equal(hudClient.lastTool, "list_sessions");

    const netInfo = await apiJson(daemon, "/api/network-info");
    assert.equal(netInfo.status, 200);
    assert.equal(netInfo.data.ok, true);
    assert.equal(netInfo.data.port, daemon.port);
    assert.ok(Array.isArray(netInfo.data.mobileUrls));
    assert.ok(netInfo.data.mobileUrls.some((u) => u.kind === "adb" && u.cockpitUrl.includes(`#token=${daemon.token}`)));
  });
});
