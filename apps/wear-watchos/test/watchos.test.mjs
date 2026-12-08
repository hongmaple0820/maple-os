import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { encodeWearableFrame } from "@magpie-deck/plugin-wearable-bridge";
import { createWatchOsSession } from "../src/watch-protocol.mjs";

describe("@magpie-deck/wear-watchos", () => {
  it("updates WidgetKit quota gauge, dispatches wrist voice tasks, and enforces rk>=2 guard", () => {
    const watch = createWatchOsSession({ locale: "en" });

    const hi = encodeWearableFrame({
      busy: 4,
      qMin: 8,
      ask: {
        askId: "ask_aw_hi",
        fenceToken: 12,
        hostLabel: "MacBook-Pro",
        client: "claude",
        riskLevel: "high",
        summary: "git reset --hard HEAD~3",
      },
    });
    const state = watch.ingestCompactFrame(hi.json);
    assert.ok(state.frameBytes < 512);
    assert.equal(state.complication.busyCount, 4);
    assert.equal(state.complication.quotaMinPct, 8);
    assert.equal(state.guard.circuitBroken, true);
    assert.equal(watch.decidePendingAsk("allow-once").status, 403);
    assert.equal(watch.decidePendingAsk("deny").ok, true);

    const voice = watch.createVoiceTaskCommand({
      transcript: "Run the unit test suite cleanly",
      targetEnvironmentId: "env_pc_01",
      targetSessionId: "sess_1",
    });
    assert.equal(voice.ok, true);
    assert.equal(voice.surface, "watchos");
  });
});
