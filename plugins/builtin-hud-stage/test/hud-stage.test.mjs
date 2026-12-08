import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  createApprovalGate,
  createPluginHost,
  createStorage,
  createTruthEngine,
  createUsageLedger,
} from "@magpie-deck/core";
import { PET_STAGE_STATES } from "@magpie-deck/pet-engine";
import pluginDef, {
  MANIFEST,
  applyPrivacyMask,
  createHudStageController,
} from "../src/index.mjs";

const ENTRY_PATH = join(
  dirname(fileURLToPath(import.meta.url)),
  "..",
  "src",
  "index.mjs",
);

describe("@magpie-deck/plugin-hud-stage manifest & definePlugin", () => {
  it("exports valid MANIFEST and frozen definePlugin wrapper", () => {
    assert.equal(MANIFEST.id, "@builtin/hud-stage");
    assert.equal(MANIFEST.tier, "builtin-worker");
    assert.deepEqual(MANIFEST.activationEvents, ["onStartup"]);
    assert.deepEqual(MANIFEST.permissions, [
      "sessions:read",
      "approvals:read",
      "pet:stage-control",
      "ui:panel-slot",
    ]);
    assert.equal(pluginDef.manifest.id, "@builtin/hud-stage");
    assert.equal(typeof pluginDef.activate, "function");
    assert.equal(typeof pluginDef.deactivate, "function");
  });
});

