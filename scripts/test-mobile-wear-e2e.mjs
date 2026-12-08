/**
 * @fileoverview End-to-end live integration test spanning:
 *   magpie-deckd <-> Mobile RN Controller <-> Wear Vela / Wear Harmony / Wear watchOS <-> IM Bot Bus.
 */

import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startDaemon } from "../apps/daemon/src/index.mjs";
import { MultiNodeClient } from "../packages/client-runtime/src/index.mjs";
import { createMobileController } from "../apps/mobile/src/index.mjs";
import { createVelaController } from "../apps/wear-vela/src/lib/vela-controller.mjs";
import { createHarmonyController } from "../apps/wear-harmony/src/harmony-controller.mjs";
import { createWatchOsSession } from "../apps/wear-watchos/src/watch-protocol.mjs";

const homeDir = mkdtempSync(join(tmpdir(), "magpie-e2e-bridge-"));
const daemon = await startDaemon({ homeDir, walCheckpointIntervalMs: 0, locale: "zh" });

const client = new MultiNodeClient({
  hostLabel: "E2E-RN-Pixel",
  allowLoopback: true,
  allowInsecureHttpInTest: true,
});

try {
  const now = Date.now();
  daemon.truthEngine.upsertSession({
    id: "e2e-s1",
    environmentId: daemon.environmentId,
    hostLabel: "Dev-PC",
    client: "claude-code",
    originMode: "managed-deck",
    title: "Cross-device approval bridge",
    projectPath: "E:/secret/client-app",
    phase: "waiting",
    source: { kind: "events", verified: true, observedAt: now },
  });

  const lowAsk = daemon.approvalGate.createAsk({
    askId: "ask_e2e_low",
    sessionId: "e2e-s1",
    environmentId: daemon.environmentId,
    toolName: "run_command",
    summary: "npm test",
    rawArguments: "npm test",
    now: now - 500,
  });
  const critAsk = daemon.approvalGate.createAsk({
    askId: "ask_e2e_crit",
    sessionId: "e2e-s1",
    environmentId: daemon.environmentId,
    toolName: "run_command",
    summary: "Wipe dist",
    rawArguments: '{"command":"rm -rf dist"}',
    now,
  });

  // 1. Mobile RN P2P pairing & biometric high-risk gate
  const pair = await fetch(`${daemon.baseUrl}/api/mesh/pair`, {
    method: "POST",
    headers: { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ baseUrl: daemon.baseUrl, allowLoopback: true }),
  }).then((r) => r.json());

  const mobile = createMobileController({
    locale: "zh",
    client,
    biometricVerifier: async () => ({ verified: false }),
  });
  await mobile.pairByQr(pair.pairingUrl);
  const mobileState = mobile.getViewState();
  assert.equal(mobileState.asks.length, 2);

  const blockedMobile = await mobile.decideAsk(daemon.environmentId, critAsk.askId, {
    fenceToken: critAsk.fenceToken,
    action: "allow-once",
    riskLevel: critAsk.riskLevel,
  });
  assert.equal(blockedMobile.code, "BIOMETRIC_CONFIRMATION_REQUIRED");

  // 2. Wearable compact frame (< 512B) fed into Vela, Harmony & watchOS controllers
  const wearFrame = await fetch(`${daemon.baseUrl}/api/wearable/frame?vendor=xiaomi&locale=zh`, {
    headers: { Authorization: `Bearer ${daemon.token}` },
  }).then((r) => r.json());
  assert.equal(wearFrame.ok, true);
  assert.ok(wearFrame.bytes < 512);
  assert.equal(wearFrame.guard.circuitBroken, true);

  const vela = createVelaController({ locale: "zh" });
  assert.equal(vela.applyCompactFrame(wearFrame.json).canApproveOnWrist, false);
  assert.equal(vela.buildDecisionPayload("allow-once").status, 403);

  const harmony = createHarmonyController({ hostBrand: "Huawei", locale: "zh" });
  assert.equal(harmony.routeCompactFrame(wearFrame.json).guard.circuitBroken, true);
  assert.equal(harmony.decideOnWatch("allow-once").status, 403);

  const watch = createWatchOsSession({ locale: "zh" });
  assert.equal(watch.ingestCompactFrame(wearFrame.json).guard.circuitBroken, true);
  assert.equal(watch.decidePendingAsk("allow-once").status, 403);

  // Daemon-side enforcement: high-risk approve -> 403, low-risk approve -> 200 on vela
  const daemonCritWear = await fetch(`${daemon.baseUrl}/api/wearable/decide`, {
    method: "POST",
    headers: { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ askId: critAsk.askId, fenceToken: critAsk.fenceToken, action: "allow-once", surface: "vela" }),
  });
  assert.equal(daemonCritWear.status, 403);

  const daemonLowWear = await fetch(`${daemon.baseUrl}/api/wearable/decide`, {
    method: "POST",
    headers: { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ askId: lowAsk.askId, fenceToken: lowAsk.fenceToken, action: "allow-once", surface: "vela" }),
  });
  assert.equal(daemonLowWear.status, 200);

  // 3. IM Bot bind -> stat -> critical circuit breaker -> Bilibili danmaku isolation
  const headers = { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" };
  const bind = await fetch(`${daemon.baseUrl}/api/im/bind-code`, {
    method: "POST",
    headers,
    body: JSON.stringify({ channel: "qq-official" }),
  }).then((r) => r.json());
  const bound = await fetch(`${daemon.baseUrl}/api/im/inbound/qq-official`, {
    method: "POST",
    headers,
    body: JSON.stringify({ externalUid: "qq_owner_1", text: bind.commandHint }),
  });
  assert.equal(bound.status, 200);

  const imBlocked = await fetch(`${daemon.baseUrl}/api/im/inbound/qq-official`, {
    method: "POST",
    headers,
    body: JSON.stringify({ externalUid: "qq_owner_1", text: "#1" }),
  });
  assert.equal(imBlocked.status, 403);
  assert.equal((await imBlocked.json()).code, "HIGH_RISK_CIRCUIT_BREAKER");

  const danmakuOk = await fetch(`${daemon.baseUrl}/api/im/inbound/bilibili-danmaku`, {
    method: "POST",
    headers,
    body: JSON.stringify({ rawPayload: { uid: 77, uname: "BiliFan", msg: "#投喂" } }),
  }).then((r) => r.json());
  assert.equal(danmakuOk.ok, true);
  assert.equal(danmakuOk.cue, "feed");

  console.log("E2E mobile + wearable + IM bridge integration passed.");
} finally {
  client.disconnectAll();
  await daemon.stop();
  rmSync(homeDir, { recursive: true, force: true });
}
