import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, it } from "node:test";
import { startDaemon } from "../src/index.mjs";

const activeDaemons = [];
const tempDirs = [];

function makeTempHome() {
  const dir = mkdtempSync(path.join(os.tmpdir(), "magpie-deck-stage-test-"));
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

async function apiJson(daemon, routePath, { method = "GET", body, token = daemon.token } = {}) {
  const headers = {};
  if (token) headers.Authorization = `Bearer ${token}`;
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const res = await fetch(`${daemon.baseUrl}${routePath}`, {
    method,
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  const data = await res.json();
  return { status: res.status, data };
}

describe("daemon static web-cockpit hosting + stage + receipt + SSE", () => {
  it("serves whitelisted static cockpit/stage/OBS routes and blocks traversal with 404", async () => {
    const homeDir = makeTempHome();
    const daemon = await startDaemon({ homeDir, port: 0 });
    activeDaemons.push(daemon);

    const expectedRoutes = [
      { path: "/", type: /text\/html/ },
      { path: "/cockpit.html", type: /text\/html/ },
      { path: "/stage.html", type: /text\/html/ },
      { path: "/stage/obs", type: /text\/html/ },
      { path: "/stage/stage.mjs", type: /application\/javascript/ },
      { path: "/shared/receipt3d.mjs", type: /application\/javascript/ },
      { path: "/shared/sandbox-host.mjs", type: /application\/javascript/ },
      { path: "/hud.css", type: /text\/css/ },
    ];

    for (const route of expectedRoutes) {
      const res = await fetch(`${daemon.baseUrl}${route.path}`);
      assert.equal(res.status, 200, `Expected 200 for ${route.path}`);
      assert.match(res.headers.get("content-type") ?? "", route.type);
      const body = await res.text();
      assert.ok(body.length > 0, `Expected non-empty body for ${route.path}`);
    }

    // Traversal and unknown static routes must return 404
    for (const badPath of ["/../../etc/passwd", "/%2e%2e/package.json", "/nonexistent", "/shared/../../package.json"]) {
      const res = await fetch(`${daemon.baseUrl}${badPath}`);
      assert.equal(res.status, 404, `Expected 404 for ${badPath}`);
    }
  });

  it("enforces 401 auth on HUD/Stage/Receipt endpoints and allows ?token= ONLY on GET /api/events", async () => {
    const homeDir = makeTempHome();
    const daemon = await startDaemon({
      homeDir,
      port: 0,
      priceBook: {
        "anthropic/claude-sonnet": { inputPer1M: 3, outputPer1M: 15 },
      },
    });
    activeDaemons.push(daemon);

    for (const ep of ["/api/hud/snapshot", "/api/stage/state", "/api/receipt/handover"]) {
      const unauth = await fetch(`${daemon.baseUrl}${ep}`);
      assert.equal(unauth.status, 401, `${ep} must reject unauthenticated requests`);

      // ?token= query parameter must NOT authenticate regular /api/* endpoints
      const queryAuth = await fetch(`${daemon.baseUrl}${ep}?token=${encodeURIComponent(daemon.token)}`);
      assert.equal(queryAuth.status, 401, `${ep}?token= must still return 401`);
    }

    // Seed session + usage for privacy masking verification
    await apiJson(daemon, "/api/sessions", {
      method: "POST",
      body: {
        id: "sess-priv-1",
        environmentId: daemon.environmentId,
        hostLabel: "Dev-PC",
        client: "claude",
        originMode: "managed-deck",
        title: "Secret refactor",
        projectPath: "C:\\Users\\alice\\top-secret-repo",
        phase: "running",
        source: { kind: "events", verified: true, observedAt: Date.now(), seq: 1 },
      },
    });

    await apiJson(daemon, "/api/usage", {
      method: "POST",
      body: {
        sessionId: "sess-priv-1",
        provider: "anthropic",
        model: "claude-sonnet",
        tokensIn: 1_000_000,
        tokensOut: 100_000,
      },
    });

    // Unmasked read
    const unmaskedHud = await apiJson(daemon, "/api/hud/snapshot");
    assert.equal(unmaskedHud.status, 200);
    assert.equal(unmaskedHud.data.sessions[0].projectPath, "C:\\Users\\alice\\top-secret-repo");

    // ?privacy=1 forces deterministic masking
    const maskedHud = await apiJson(daemon, "/api/hud/snapshot?privacy=1");
    assert.equal(maskedHud.status, 200);
    assert.equal(maskedHud.data.privacyMode, true);
    assert.equal(maskedHud.data.sessions[0].projectPath, "~/proj/***");
    assert.equal(maskedHud.data.usageSummary.totalCostUsd, "$**.**");

    const maskedReceipt = await apiJson(daemon, "/api/receipt/handover?privacy=1");
    assert.equal(maskedReceipt.status, 200);
    assert.equal(maskedReceipt.data.privacyMode, true);
    assert.equal(maskedReceipt.data.usage.costUsd, "$**.**");

    // SSE accepts ?token= on GET /api/events for browser EventSource compatibility
    const sseAbort = new AbortController();
    const sseRes = await fetch(
      `${daemon.baseUrl}/api/events?token=${encodeURIComponent(daemon.token)}`,
      { signal: sseAbort.signal },
    );
    assert.equal(sseRes.status, 200);
    assert.match(sseRes.headers.get("content-type") ?? "", /text\/event-stream/);
    sseAbort.abort();
  });

  it("spawns PaperPlane on /api/mcp/send_message, emits SSE stage.updated, and tracks approval Pet states", async () => {
    const homeDir = makeTempHome();
    const daemon = await startDaemon({ homeDir, port: 0 });
    activeDaemons.push(daemon);

    // Seed two active sessions
    await apiJson(daemon, "/api/sessions", {
      method: "POST",
      body: {
        id: "sess-alpha",
        environmentId: daemon.environmentId,
        hostLabel: "Alpha-Rig",
        client: "claude",
        originMode: "managed-deck",
        title: "Frontend",
        projectPath: "/workspace/alpha",
        phase: "running",
        source: { kind: "events", verified: true, observedAt: Date.now(), seq: 1 },
      },
    });
    await apiJson(daemon, "/api/sessions", {
      method: "POST",
      body: {
        id: "sess-beta",
        environmentId: daemon.environmentId,
        hostLabel: "Beta-Rig",
        client: "codex",
        originMode: "managed-deck",
        title: "Backend",
        projectPath: "/workspace/beta",
        phase: "running",
        source: { kind: "events", verified: true, observedAt: Date.now(), seq: 1 },
      },
    });

    // Subscribe to SSE via ?token=
    const controller = new AbortController();
    const sseRes = await fetch(
      `${daemon.baseUrl}/api/events?token=${encodeURIComponent(daemon.token)}`,
      { signal: controller.signal },
    );
    const reader = sseRes.body.getReader();
    const decoder = new TextDecoder();
    let sseBuf = "";

    async function waitForSse(predicate, timeoutMs = 3000) {
      const deadline = Date.now() + timeoutMs;
      while (!predicate(sseBuf)) {
        if (Date.now() > deadline) {
          throw new Error(`Timed out waiting for SSE:\n${sseBuf}`);
        }
        const chunk = await reader.read();
        if (chunk.done) break;
        sseBuf += decoder.decode(chunk.value, { stream: true });
      }
    }

    await waitForSse((txt) => txt.includes("event: ready"));

    // Send cross-session MCP message -> spawns PaperPlane & broadcasts stage.updated
    const msgRes = await apiJson(daemon, "/api/mcp/send_message", {
      method: "POST",
      body: { to: "sess-beta", text: "Sync tests please" },
    });
    assert.equal(msgRes.status, 200);
    assert.equal(msgRes.data.state, "queued");

    await waitForSse((txt) => txt.includes("event: stage.updated") && txt.includes("paperPlanes"));

    const stageAfterSend = await apiJson(daemon, "/api/stage/state");
    assert.equal(stageAfterSend.status, 200);
    assert.equal(stageAfterSend.data.paperPlanes.length, 1);
    assert.equal(stageAfterSend.data.paperPlanes[0].toPetId, "pet:sess-beta");
    assert.equal(stageAfterSend.data.bubbleCollisions, 0);

    // Advance stage clock past 1400ms PaperPlane flight so the plane delivers cleanly
    daemon.hudStage.tick(Date.now() + 2000);

    // Create approval ask -> NeedsYouAlert
    const askRes = await apiJson(daemon, "/api/approvals", {
      method: "POST",
      body: {
        askId: "ask-stage-1",
        sessionId: "sess-beta",
        toolName: "npm test",
        summary: "Run stage tests",
        rawArguments: "npm test",
      },
    });
    assert.equal(askRes.status, 201);

    const stageWaiting = await apiJson(daemon, "/api/stage/state");
    const betaWaiting = stageWaiting.data.pets.find((p) => p.sessionId === "sess-beta");
    assert.equal(betaWaiting.state, "NeedsYouAlert");

    // Decide approval -> HappyCelebrate & reflected in handover receipt
    const decideRes = await apiJson(daemon, "/api/approvals/ask-stage-1/decide", {
      method: "POST",
      body: {
        fenceToken: askRes.data.ask.fenceToken,
        action: "allow-once",
        bySurface: "web-cockpit",
      },
    });
    assert.equal(decideRes.status, 200);

    const stageHappy = await apiJson(daemon, "/api/stage/state");
    const betaHappy = stageHappy.data.pets.find((p) => p.sessionId === "sess-beta");
    assert.equal(betaHappy.state, "HappyCelebrate");

    const receiptRes = await apiJson(daemon, "/api/receipt/handover");
    assert.equal(receiptRes.status, 200);
    assert.equal(receiptRes.data.schema, "magpie-deck.handover-receipt.v2");
    assert.equal(receiptRes.data.approvals.resolvedCount, 1);
    assert.equal(receiptRes.data.approvals.pendingCount, 0);
    assert.equal(receiptRes.data.sessions.total, 2);

    // Interactive pat & focusShield
    const interactRes = await apiJson(daemon, "/api/stage/interact", {
      method: "POST",
      body: { action: "focusShield", active: true, reason: "fullscreen" },
    });
    assert.equal(interactRes.status, 200);
    assert.equal(interactRes.data.stage.focusShield.active, true);

    controller.abort();
    await reader.cancel().catch(() => {});
  });
});
