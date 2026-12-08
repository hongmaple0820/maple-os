import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { encodeWearableFrame } from "@magpie-deck/plugin-wearable-bridge";
import { createHarmonyController, isHuaweiHostBrand } from "../src/harmony-controller.mjs";

describe("@magpie-deck/wear-harmony", () => {
  it("routes via Wear Engine P2P on Huawei hosts and degrades to Tier 1 fallback on non-Huawei phones", () => {
    assert.equal(isHuaweiHostBrand("HUAWEI"), true);
    assert.equal(isHuaweiHostBrand("Xiaomi"), false);

    const frame = encodeWearableFrame({
      busy: 1,
      qMin: 45,
      locale: "zh",
      ask: {
        askId: "ask_hw_1",
        fenceToken: 3,
        hostLabel: "Lab-PC",
        client: "claude",
        riskLevel: "low",
        summary: "git status",
      },
    });

    const hwCtrl = createHarmonyController({ hostBrand: "Huawei", locale: "zh" });
    const hwOut = hwCtrl.routeCompactFrame(frame.json);
    assert.equal(hwOut.transport, "wear-engine-p2p");
    assert.equal(hwCtrl.decideOnWatch("allow-once").surface, "harmony");

    const nonHwCtrl = createHarmonyController({ hostBrand: "Samsung", locale: "en" });
    const fbOut = nonHwCtrl.routeCompactFrame(frame.json);
    assert.equal(fbOut.transport, "tier1-messaging-fallback");
    assert.equal(fbOut.fallbackNotification.style, "MessagingStyle");
  });

  it("blocks high-risk approval attempts on watch with 403", () => {
    const hiFrame = encodeWearableFrame({
      busy: 1,
      qMin: 20,
      ask: {
        askId: "ask_hw_hi",
        fenceToken: 9,
        hostLabel: "Prod-PC",
        client: "codex",
        riskLevel: "critical",
        summary: "git push --force origin main",
      },
    });
    const hwCtrl = createHarmonyController({ hostBrand: "Honor" });
    const routed = hwCtrl.routeCompactFrame(hiFrame.json);
    assert.equal(routed.guard.circuitBroken, true);
    assert.equal(hwCtrl.decideOnWatch("allow-once").status, 403);
    assert.equal(hwCtrl.decideOnWatch("deny").ok, true);
  });
});
