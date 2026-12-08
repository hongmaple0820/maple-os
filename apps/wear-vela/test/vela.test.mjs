import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { encodeWearableFrame } from "@magpie-deck/plugin-wearable-bridge";
import { VELA_SCREEN_SPEC, createVelaController } from "../src/lib/vela-controller.mjs";
import { buildRpk, validateVelaQuickApp } from "../scripts/build-rpk.mjs";

describe("@magpie-deck/wear-vela", () => {
  it("renders OLED 192x490 state, hides allow when rk >= 2, and blocks unsafe allow payloads", () => {
    assert.equal(VELA_SCREEN_SPEC.backgroundHex, "#000000");
    assert.equal(VELA_SCREEN_SPEC.widthPx, 192);
    const ctrl = createVelaController({ locale: "zh" });

    const hi = encodeWearableFrame({
      busy: 2,
      qMin: 9,
      locale: "zh",
      ask: {
        askId: "ask_vela_hi",
        fenceToken: 7,
        hostLabel: "Home-PC",
        client: "codex",
        riskLevel: "critical",
        summary: "rm -rf /workspace/data",
      },
    });
    const hiView = ctrl.applyCompactFrame(hi.json);
    assert.ok(hiView.frameBytes < 512);
    assert.equal(hiView.circuitBroken, true);
    assert.equal(hiView.canApproveOnWrist, false);
    assert.deepEqual(hiView.visibleActions, ["deny", "open-on-phone"]);
    assert.equal(ctrl.buildDecisionPayload("allow-once").status, 403);
    assert.equal(ctrl.buildDecisionPayload("deny").ok, true);

    const low = encodeWearableFrame({
      busy: 1,
      qMin: 64,
      locale: "zh",
      ask: {
        askId: "ask_vela_lo",
        fenceToken: 8,
        hostLabel: "Home-PC",
        client: "claude",
        riskLevel: "low",
        summary: "npm test",
      },
    });
    const loView = ctrl.applyCompactFrame(low.json);
    assert.equal(loView.canApproveOnWrist, true);
    const allow = ctrl.buildDecisionPayload("allow-once");
    assert.equal(allow.ok, true);
    assert.equal(allow.surface, "vela");
    assert.equal(allow.fenceToken, 8);
  });

  it("validates Xiaomi Vela QuickApp structure and packages a verified .rpk archive", () => {
    const check = validateVelaQuickApp();
    assert.equal(check.ok, true, check.errors.join("; "));
    const tmpOut = mkdtempSync(join(tmpdir(), "magpie-vela-rpk-"));
    try {
      const rpk = buildRpk({ outDir: tmpOut });
      assert.equal(rpk.ok, true);
      assert.ok(existsSync(rpk.path));
      assert.ok(rpk.size > 100);
      assert.match(rpk.file, /\.rpk$/);
    } finally {
      rmSync(tmpOut, { recursive: true, force: true });
    }
  });
});
