import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, it } from "node:test";
import { MCP_TOOL_NAMES } from "@magpie-deck/contracts";
import { startDaemon } from "../src/index.mjs";

const activeDaemons = [];
const tempDirs = [];

function makeTempHome() {
  const dir = mkdtempSync(path.join(os.tmpdir(), "magpie-deck-mcp-test-"));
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

async function postJson(daemon, routePath, body = {}) {
  const res = await fetch(`${daemon.baseUrl}${routePath}`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${daemon.token}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify(body),
  });
  return { status: res.status, data: await res.json() };
}

describe("bridge handshake & all 10 magpie-hud MCP tools", () => {
  it("completes /api/bridge/handshake and routes all 10 MCP tools cleanly inside MAGPIE_DECK_HOME", async () => {
    const homeDir = makeTempHome();
    const now = Date.now();

    const daemon = await startDaemon({
      homeDir,
      port: 0,
      priceBook: {
        "anthropic/claude-sonnet-4": { inputPer1M: 3, outputPer1M: 15 },
      },
      quotaSourcesProvider: () => [
        {
          provider: "claude",
          accountId: "acc-1",
          sourceKind: "aggregated-ledger",
          observedAt: now,
          remainingPct: 40,
        },
        {
          provider: "claude",
          accountId: "acc-1",
          sourceKind: "local-direct",
          observedAt: now,
          remainingPct: 75,
        },
        {
          provider: "inkstone",
          accountId: "default",
          sourceKind: "unknown",
          observedAt: now,
          remainingPct: null,
        },
      ],
      intelProvider: (section) => {
        if (section === "resets") {
          return {
            offline: false,
            pendingCount: 1,
            agreedCount: 1,
            providers: [
              { provider: "codex", status: "agreed", resetWindow: "2026-12-08T00:00:00Z" },
              { provider: "claude", status: "pending", resetWindow: "2026-12-08T05:00:00Z" },
            ],
            providersHealth: [{ id: "aihot", status: "ok" }],
          };
        }
        if (section === "briefing") {
          return {
            fallbackActive: false,
            hotTopics: [
              { title: "Magpie Deck Launch", summary: "Microkernel daemon", sources: "aihot" },
              { title: "Unrelated Topic", summary: "Other news", sources: "aihot" },
            ],
            daily: { title: "Daily AI Digest" },
            hn: [{ title: "Node 22 SQLite WAL", summary: "Zero dep", sources: "hn" }],
            hf: [{ title: "Agent Truth Paper", summary: "Honesty invariants", sources: "hf" }],
            providersHealth: [{ id: "aihot", status: "ok" }, { id: "hn", status: "ok" }],
          };
        }
        return {
          freeCount: 1,
          freeModels: [{ id: "qwen/qwen-2.5-72b:free", contextLength: 32768 }],
          communityDeals: [{ title: "Free starter credits" }],
          localChannels: [{ id: "local-ollama" }],
          providersHealth: [{ id: "openrouter", status: "ok" }],
        };
      },
    });
    activeDaemons.push(daemon);

    // 1. Handshake
    const hs = await postJson(daemon, "/api/bridge/handshake", {
      clientPlugin: "magpie-hud",
      protocolVersion: 1,
    });
    assert.equal(hs.status, 200);
    assert.equal(hs.data.ok, true);
    assert.equal(hs.data.protocolVersion, 1);
    assert.equal(hs.data.environmentId, daemon.environmentId);
    assert.deepEqual(hs.data.mcpTools, [...MCP_TOOL_NAMES]);

    // Bad protocol version rejected
    const badHs = await postJson(daemon, "/api/bridge/handshake", { protocolVersion: 99 });
    assert.equal(badHs.status, 400);

    // Unknown MCP tool -> 404; invalid args -> 400
    const unknownTool = await postJson(daemon, "/api/mcp/does_not_exist", {});
    assert.equal(unknownTool.status, 404);

    const invalidArgs = await postJson(daemon, "/api/mcp/update_hud_settings", { opacity: 0.1 });
    assert.equal(invalidArgs.status, 400);

    // Tool 1: start_session
    const started = await postJson(daemon, "/api/mcp/start_session", {
      client: "codex",
      folder: path.join(homeDir, "proj-a"),
      text: "Check daemon readiness",
    });
    assert.equal(started.status, 200);
    assert.equal(started.data.state, "started");
    assert.equal(started.data.client, "codex");
    assert.ok(started.data.id);

    // Tool 2: list_sessions (includes honesty source.kind)
    const listed = await postJson(daemon, "/api/mcp/list_sessions", {});
    assert.equal(listed.status, 200);
    assert.equal(listed.data.environmentId, daemon.environmentId);
    assert.equal(listed.data.sessions.length, 1);
    assert.equal(listed.data.sessions[0].source.kind, "registry");
    assert.ok(listed.data.startFolders.includes(path.join(homeDir, "proj-a")));

    // Tool 3: send_message
    const sent = await postJson(daemon, "/api/mcp/send_message", {
      to: started.data.sessionId,
      text: "Proceed with tests",
    });
    assert.equal(sent.status, 200);
    assert.equal(sent.data.state, "queued");
    assert.equal(sent.data.to, started.data.sessionId);

    // Tool 4: get_message
    const gotMsg = await postJson(daemon, "/api/mcp/get_message", { id: sent.data.id });
    assert.equal(gotMsg.status, 200);
    assert.equal(gotMsg.data.id, sent.data.id);
    assert.equal(gotMsg.data.state, "queued");

    // Tool 5: list_quotas (local-direct beats aggregated-ledger; unknown stays null, never 0)
    const quotas = await postJson(daemon, "/api/mcp/list_quotas", {});
    assert.equal(quotas.status, 200);
    assert.equal(quotas.data.clients.length, 1);
    assert.equal(quotas.data.clients[0].sourceKind, "local-direct");
    assert.equal(quotas.data.clients[0].remainingPct, 75);
    assert.equal(quotas.data.providers.length, 1);
    assert.equal(quotas.data.providers[0].status, "unknown");
    assert.equal(quotas.data.providers[0].remainingPct, null);

    // Tool 6: get_usage_summary
    daemon.usageLedger.recordUsage({
      sessionId: started.data.sessionId,
      provider: "anthropic",
      model: "claude-sonnet-4",
      tokensIn: 1_000_000,
      tokensOut: 100_000,
    });
    const usage = await postJson(daemon, "/api/mcp/get_usage_summary", { period: "24h" });
    assert.equal(usage.status, 200);
    assert.equal(usage.data.period, "24h");
    assert.equal(usage.data.totals.tokensIn, 1_000_000);
    assert.equal(usage.data.cost.totalCostUsd, 4.5);
    assert.equal(usage.data.topModels.length, 1);

    // Tool 7: update_hud_settings (persisted in MAGPIE_DECK_HOME/hud-settings.json)
    const patchedSettings = await postJson(daemon, "/api/mcp/update_hud_settings", {
      hudMode: "orb",
      currency: "CNY",
      privacyMode: true,
    });
    assert.equal(patchedSettings.status, 200);
    assert.equal(patchedSettings.data.updated, true);
    assert.equal(patchedSettings.data.settings.hudMode, "orb");
    assert.equal(patchedSettings.data.settings.currency, "CNY");

    const readSettings = await postJson(daemon, "/api/mcp/update_hud_settings", {});
    assert.equal(readSettings.status, 200);
    assert.equal(readSettings.data.updated, false);
    assert.equal(readSettings.data.settings.hudMode, "orb");

    const diskSettingsPath = path.join(homeDir, "hud-settings.json");
    assert.equal(existsSync(diskSettingsPath), true);
    assert.equal(JSON.parse(readFileSync(diskSettingsPath, "utf8")).hudMode, "orb");

    // Tool 8: get_reset_radar
    const radar = await postJson(daemon, "/api/mcp/get_reset_radar", { provider: "codex" });
    assert.equal(radar.status, 200);
    assert.equal(radar.data.providers.length, 1);
    assert.equal(radar.data.providers[0].provider, "codex");

    // Tool 9: get_ai_briefing
    const briefing = await postJson(daemon, "/api/mcp/get_ai_briefing", {
      section: "hot",
      query: "magpie",
    });
    assert.equal(briefing.status, 200);
    assert.equal(briefing.data.hotTopics.length, 1);
    assert.equal(briefing.data.hn, undefined);

    // Tool 10: get_free_token_deals
    const deals = await postJson(daemon, "/api/mcp/get_free_token_deals", {});
    assert.equal(deals.status, 200);
    assert.equal(deals.data.freeCount, 1);
    assert.equal(deals.data.freeModels.length, 1);
  });
});