describe("@magpie-deck/plugin-hud-stage PluginHost worker activation & callPlugin", () => {
  it("activates in builtin-worker and serves all 7 HUD/Stage/Receipt commands", async () => {
    const t0 = 1_700_000_000_000;
    const sampleSessions = [
      {
        id: "sess-claude-1",
        environmentId: "env_home4090",
        hostLabel: "Home-4090",
        client: "claude",
        originMode: "attached-external",
        title: "Implement auth",
        projectPath: "C:\\Users\\alice\\secret-client-repo",
        phase: "running",
        source: { kind: "events", verified: true, observedAt: t0 },
        tokens24h: { in: 1200, out: 800, cacheRead: 2400, costUsd: 0.42, quality: "exact" },
      },
      {
        id: "sess-codex-2",
        environmentId: "env_office",
        hostLabel: "Office-PC",
        client: "codex",
        originMode: "managed-deck",
        title: "Run tests",
        projectPath: "/home/alice/private-core",
        phase: "waiting",
        source: { kind: "events", verified: true, observedAt: t0 },
      },
    ];
    const sampleAsks = [
      {
        askId: "ask-1",
        sessionId: "sess-codex-2",
        environmentId: "env_office",
        kind: "approval",
        fenceToken: 7,
        toolName: "git commit",
        summary: "Commit unit tests",
        rawArguments: "--amend /home/alice/private-core",
        riskLevel: "medium",
        status: "pending",
      },
    ];

    const panelPosts = [];
    const host = createPluginHost({
      locale: "zh",
      rpcHandlers: {
        "sessions.list": async () => sampleSessions,
        "approvals.list": async () => sampleAsks,
        "ui.postPanelSnapshot": async (snap) => {
          panelPosts.push(snap);
          return { ok: true };
        },
      },
    });

    try {
      host.register(MANIFEST, ENTRY_PATH);
      const activation = await host.triggerEvent("onStartup");
      assert.equal(activation[0].ok, true);
      assert.equal(host.getPluginState("@builtin/hud-stage").state, "active");
      assert.equal(panelPosts.length, 1);
      assert.equal(panelPosts[0].pluginId, "@builtin/hud-stage");

      // 1. getHudSnapshot hydrated from activation RPC
      const hydrated = await host.callPlugin("@builtin/hud-stage", "getHudSnapshot");
      assert.equal(hydrated.locale, "zh");
      assert.equal(hydrated.counts.total, 2);
      assert.equal(hydrated.counts.waiting, 1);

      // 2. buildHudSnapshot with privacyMode masking
      const maskedSnap = await host.callPlugin("@builtin/hud-stage", "buildHudSnapshot", {
        sessions: sampleSessions,
        asks: sampleAsks,
        accountEmail: "alice@secret-corp.com",
        usageSummary: {
          period: "24h",
          tokensIn: 1200,
          tokensOut: 800,
          cacheRead: 2400,
          cacheWrite: 0,
          totalTokens: 4400,
          knownCostUsd: 0.42,
          totalCostUsd: 0.42,
          pricedCount: 1,
          unpricedCount: 0,
        },
        quotas: [{ provider: "claude", accountId: "alice@secret-corp.com", remainingPct: 68 }],
        settings: { hudMode: "orb", privacyMode: true },
        now: t0 + 100,
      });
      assert.equal(maskedSnap.hudMode, "orb");
      assert.equal(maskedSnap.privacyMode, true);
      assert.equal(maskedSnap.accountEmail, "a***@***");
      assert.equal(maskedSnap.sessions[0].projectPath, "~/proj/***");
      assert.equal(maskedSnap.sessions[0].tokens24h.costUsd, "$**.**");
      assert.equal(maskedSnap.usageSummary.totalCostUsd, "$**.**");
      assert.equal(maskedSnap.quotas[0].accountId, "a***@***");

      // 3. handleMcpSendMessage -> PaperPlane trajectory
      const planeRes = await host.callPlugin("@builtin/hud-stage", "handleMcpSendMessage", {
        id: "msg-101",
        fromSessionId: "sess-claude-1",
        fromClient: "claude",
        fromHostLabel: "Home-4090",
        toSessionId: "sess-codex-2",
        toClient: "codex",
        toHostLabel: "Office-PC",
        text: "const secretKey = 'sk-live-123';",
        now: t0 + 200,
      });
      assert.equal(planeRes.ok, true);
      assert.equal(planeRes.stage.paperPlanes.length, 1);
      assert.equal(planeRes.paperPlane.summary.includes("sk-live"), false);

      // 4. getStageState
      const stageState = await host.callPlugin("@builtin/hud-stage", "getStageState", {
        now: t0 + 500,
      });
      assert.equal(stageState.paperPlanes.length, 1);
      assert.equal(stageState.bubbleCollisions, 0);

      // 5. setFocusShield
      const shieldOn = await host.callPlugin("@builtin/hud-stage", "setFocusShield", {
        active: true,
        reason: "fullscreen",
        now: t0 + 600,
      });
      assert.equal(shieldOn.ok, true);
      assert.equal(shieldOn.focusShield.active, true);
      assert.ok(
        shieldOn.stage.pets.every((p) => p.state === PET_STAGE_STATES.FocusShieldQuiet),
      );

      // 6. buildAwayHandoverSummary + getHandoverReceipt
      const receipt = await host.callPlugin("@builtin/hud-stage", "buildAwayHandoverSummary", {
        sessions: sampleSessions,
        asks: sampleAsks,
        usageSummary: {
          tokensIn: 1200,
          tokensOut: 800,
          cacheRead: 2400,
          cacheWrite: 0,
          totalTokens: 4400,
          knownCostUsd: 1.25,
          totalCostUsd: 1.25,
          pricedCount: 1,
          unpricedCount: 0,
        },
        quotas: [{ provider: "claude", remainingPct: 68, status: "ok" }],
        awaySince: t0 - 3_600_000,
        now: t0 + 1000,
        privacyMode: true,
      });
      assert.equal(receipt.schema, "magpie-deck.handover-receipt.v2");
      assert.equal(receipt.sessions.total, 2);
      assert.equal(receipt.approvals.pendingCount, 1);
      assert.equal(receipt.usage.costUsd, "$**.**");
      assert.equal(receipt.sessions.reviewItems[0].projectPath, "~/proj/***");

      const cachedReceipt = await host.callPlugin("@builtin/hud-stage", "getHandoverReceipt", {
        privacyMode: true,
      });
      assert.equal(cachedReceipt.orderNo, receipt.orderNo);
    } finally {
      await host.shutdown();
    }
  });
});

