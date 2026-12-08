/**
 * End-to-end handshake, lock, MCP-10 contract, and approval fence smoke test
 * for Magpie Deck (@magpie-deck/daemon).
 *
 * Usage: node scripts/smoke-handshake.mjs
 */
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { MCP_TOOL_NAMES, validateDaemonLock } from "../packages/contracts/src/index.mjs";
import {
  BRIDGE_PROTOCOL_VERSION,
  isPidAlive,
  readDaemonLock,
  readDaemonToken,
  sha256Hex,
  startDaemon,
} from "../apps/daemon/src/index.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const cliPath = path.join(root, "apps", "daemon", "src", "cli.mjs");

async function httpJson(baseUrl, routePath, { method = "GET", token, body } = {}) {
  const headers = {};
  if (token) {
    headers.Authorization = `Bearer ${token}`;
  }
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  const res = await fetch(`${baseUrl}${routePath}`, {
    method,
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  const data = await res.json();
  return { status: res.status, data };
}

async function main() {
  const prevHome = process.env.MAGPIE_DECK_HOME;
  const tmpRoot = mkdtempSync(path.join(os.tmpdir(), "magpie-deck-smoke-"));
  const isolatedHome = path.join(tmpRoot, "deck-home");
  const sampleProjectDir = path.join(tmpRoot, "sample-workspace");
  let daemon = null;

  try {
    process.env.MAGPIE_DECK_HOME = isolatedHome;

    // 0. Verify magpie-deckd CLI entrypoint responds cleanly to --version
    const cliVersion = spawnSync(process.execPath, [cliPath, "--version"], {
      encoding: "utf8",
      env: { ...process.env, MAGPIE_DECK_HOME: isolatedHome },
    });
    assert.equal(cliVersion.status, 0, `CLI --version failed: ${cliVersion.stderr}`);
    assert.match(cliVersion.stdout, /magpie-deckd v\d+\.\d+\.\d+/);

    // Seed isolated quotas.json inside MAGPIE_DECK_HOME for list_quotas arbitration check
    daemon = await startDaemon({
      port: 0,
      priceBook: {
        "anthropic/claude-sonnet-4-5": {
          inputPer1M: 3,
          outputPer1M: 15,
          cacheReadPer1M: 0.3,
          quality: "exact",
        },
      },
    });

    writeFileSync(
      path.join(isolatedHome, "quotas.json"),
      JSON.stringify(
        [
          {
            provider: "claude",
            accountId: "acct-main",
            sourceKind: "aggregated-ledger",
            observedAt: 2000,
            remainingPct: 40,
          },
          {
            provider: "claude",
            accountId: "acct-main",
            sourceKind: "local-direct",
            observedAt: 2000,
            remainingPct: 82,
          },
          {
            provider: "openrouter",
            accountId: "acct-free",
            sourceKind: "local-direct",
            observedAt: 2000,
            remainingPct: null,
          },
        ],
        null,
        2,
      ),
      "utf8",
    );

    // 1. Verify daemon.lock + daemon.token contract
    const lockPath = path.join(isolatedHome, "daemon.lock");
    const tokenPath = path.join(isolatedHome, "daemon.token");
    assert.equal(existsSync(lockPath), true, "daemon.lock must exist");
    assert.equal(existsSync(tokenPath), true, "daemon.token must exist");

    const rawLock = JSON.parse(readFileSync(lockPath, "utf8"));
    const lockValidation = validateDaemonLock(rawLock);
    assert.equal(lockValidation.ok, true, `validateDaemonLock failed: ${lockValidation.errors.join("; ")}`);

    const parsedLock = readDaemonLock(isolatedHome);
    assert.ok(parsedLock, "readDaemonLock should return parsed lock");
    assert.equal(parsedLock.pid, process.pid);
    assert.equal(isPidAlive(parsedLock.pid), true, "daemon lock pid must be alive");

    const diskToken = readDaemonToken(isolatedHome);
    assert.ok(diskToken && diskToken.length > 0, "daemon.token must be non-empty");
    assert.equal(parsedLock.tokenHash, `sha256:${sha256Hex(diskToken)}`, "tokenHash must match sha256 of daemon.token");

    // 2. Unauthenticated /api/bridge/handshake must return 401
    const unauth = await httpJson(daemon.baseUrl, "/api/bridge/handshake", {
      method: "POST",
      body: { protocolVersion: BRIDGE_PROTOCOL_VERSION },
    });
    assert.equal(unauth.status, 401);
    assert.equal(unauth.data.code, "UNAUTHORIZED");

    // 3. Authenticated POST /api/bridge/handshake returns 200 with full contract
    const handshake = await httpJson(daemon.baseUrl, "/api/bridge/handshake", {
      method: "POST",
      token: diskToken,
      body: { protocolVersion: BRIDGE_PROTOCOL_VERSION, clientPlugin: "magpie-hud-smoke" },
    });
    assert.equal(handshake.status, 200);
    assert.equal(handshake.data.ok, true);
    assert.equal(handshake.data.protocolVersion, 1);
    assert.equal(handshake.data.environmentId, daemon.environmentId);
    assert.ok(Array.isArray(handshake.data.capabilities) && handshake.data.capabilities.length >= 6);
    assert.equal(handshake.data.mcpTools.length, 10);
    for (const toolName of MCP_TOOL_NAMES) {
      assert.ok(handshake.data.mcpTools.includes(toolName), `handshake missing MCP tool: ${toolName}`);
    }

    // 4. Exercise ALL 10 /api/mcp/:toolName endpoints & backward-compatible magpie-hud contracts
    // 4.1 start_session
    const startRes = await httpJson(daemon.baseUrl, "/api/mcp/start_session", {
      method: "POST",
      token: diskToken,
      body: { client: "codex", folder: sampleProjectDir, text: "Run smoke verification" },
    });
    assert.equal(startRes.status, 200);
    assert.equal(startRes.data.state, "started");
    assert.equal(startRes.data.client, "codex");
    assert.equal(startRes.data.folder, sampleProjectDir);
    assert.ok(typeof startRes.data.id === "string" && startRes.data.id.length > 0);
    assert.ok(typeof startRes.data.sessionId === "string" && startRes.data.sessionId.length > 0);

    // Probe honesty enforcement + mtime unknown session via /api/sessions
    const dishonestRes = await httpJson(daemon.baseUrl, "/api/sessions", {
      method: "POST",
      token: diskToken,
      body: {
        id: "sess-mtime-dishonest",
        environmentId: daemon.environmentId,
        hostLabel: "smoke-host",
        client: "claude-code",
        originMode: "attached-external",
        title: "Dishonest mtime",
        projectPath: sampleProjectDir,
        phase: "running",
        source: { kind: "mtime", verified: false, observedAt: Date.now() },
      },
    });
    assert.equal(dishonestRes.status, 400);
    assert.equal(dishonestRes.data.code, "HONESTY_VIOLATION");

    const honestMtimeRes = await httpJson(daemon.baseUrl, "/api/sessions", {
      method: "POST",
      token: diskToken,
      body: {
        id: "sess-mtime-honest",
        environmentId: daemon.environmentId,
        hostLabel: "smoke-host",
        client: "claude-code",
        originMode: "attached-external",
        title: "Honest mtime",
        projectPath: sampleProjectDir,
        phase: "unknown",
        source: { kind: "mtime", verified: false, observedAt: Date.now() },
      },
    });
    assert.equal(honestMtimeRes.status, 200);

    // 4.2 list_sessions
    const listRes = await httpJson(daemon.baseUrl, "/api/mcp/list_sessions", {
      method: "POST",
      token: diskToken,
      body: {},
    });
    assert.equal(listRes.status, 200);
    assert.equal(listRes.data.environmentId, daemon.environmentId);
    assert.ok(Array.isArray(listRes.data.sessions) && listRes.data.sessions.length >= 2);
    assert.ok(Array.isArray(listRes.data.startFolders) && listRes.data.startFolders.includes(sampleProjectDir));
    for (const sess of listRes.data.sessions) {
      assert.ok(sess.source && typeof sess.source.kind === "string", "session must carry honest source.kind");
      assert.equal(typeof sess.reachable, "boolean");
    }

    // 4.3 send_message
    const sendRes = await httpJson(daemon.baseUrl, "/api/mcp/send_message", {
      method: "POST",
      token: diskToken,
      body: { to: startRes.data.sessionId, text: "Ping from smoke-handshake" },
    });
    assert.equal(sendRes.status, 200);
    assert.equal(sendRes.data.state, "queued");
    assert.equal(sendRes.data.to, startRes.data.sessionId);
    assert.ok(typeof sendRes.data.id === "string");

    // 4.4 get_message
    const getMsgRes = await httpJson(daemon.baseUrl, "/api/mcp/get_message", {
      method: "POST",
      token: diskToken,
      body: { id: sendRes.data.id },
    });
    assert.equal(getMsgRes.status, 200);
    assert.equal(getMsgRes.data.id, sendRes.data.id);
    assert.equal(getMsgRes.data.state, "queued");
    assert.equal(getMsgRes.data.answer, null);

    // 4.5 list_quotas
    const quotasRes = await httpJson(daemon.baseUrl, "/api/mcp/list_quotas", {
      method: "POST",
      token: diskToken,
      body: {},
    });
    assert.equal(quotasRes.status, 200);
    assert.ok(Array.isArray(quotasRes.data.clients) && quotasRes.data.clients.length === 1);
    assert.equal(quotasRes.data.clients[0].sourceKind, "local-direct");
    assert.equal(quotasRes.data.clients[0].remainingPct, 82);
    assert.ok(Array.isArray(quotasRes.data.providers) && quotasRes.data.providers.length === 1);
    assert.equal(quotasRes.data.providers[0].status, "unknown");
    assert.equal(quotasRes.data.providers[0].remainingPct, null);
    assert.ok(quotasRes.data.providerTotals && typeof quotasRes.data.providerTotals.total === "number");

    // Record usage entries (one priced, one unpriced) then query get_usage_summary
    const pricedUsage = await httpJson(daemon.baseUrl, "/api/usage", {
      method: "POST",
      token: diskToken,
      body: {
        sessionId: startRes.data.sessionId,
        provider: "anthropic",
        model: "claude-sonnet-4-5",
        tokensIn: 1000,
        tokensOut: 200,
        cacheRead: 500,
      },
    });
    assert.equal(pricedUsage.status, 201);
    assert.equal(pricedUsage.data.entry.costQuality, "exact");

    const unpricedUsage = await httpJson(daemon.baseUrl, "/api/usage", {
      method: "POST",
      token: diskToken,
      body: {
        sessionId: startRes.data.sessionId,
        provider: "custom-local",
        model: "local-7b",
        tokensIn: 300,
        tokensOut: 100,
      },
    });
    assert.equal(unpricedUsage.status, 201);
    assert.equal(unpricedUsage.data.entry.costUsd, null);
    assert.equal(unpricedUsage.data.entry.costQuality, "unknown");

    // 4.6 get_usage_summary
    const usageRes = await httpJson(daemon.baseUrl, "/api/mcp/get_usage_summary", {
      method: "POST",
      token: diskToken,
      body: { period: "24h" },
    });
    assert.equal(usageRes.status, 200);
    assert.equal(usageRes.data.period, "24h");
    assert.equal(usageRes.data.totals.entryCount, 2);
    assert.equal(usageRes.data.cost.pricedCount, 1);
    assert.equal(usageRes.data.cost.unpricedCount, 1);
    assert.ok(Array.isArray(usageRes.data.topModels));
    assert.ok(Array.isArray(usageRes.data.recommendations));

    // 4.7 update_hud_settings (read + update)
    const readSettingsRes = await httpJson(daemon.baseUrl, "/api/mcp/update_hud_settings", {
      method: "POST",
      token: diskToken,
      body: {},
    });
    assert.equal(readSettingsRes.status, 200);
    assert.equal(readSettingsRes.data.updated, false);
    assert.equal(readSettingsRes.data.settings.hudMode, "bar");

    const patchSettingsRes = await httpJson(daemon.baseUrl, "/api/mcp/update_hud_settings", {
      method: "POST",
      token: diskToken,
      body: { hudMode: "dock", currency: "CNY", privacyMode: true },
    });
    assert.equal(patchSettingsRes.status, 200);
    assert.equal(patchSettingsRes.data.updated, true);
    assert.equal(patchSettingsRes.data.settings.hudMode, "dock");
    assert.equal(patchSettingsRes.data.settings.currency, "CNY");
    assert.equal(patchSettingsRes.data.settings.privacyMode, true);

    // 4.8 get_reset_radar
    const radarRes = await httpJson(daemon.baseUrl, "/api/mcp/get_reset_radar", {
      method: "POST",
      token: diskToken,
      body: { provider: "all" },
    });
    assert.equal(radarRes.status, 200);
    assert.equal(typeof radarRes.data.at, "number");
    assert.equal(typeof radarRes.data.enabled, "boolean");
    assert.equal(typeof radarRes.data.offline, "boolean");
    assert.ok(Array.isArray(radarRes.data.providers));
    assert.ok(Array.isArray(radarRes.data.providersHealth));

    // 4.9 get_ai_briefing
    const briefingRes = await httpJson(daemon.baseUrl, "/api/mcp/get_ai_briefing", {
      method: "POST",
      token: diskToken,
      body: { section: "all", query: "agent" },
    });
    assert.equal(briefingRes.status, 200);
    assert.equal(typeof briefingRes.data.at, "number");
    assert.equal(typeof briefingRes.data.enabled, "boolean");
    assert.equal(typeof briefingRes.data.fallbackActive, "boolean");
    assert.ok(Array.isArray(briefingRes.data.hotTopics));
    assert.ok(Array.isArray(briefingRes.data.hn));
    assert.ok(Array.isArray(briefingRes.data.hf));
    assert.ok(Array.isArray(briefingRes.data.providersHealth));

    // 4.10 get_free_token_deals
    const dealsRes = await httpJson(daemon.baseUrl, "/api/mcp/get_free_token_deals", {
      method: "POST",
      token: diskToken,
      body: {},
    });
    assert.equal(dealsRes.status, 200);
    assert.equal(typeof dealsRes.data.at, "number");
    assert.equal(typeof dealsRes.data.enabled, "boolean");
    assert.equal(typeof dealsRes.data.freeCount, "number");
    assert.ok(Array.isArray(dealsRes.data.freeModels));
    assert.ok(Array.isArray(dealsRes.data.communityDeals));
    assert.ok(Array.isArray(dealsRes.data.localChannels));
    assert.ok(Array.isArray(dealsRes.data.providersHealth));

    // 5. Cross-surface approval fenceToken idempotency & circuit breaker
    // 5.1 Low-risk ask concurrent/duplicate decide -> 200 then 409 FENCE_CONFLICT
    const lowAskRes = await httpJson(daemon.baseUrl, "/api/approvals", {
      method: "POST",
      token: diskToken,
      body: {
        askId: "ask-smoke-low-1",
        sessionId: startRes.data.sessionId,
        toolName: "read_file",
        summary: "Check git status",
        rawArguments: "git status",
      },
    });
    assert.equal(lowAskRes.status, 201);
    const lowAsk = lowAskRes.data.ask;
    assert.equal(lowAsk.riskLevel, "low");
    assert.ok(Number.isInteger(lowAsk.fenceToken) && lowAsk.fenceToken >= 1);

    const [firstDecide, secondDecide] = await Promise.all([
      httpJson(daemon.baseUrl, `/api/approvals/${lowAsk.askId}/decide`, {
        method: "POST",
        token: diskToken,
        body: {
          fenceToken: lowAsk.fenceToken,
          action: "allow-once",
          bySurface: "desktop-hud",
          actorId: "smoke-desktop",
        },
      }),
      httpJson(daemon.baseUrl, `/api/approvals/${lowAsk.askId}/decide`, {
        method: "POST",
        token: diskToken,
        body: {
          fenceToken: lowAsk.fenceToken,
          action: "allow-once",
          bySurface: "mobile-web",
          actorId: "smoke-mobile",
        },
      }),
    ]);

    const statuses = [firstDecide.status, secondDecide.status].sort((a, b) => a - b);
    assert.deepEqual(statuses, [200, 409], "Concurrent duplicate fenceToken decisions must yield 200 and 409");
    const conflictRes = firstDecide.status === 409 ? firstDecide : secondDecide;
    assert.equal(conflictRes.data.code, "FENCE_CONFLICT");

    // 5.2 Critical-risk ask circuit breaker on vela & wecom, desktop approve 200, stale replay 409
    const critAskRes = await httpJson(daemon.baseUrl, "/api/approvals", {
      method: "POST",
      token: diskToken,
      body: {
        askId: "ask-smoke-crit-1",
        sessionId: startRes.data.sessionId,
        toolName: "bash",
        summary: "Delete temporary directory",
        rawArguments: "rm -rf /tmp/danger",
      },
    });
    assert.equal(critAskRes.status, 201);
    const critAsk = critAskRes.data.ask;
    assert.equal(critAsk.riskLevel, "critical");
    assert.ok(critAsk.fenceToken > lowAsk.fenceToken, "fenceToken must strictly increase");

    const velaAllow = await httpJson(daemon.baseUrl, `/api/approvals/${critAsk.askId}/decide`, {
      method: "POST",
      token: diskToken,
      body: {
        fenceToken: critAsk.fenceToken,
        action: "allow-once",
        bySurface: "vela",
        actorId: "watch-user",
      },
    });
    assert.equal(velaAllow.status, 403);
    assert.equal(velaAllow.data.code, "HIGH_RISK_CIRCUIT_BREAKER");

    const wecomAllow = await httpJson(daemon.baseUrl, `/api/approvals/${critAsk.askId}/decide`, {
      method: "POST",
      token: diskToken,
      body: {
        fenceToken: critAsk.fenceToken,
        action: "allow-always",
        bySurface: "wecom",
        actorId: "im-user",
      },
    });
    assert.equal(wecomAllow.status, 403);
    assert.equal(wecomAllow.data.code, "HIGH_RISK_CIRCUIT_BREAKER");

    const desktopApprove = await httpJson(daemon.baseUrl, `/api/approvals/${critAsk.askId}/decide`, {
      method: "POST",
      token: diskToken,
      body: {
        fenceToken: critAsk.fenceToken,
        action: "allow-once",
        bySurface: "desktop-hud",
        actorId: "desktop-user",
      },
    });
    assert.equal(desktopApprove.status, 200);
    assert.equal(desktopApprove.data.ok, true);

    const staleReplay = await httpJson(daemon.baseUrl, `/api/approvals/${critAsk.askId}/decide`, {
      method: "POST",
      token: diskToken,
      body: {
        fenceToken: critAsk.fenceToken,
        action: "allow-once",
        bySurface: "mobile-web",
        actorId: "mobile-user",
      },
    });
    assert.equal(staleReplay.status, 409);
    assert.equal(staleReplay.data.code, "FENCE_CONFLICT");

    // 6. Verify clean shutdown removes daemon.lock
    await daemon.stop();
    daemon = null;
    assert.equal(existsSync(lockPath), false, "daemon.lock must be removed after clean shutdown");

    console.log(
      [
        "Smoke handshake passed:",
        `- MAGPIE_DECK_HOME isolated at ${isolatedHome}`,
        "- daemon.lock & daemon.token sha256 verification passed",
        "- /api/bridge/handshake 401/200 & 10 MCP tool contracts verified",
        "- fenceToken 200/409 idempotency & vela/wecom 403 HIGH_RISK_CIRCUIT_BREAKER verified",
        "- clean shutdown removed daemon.lock",
      ].join("\n"),
    );
  } finally {
    if (daemon) {
      await daemon.stop().catch(() => {});
    }
    if (prevHome === undefined) {
      delete process.env.MAGPIE_DECK_HOME;
    } else {
      process.env.MAGPIE_DECK_HOME = prevHome;
    }
    rmSync(tmpRoot, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
