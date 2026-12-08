import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  PHASES,
  SOURCE_KINDS,
  UNKNOWN_ROOTS,
  RISK_LEVELS,
  ASK_KINDS,
  DECISION_ACTIONS,
  ORIGIN_MODES,
  COST_QUALITIES,
  PLUGIN_TIERS,
  PLUGIN_PERMISSIONS,
  MCP_TOOL_NAMES,
  WEARABLE_SURFACES,
  IM_SURFACES,
  SQLITE_TABLES,
  SQLITE_INDEXES,
  SQLITE_SCHEMA_DDL,
  MCP_TOOL_CONTRACTS,
  validateMcpToolCall,
  isValidUnknownReason,
  validateUnifiedSession,
  validateUnifiedAsk,
  validateDeckPluginManifest,
  validateDaemonLock,
  validateMeshPeer,
  encodeWearableCompactFrame,
  validateWearableCompactFrame,
  validatePetPackV1,
  validateStageToRustMsg,
  validateRustToStageMsg,
} from "../src/index.mjs";

describe("@magpie-deck/contracts enums and SQLite DDL", () => {
  it("exports frozen canonical enums", () => {
    assert.deepEqual(PHASES, ["running", "waiting", "idle", "ended", "unknown"]);
    assert.deepEqual(SOURCE_KINDS, ["events", "tap", "registry", "transcript", "mtime", "none"]);
    assert.deepEqual(UNKNOWN_ROOTS, [
      "no-truth-source",
      "no-evidence",
      "unread",
      "tap-mismatch",
      "decode",
      "seq-gap",
    ]);
    assert.deepEqual(RISK_LEVELS, ["low", "medium", "high", "critical"]);
    assert.deepEqual(ASK_KINDS, ["approval", "question", "plan-review"]);
    assert.deepEqual(DECISION_ACTIONS, ["allow-once", "allow-always", "deny"]);
    assert.deepEqual(ORIGIN_MODES, ["attached-external", "managed-deck"]);
    assert.deepEqual(COST_QUALITIES, ["exact", "backfilled", "approximate", "unknown"]);
    assert.deepEqual(PLUGIN_TIERS, ["builtin-worker", "community-sandbox"]);
    assert.equal(PLUGIN_PERMISSIONS.length, 10);
    assert.equal(MCP_TOOL_NAMES.length, 10);
    assert.ok(WEARABLE_SURFACES.includes("vela"));
    assert.ok(IM_SURFACES.includes("wecom"));
  });

  it("executes SQLITE_SCHEMA_DDL cleanly in node:sqlite and creates 5 tables + 3 indexes", () => {
    const db = new DatabaseSync(":memory:");
    db.exec(SQLITE_SCHEMA_DDL);
    const tables = db
      .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
      .all()
      .map((r) => r.name);
    const indexes = db
      .prepare("SELECT name FROM sqlite_master WHERE type='index' AND name LIKE 'idx_%' ORDER BY name")
      .all()
      .map((r) => r.name);
    assert.deepEqual(tables, [...SQLITE_TABLES].sort());
    assert.deepEqual(indexes, [...SQLITE_INDEXES].sort());
    db.close();
  });
});

