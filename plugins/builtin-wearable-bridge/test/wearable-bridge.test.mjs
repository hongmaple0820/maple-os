/**
 * @fileoverview Comprehensive tests for @magpie-deck/plugin-wearable-bridge & daemon /api/wearable/* routes.
 */

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  HAPTIC_WAVEFORMS,
  MANIFEST,
  VENDOR_SUMMARY_LIMITS,
  buildAndroidMessagingNotification,
  decodeWearableFrame,
  encodeWearableFrame,
  evaluateWristActions,
  guardWristDecision,
  handleAvrcpMediaCommand,
  selectHapticPattern,
} from "../src/index.mjs";
import { startDaemon } from "../../../apps/daemon/src/index.mjs";

describe("@magpie-deck/plugin-wearable-bridge", () => {
  it("encodes compact frames strictly < 512 UTF-8 bytes even with huge CJK summaries", () => {
    const longCjk = "删除生产环境数据库并强推代码分支".repeat(40);
    const { frame, json, bytes } = encodeWearableFrame({
      ts: 1700000100,
      busy: 3,
      qMin: 18,
      locale: "zh",
      ask: {
        askId: "ask_cjk_1",
        fenceToken: 42,
        hostLabel: "Dev-Win11",
        client: "claude-code",
        riskLevel: "low",
        summary: longCjk,
      },
    });
    assert.ok(bytes < 512, `Expected <512 bytes, got ${bytes}`);
    assert.equal(Buffer.byteLength(json, "utf8"), bytes);
    assert.equal(frame.ask.rk, 0);
    const decoded = decodeWearableFrame(json);
    assert.equal(decoded.frame.ask.id, "ask_cjk_1");
  });

  it("provides all 4 Blueprint §9.4 haptic waveforms and triggers highRiskOrLowQuota under 10% quota", () => {
    assert.deepEqual(selectHapticPattern({ eventType: "task-done" }).pattern, HAPTIC_WAVEFORMS.taskDone);
    assert.deepEqual(selectHapticPattern({ eventType: "ask", riskLevel: "low" }).pattern, HAPTIC_WAVEFORMS.askLowMed);
    assert.deepEqual(selectHapticPattern({ eventType: "paper-plane" }).pattern, HAPTIC_WAVEFORMS.paperPlane);
    assert.deepEqual(
      selectHapticPattern({ eventType: "ask", riskLevel: "low", quotaMinPct: 7 }).pattern,
      HAPTIC_WAVEFORMS.highRiskOrLowQuota,
    );
    assert.deepEqual(
      selectHapticPattern({ eventType: "ask", riskLevel: "critical" }).pattern,
      HAPTIC_WAVEFORMS.highRiskOrLowQuota,
    );
    assert.equal(MANIFEST.id, "@builtin/wearable-bridge");
  });

  it("physically hides approve actions and blocks 403 when rk >= 2", () => {
    const highAsk = {
      askId: "ask_hi_1",
      fenceToken: 5,
      hostLabel: "Dev-PC",
      client: "codex",
      riskLevel: "critical",
      summary: "rm -rf /workspace/prod",
    };

    const guard = evaluateWristActions(highAsk, { locale: "zh" });
    assert.equal(guard.rk, 3);
    assert.equal(guard.circuitBroken, true);
    assert.equal(guard.canApproveOnWrist, false);
    assert.equal(guard.visibleActions.includes("allow-once"), false);
    assert.ok(guard.visibleActions.includes("open-on-phone"));

    const blocked = guardWristDecision({ ask: highAsk, action: "allow-once", surface: "vela" });
    assert.equal(blocked.ok, false);
    assert.equal(blocked.status, 403);
    assert.equal(blocked.code, "WEARABLE_HIGH_RISK_BLOCKED");

    const denyAllowed = guardWristDecision({ ask: highAsk, action: "deny", surface: "vela" });
    assert.equal(denyAllowed.ok, true);
  });

  it("builds Tier 1 MessagingStyle notifications with vendor truncation and restricts AVRCP to rk === 0", () => {
    const lowAsk = {
      askId: "ask_low_1",
      fenceToken: 1,
      hostLabel: "Workstation",
      client: "magpie",
      riskLevel: "low",
      summary: "Run npm test across all packages with full verbose logs and verify exit code cleanly ".repeat(4),
    };
    const xiaomiNotif = buildAndroidMessagingNotification({
      ask: lowAsk,
      vendor: "xiaomi",
      locale: "en",
      blindAvrcpEnabled: true,
    });
    assert.equal(xiaomiNotif.style, "MessagingStyle");
    assert.ok(xiaomiNotif.textBytes <= VENDOR_SUMMARY_LIMITS.xiaomi);
    assert.equal(xiaomiNotif.actions.length, 3);
    assert.equal(xiaomiNotif.blindAvrcpReady, true);
    assert.equal(xiaomiNotif.remoteInputKey, "magpie_reply");

    const medAsk = { ...lowAsk, riskLevel: "medium" };
    assert.equal(handleAvrcpMediaCommand({ taps: 3, ask: lowAsk }).action, "allow-once");
    assert.equal(handleAvrcpMediaCommand({ taps: 3, ask: medAsk }).status, 403);
    assert.equal(handleAvrcpMediaCommand({ taps: 3, ask: medAsk }).code, "AVRCP_LOW_RISK_ONLY");

    const critNotif = buildAndroidMessagingNotification({
      ask: { ...lowAsk, riskLevel: "high", summary: "git reset --hard HEAD~5" },
      vendor: "samsung",
    });
    assert.equal(critNotif.circuitBroken, true);
    assert.equal(critNotif.actions.some((a) => a.id === "allow-once"), false);
  });

  it("serves /api/wearable/frame and enforces /api/wearable/decide end-to-end on real magpie-deckd", async () => {
    const homeDir = mkdtempSync(join(tmpdir(), "magpie-wear-bridge-"));
    const daemon = await startDaemon({ homeDir, walCheckpointIntervalMs: 0 });
    try {
      daemon.truthEngine.upsertSession({
        id: "wear-s1",
        environmentId: daemon.environmentId,
        hostLabel: "Studio-PC",
        client: "claude",
        originMode: "attached-external",
        title: "Wearable test",
        projectPath: "E:/proj/wear",
        phase: "waiting",
        source: { kind: "events", verified: true, observedAt: Date.now() },
      });

      const highAsk = daemon.approvalGate.createAsk({
        askId: "ask_wear_hi",
        sessionId: "wear-s1",
        environmentId: daemon.environmentId,
        toolName: "run_command",
        summary: "Wipe artifacts",
        rawArguments: '{"command":"rm -rf dist"}',
      });
      const lowAsk = daemon.approvalGate.createAsk({
        askId: "ask_wear_low",
        sessionId: "wear-s1",
        environmentId: daemon.environmentId,
        toolName: "read_file",
        summary: "Inspect package.json",
        rawArguments: '{"path":"package.json"}',
      });

      const resFrame = await fetch(`${daemon.baseUrl}/api/wearable/frame?vendor=huawei&locale=zh`, {
        headers: { Authorization: `Bearer ${daemon.token}` },
      });
      assert.equal(resFrame.status, 200);
      const frameBody = await resFrame.json();
      assert.equal(frameBody.ok, true);
      assert.ok(frameBody.bytes < 512);
      assert.equal(frameBody.guard.circuitBroken, true);
      assert.equal(frameBody.notification.actions.some((a) => a.id === "allow-once"), false);

      // High-risk approve from watch -> 403 blocked
      const resBlocked = await fetch(`${daemon.baseUrl}/api/wearable/decide`, {
        method: "POST",
        headers: { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" },
        body: JSON.stringify({
          askId: highAsk.askId,
          fenceToken: highAsk.fenceToken,
          action: "allow-once",
          surface: "harmony",
        }),
      });
      assert.equal(resBlocked.status, 403);
      const blockedJson = await resBlocked.json();
      assert.equal(blockedJson.code, "WEARABLE_HIGH_RISK_BLOCKED");

      // Low-risk approve from watch -> 200 ok
      const resLowOk = await fetch(`${daemon.baseUrl}/api/wearable/decide`, {
        method: "POST",
        headers: { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" },
        body: JSON.stringify({
          askId: lowAsk.askId,
          fenceToken: lowAsk.fenceToken,
          action: "allow-once",
          surface: "vela",
        }),
      });
      assert.equal(resLowOk.status, 200);
      const lowJson = await resLowOk.json();
      assert.equal(lowJson.ok, true);
      assert.equal(lowJson.bySurface, "vela");
    } finally {
      await daemon.stop();
      rmSync(homeDir, { recursive: true, force: true });
    }
  });
});