describe("@magpie-deck/plugin-hud-stage direct daemon core bridge", () => {
  it("bridges real TruthEngine, ApprovalGate, and UsageLedger into HUD/Stage/Receipt", () => {
    const tmp = mkdtempSync(join(tmpdir(), "magpie-hud-stage-core-"));
    const storage = createStorage(join(tmp, "deck.sqlite"));
    try {
      const truthEngine = createTruthEngine({ storage });
      const approvalGate = createApprovalGate({ storage });
      const usageLedger = createUsageLedger({
        storage,
        priceBook: {
          "anthropic/claude-sonnet": { inputPer1M: 3, outputPer1M: 15, cacheReadPer1M: 0.3 },
        },
      });

      const now = 1_700_000_000_000;
      truthEngine.upsertSession({
        id: "s-core-1",
        environmentId: "env_local",
        hostLabel: "Dev-Rig",
        client: "claude",
        originMode: "managed-deck",
        title: "Build HUD Stage",
        projectPath: "E:\\secret\\project",
        phase: "running",
        source: { kind: "events", verified: true, seq: 1, observedAt: now },
      });

      const ask = approvalGate.createAsk({
        askId: "ask-core-1",
        sessionId: "s-core-1",
        environmentId: "env_local",
        toolName: "npm test",
        summary: "Run workspace test suite",
        rawArguments: "npm test",
        now,
      });

      usageLedger.recordUsage({
        sessionId: "s-core-1",
        provider: "anthropic",
        model: "claude-sonnet",
        tokensIn: 100_000,
        tokensOut: 20_000,
        cacheRead: 300_000,
        observedAt: now,
      });

      const controller = createHudStageController({
        locale: "en",
        hostLabel: "Dev-Rig",
      });

      const hud = controller.buildHudSnapshot({
        sessions: truthEngine.listSessions(),
        asks: approvalGate.listAsks({ status: "pending" }),
        usageSummary: usageLedger.summarizeUsage({ period: "24h", now }),
        quotas: [{ provider: "anthropic", remainingPct: 82, status: "ok" }],
        settings: { hudMode: "notch", privacyMode: false },
        now,
      });

      assert.equal(hud.hudMode, "notch");
      assert.equal(hud.attentionLevel, "L2-actionable");
      assert.equal(hud.counts.running, 1);
      assert.equal(hud.counts.pendingApprovals, 1);
      assert.equal(hud.sessions[0].projectPath, "E:\\secret\\project");
      assert.ok(typeof hud.usageSummary.totalCostUsd === "number");

      // Privacy masking on read does not corrupt stored unmasked data
      const obsMasked = controller.getHudSnapshot({ privacyMode: true });
      assert.equal(obsMasked.sessions[0].projectPath, "~/proj/***");
      assert.equal(obsMasked.usageSummary.totalCostUsd, "$**.**");
      assert.equal(controller.getHudSnapshot({ privacyMode: false }).sessions[0].projectPath, "E:\\secret\\project");

      // Handover receipt unmasked check
      const receipt = controller.buildAwayHandoverSummary({
        sessions: truthEngine.listSessions(),
        asks: approvalGate.listAsks(),
        usageSummary: usageLedger.summarizeUsage({ period: "24h", now }),
        quotas: [{ provider: "anthropic", remainingPct: 82, status: "ok" }],
        awaySince: now - 1800_000,
        now: now + 5000,
        privacyMode: false,
      });
      assert.equal(receipt.approvals.items[0].askId, ask.askId);
      assert.ok(typeof receipt.usage.costUsd === "number");
      assert.equal(receipt.usage.cacheHitRate, 0.75);

      const maskedReceipt = applyPrivacyMask(receipt, true);
      assert.equal(maskedReceipt.usage.costUsd, "$**.**");
    } finally {
      storage.close();
      rmSync(tmp, { recursive: true, force: true });
    }
  });
});