describe("@magpie-deck/contracts truth and session validators", () => {
  const baseSession = {
    id: "sess_1",
    environmentId: "env_1234567890abcdef",
    hostLabel: "WORKSTATION-4090",
    client: "claude",
    originMode: "attached-external",
    title: "Refactor truth engine",
    projectPath: "E:\\project\\demo",
    phase: "running",
    presence: "online",
    source: {
      kind: "events",
      verified: true,
      rule: "hook:pre_tool_use",
      seq: 12,
      observedAt: 1796582400000,
    },
  };

  it("accepts a valid verified UnifiedSession", () => {
    const res = validateUnifiedSession(baseSession);
    assert.equal(res.ok, true);
    assert.deepEqual(res.errors, []);
  });

  it("enforces ironclad rule: source.kind === 'mtime' requires phase === 'unknown'", () => {
    const bad = {
      ...baseSession,
      phase: "running",
      source: { kind: "mtime", verified: false, observedAt: 1796582400000 },
    };
    const res = validateUnifiedSession(bad);
    assert.equal(res.ok, false);
    assert.match(res.errors[0], /mtime/);

    const good = {
      ...bad,
      phase: "unknown",
      unknown: { reason: "no-truth-source" },
    };
    assert.equal(validateUnifiedSession(good).ok, true);
  });

  it("validates closed-set unknown reasons and rejects whitespace prose", () => {
    assert.equal(isValidUnknownReason("no-truth-source"), true);
    assert.equal(isValidUnknownReason("decode:invalid-json-line"), true);
    assert.equal(isValidUnknownReason("seq-gap:expected-5-got-8"), true);
    assert.equal(isValidUnknownReason("decode:has whitespace"), false);
    assert.equal(isValidUnknownReason("arbitrary prose"), false);
    assert.equal(isValidUnknownReason("decode:"), false);

    const unknownMissingReason = {
      ...baseSession,
      phase: "unknown",
      source: { kind: "transcript", verified: false, observedAt: 1000 },
    };
    assert.equal(validateUnifiedSession(unknownMissingReason).ok, false);

    const unknownValid = {
      ...unknownMissingReason,
      unknown: { reason: "seq-gap:10->13" },
    };
    assert.equal(validateUnifiedSession(unknownValid).ok, true);
  });
});

