import { test } from "node:test";
import assert from "node:assert/strict";
import {
  buildVelaDecisionPayload,
  HAPTIC_PATTERNS,
  parseVelaCompactFrame,
  playMorseWaveform,
} from "../src/lib/protocol.mjs";

test("parseVelaCompactFrame enforces <=512B budget and honest 255 unknown quota", () => {
  const parsed = parseVelaCompactFrame(
    JSON.stringify({
      v: 1,
      ts: 1700000000,
      busy: 3,
      qMin: 255,
      ask: { id: "a1", ft: 9, nd: "4090", ag: "codex", rk: 2, sm: "git push --force" },
    })
  );
  assert.equal(parsed.qMinDisplay, "—");
  assert.equal(parsed.ask.highRiskLocked, true);
  assert.throws(() => parseVelaCompactFrame("x".repeat(600)), /exceeded 512B/);
});

test("buildVelaDecisionPayload enforces rk>=2 hardware approve lock & 4 Morse waveforms", () => {
  const highAsk = { id: "a1", ft: 9, rk: 2 };
  assert.throws(() => buildVelaDecisionPayload(highAsk, "allow-once"), /HIGH_RISK_CIRCUIT_BREAKER/);
  const denyJson = JSON.parse(buildVelaDecisionPayload(highAsk, "deny"));
  assert.equal(denyJson.action, "deny");
  assert.equal(denyJson.fenceToken, 9);

  const lowAsk = { id: "a2", ft: 10, rk: 0 };
  const allowJson = JSON.parse(buildVelaDecisionPayload(lowAsk, "allow-once"));
  assert.equal(allowJson.action, "allow-once");

  const pulsesFired = [];
  const scheduled = [];
  const fakeVib = { vibrate: (arg) => pulsesFired.push(arg) };
  const fakeTimer = (fn, delay) => scheduled.push({ fn, delay });

  assert.equal(Object.keys(HAPTIC_PATTERNS).length, 4);

  const highSchedule = playMorseWaveform(fakeVib, "high-risk-or-low-quota", fakeTimer);
  assert.deepEqual(
    highSchedule.map((p) => p.delayMs),
    [0, 360, 720]
  );
  assert.equal(pulsesFired.length, 1);
  for (const t of scheduled) t.fn();
  assert.equal(pulsesFired.length, 3);
  assert.deepEqual(
    pulsesFired.map((p) => p.mode),
    ["long", "long", "long"]
  );

  pulsesFired.length = 0;
  scheduled.length = 0;
  const collabSchedule = playMorseWaveform(fakeVib, "paper-plane-collab", fakeTimer);
  assert.equal(collabSchedule.length, 2);
  for (const t of scheduled) t.fn();
  assert.deepEqual(
    pulsesFired.map((p) => p.delayMs ?? p.durationMs),
    [45, 45]
  );

  const parsedCollab = parseVelaCompactFrame(
    JSON.stringify({ v: 1, ts: 1, busy: 1, qMin: 50, collab: true })
  );
  assert.equal(parsedCollab.collab, true);
});
