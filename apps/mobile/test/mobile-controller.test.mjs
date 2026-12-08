/**
 * @fileoverview Tests for @magpie-deck/mobile controller & wearable Nitro bridge.
 */

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startDaemon } from "../../daemon/src/index.mjs";
import { MultiNodeClient } from "@magpie-deck/client-runtime";
import {
  PTY_MOBILE_QUICK_KEYS,
  createMobileController,
  createWearableNativeBridge,
} from "../src/index.mjs";

describe("@magpie-deck/mobile controller", () => {
  it("supports en/zh switching, PTY quickbar mapping, and biometric gate on high-risk asks", async () => {
    const homeDir = mkdtempSync(join(tmpdir(), "magpie-mob-"));
    const daemon = await startDaemon({ homeDir, walCheckpointIntervalMs: 0 });
    let bioCalled = false;

    const client = new MultiNodeClient({
      hostLabel: "RN-Android",
      allowLoopback: true,
      allowInsecureHttpInTest: true,
    });

    const controller = createMobileController({
      locale: "zh",
      client,
      biometricVerifier: async () => {
        bioCalled = true;
        return { verified: false }; // simulate user cancelling biometric prompt first
      },
    });

    try {
      daemon.truthEngine.upsertSession({
        id: "mob-s1",
        environmentId: daemon.environmentId,
        hostLabel: "Dev-PC",
        client: "claude",
        originMode: "attached-external",
        title: "Clean dist",
        projectPath: "E:/proj/demo",
        phase: "waiting",
        source: { kind: "events", verified: true, observedAt: Date.now() },
      });

      const highAsk = daemon.approvalGate.createAsk({
        askId: "ask_mob_hi",
        sessionId: "mob-s1",
        environmentId: daemon.environmentId,
        kind: "approval",
        toolName: "run_command",
        summary: "Clean build",
        rawArguments: '{"command":"rm -rf dist"}',
      });

      const pair = await fetch(`${daemon.baseUrl}/api/mesh/pair`, {
        method: "POST",
        headers: { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" },
        body: JSON.stringify({ baseUrl: daemon.baseUrl, allowLoopback: true }),
      }).then((r) => r.json());

      await controller.pairByQr(pair.pairingUrl);
      const view = controller.getViewState();
      assert.equal(view.locale, "zh");
      assert.equal(view.asks.length, 1);
      assert.equal(view.asks[0].requiresBiometricConfirm, true);
      assert.equal(view.ptyQuickKeys.length, PTY_MOBILE_QUICK_KEYS.length);
      assert.equal(controller.resolveQuickKeySequence("ctrl-c"), "\x03");

      // Biometric cancelled -> blocked
      const blocked = await controller.decideAsk(daemon.environmentId, highAsk.askId, {
        fenceToken: highAsk.fenceToken,
        action: "allow-once",
        riskLevel: highAsk.riskLevel,
      });
      assert.equal(bioCalled, true);
      assert.equal(blocked.ok, false);
      assert.equal(blocked.code, "BIOMETRIC_CONFIRMATION_REQUIRED");

      // Confirmed -> approved
      const allowed = await controller.decideAsk(daemon.environmentId, highAsk.askId, {
        fenceToken: highAsk.fenceToken,
        action: "allow-once",
        riskLevel: highAsk.riskLevel,
        biometricConfirmed: true,
      });
      assert.equal(allowed.ok, true);

      const bridge = createWearableNativeBridge();
      const pushed = await bridge.pushCompactFrame('{"v":1,"ts":1,"busy":1,"qMin":50}');
      assert.equal(pushed.ok, true);
      await assert.rejects(() => bridge.pushCompactFrame("x".repeat(600)), /< 512 UTF-8 bytes/);
    } finally {
      client.disconnectAll();
      await daemon.stop();
      rmSync(homeDir, { recursive: true, force: true });
    }
  });
});