describe("@magpie-deck/contracts ask, manifest, lock, mesh, wearable, petpack, rust IPC", () => {
  it("validates UnifiedAsk with non-negative integer fenceToken", () => {
    const ask = {
      askId: "ask_88",
      sessionId: "sess_1",
      environmentId: "env_1234567890abcdef",
      kind: "approval",
      fenceToken: 42,
      toolName: "bash",
      summary: "Run npm test",
      rawArguments: '{"command":"npm test"}',
      riskLevel: "low",
      riskReasons: ["read-only test command"],
      createdAt: 1000,
      expiresAt: 601000,
    };
    assert.equal(validateUnifiedAsk(ask).ok, true);
    assert.equal(validateUnifiedAsk({ ...ask, fenceToken: -1 }).ok, false);
    assert.equal(validateUnifiedAsk({ ...ask, fenceToken: 1.5 }).ok, false);
  });

  it("validates DeckPluginManifest and enforces allowedHosts for network:outbound", () => {
    const manifest = {
      id: "@community/weather-widget",
      name: { en: "Weather Widget", zh: "天气挂件" },
      version: "0.1.0",
      tier: "community-sandbox",
      main: "./index.mjs",
      activationEvents: ["onStartup"],
      permissions: ["sessions:read", "network:outbound"],
      allowedHosts: ["api.example.com"],
    };
    assert.equal(validateDeckPluginManifest(manifest).ok, true);
    assert.equal(
      validateDeckPluginManifest({ ...manifest, allowedHosts: [] }).ok,
      false,
    );
    assert.equal(
      validateDeckPluginManifest({ ...manifest, allowedHosts: undefined }).ok,
      false,
    );
  });

  it("validates DaemonLock and MeshPeer (https/wss only)", () => {
    const lock = {
      version: 1,
      pid: 24816,
      environmentId: "env_9f4c2a7b1e8d",
      hostName: "WORKSTATION-4090",
      httpPort: 3477,
      wsPort: 3478,
      ipcPipe: "\\\\.\\pipe\\magpie-deck-ipc",
      tokenHash: "sha256:abcdef0123456789",
      capabilities: ["truth-v2", "approval-fence"],
      startedAt: 1796582400000,
    };
    assert.equal(validateDaemonLock(lock).ok, true);
    assert.equal(validateDaemonLock({ ...lock, tokenHash: "plain" }).ok, false);

    const peer = {
      environmentId: "env_9f4c2a7b1e8d",
      hostLabel: "Home-4090",
      publicKeyHex: "0123456789abcdef0123456789abcdef",
      routes: [{ type: "tailscale", url: "wss://100.64.0.10:3478/mesh/v1", latencyMs: 12 }],
      trustHash: "sha256:deadbeefcafebabe",
      lastSeenAt: 1796582400000,
      createdAt: 1796582400000,
    };
    assert.equal(validateMeshPeer(peer).ok, true);
    assert.equal(
      validateMeshPeer({
        ...peer,
        routes: [{ type: "tailscale", url: "ws://100.64.0.10:3478" }],
      }).ok,
      false,
    );
  });

  it("encodes and validates WearableCompactFrame strictly < 512 UTF-8 bytes", () => {
    const longSummary = "Run very long command: " + "中".repeat(250);
    const encoded = encodeWearableCompactFrame({
      v: 1,
      ts: 1796582405,
      busy: 2,
      qMin: 34,
      ask: {
        id: "a88",
        ft: 42,
        nd: "4090",
        ag: "claude",
        rk: 1,
        sm: longSummary,
      },
    });
    assert.equal(encoded.ok, true);
    assert.ok(encoded.byteLength < 512);
    assert.equal(validateWearableCompactFrame(encoded.json).ok, true);

    const oversized = {
      v: 1,
      ts: 1796582405,
      busy: 1,
      qMin: 50,
      ask: {
        id: "a88",
        ft: 1,
        nd: "4090",
        ag: "claude",
        rk: 0,
        sm: "x".repeat(600),
      },
    };
    assert.equal(validateWearableCompactFrame(oversized).ok, false);
  });

  it("validates PetPackV1 and Rust IPC messages", () => {
    const pack = {
      schema: "magpie-deck.petpack.v1",
      id: "pip-cyber-magpie",
      name: { en: "Pip", zh: "小鹊" },
      renderer: "svg-rig",
      metrics: {
        baseWidth: 96,
        baseHeight: 96,
        groundOffsetY: 6,
        bubbleAnchorY: -14,
        hitboxPolygon: [[16, 12], [80, 12], [84, 88], [12, 88]],
      },
      vocab: {
        idle: ["breath", "blink"],
        working: ["type-fast"],
      },
    };
    assert.equal(validatePetPackV1(pack).ok, true);

    assert.equal(
      validateStageToRustMsg({
        cmd: "update_hit_rects",
        monitorId: "DISPLAY1",
        rects: [{ id: "hud", x: 0, y: 0, w: 400, h: 48, interactive: true }],
      }).ok,
      true,
    );
    assert.equal(
      validateRustToStageMsg({
        evt: "hotkey_decision",
        slot: 1,
        action: "allow-once",
      }).ok,
      true,
    );
    assert.equal(
      validateRustToStageMsg({
        evt: "hotkey_decision",
        slot: 99,
        action: "allow-once",
      }).ok,
      false,
    );
  });

  it("validates all 10 MCP_TOOL_CONTRACTS accurately", () => {
    assert.equal(Object.keys(MCP_TOOL_CONTRACTS).length, 10);
    assert.equal(validateMcpToolCall("list_sessions", {}).ok, true);
    assert.equal(validateMcpToolCall("list_sessions", { extra: 1 }).ok, false);
    assert.equal(validateMcpToolCall("send_message", { to: "s1", text: "hi" }).ok, true);
    assert.equal(validateMcpToolCall("send_message", { to: "s1" }).ok, false);
    assert.equal(validateMcpToolCall("get_usage_summary", { period: "7d" }).ok, true);
    assert.equal(validateMcpToolCall("get_usage_summary", { period: "1y" }).ok, false);
    assert.equal(
      validateMcpToolCall("update_hud_settings", { hudMode: "notch", opacity: 0.9, currency: "CNY" }).ok,
      true,
    );
    assert.equal(
      validateMcpToolCall("update_hud_settings", { opacity: 0.1 }).ok,
      false,
    );
    assert.equal(validateMcpToolCall("get_reset_radar", { provider: "claude", refresh: true }).ok, true);
    assert.equal(validateMcpToolCall("get_ai_briefing", { section: "hf", query: "agent" }).ok, true);
    assert.equal(validateMcpToolCall("get_free_token_deals", { refresh: false }).ok, true);
  });
});
