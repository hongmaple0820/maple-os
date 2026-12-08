/**
 * @fileoverview Xiaomi Vela 192x490 OLED controller for Magpie Deck.
 */

import { normalizeLocale, t } from "@magpie-deck/i18n";
import { decodeWearableFrame, evaluateWristActions, guardWristDecision } from "@magpie-deck/plugin-wearable-bridge";

export const VELA_SCREEN_SPEC = Object.freeze({
  widthPx: 192,
  heightPx: 490,
  backgroundHex: "#000000",
});

export function createVelaController({ locale = "en" } = {}) {
  let normLocale = normalizeLocale(locale);
  let lastFrame = null;

  function applyCompactFrame(payload) {
    const { frame, bytes } = decodeWearableFrame(payload);
    lastFrame = frame;
    const guard = evaluateWristActions(frame.ask, {
      locale: normLocale,
      quotaMinPct: frame.qMin,
    });

    return {
      screen: VELA_SCREEN_SPEC,
      locale: normLocale,
      frameBytes: bytes,
      title: t(normLocale, "app.name"),
      busy: frame.busy,
      qMinText: frame.qMin === null ? "--%" : `${Math.round(frame.qMin)}%`,
      hasAsk: Boolean(frame.ask),
      ask: frame.ask ?? null,
      circuitBroken: guard.circuitBroken,
      canApproveOnWrist: guard.canApproveOnWrist,
      visibleActions: guard.visibleActions,
      hapticPattern: [...guard.haptic.pattern],
      warnText: guard.warningText ?? "",
      allowLabel: t(normLocale, "approvals.allowOnce"),
      denyLabel: t(normLocale, "approvals.deny"),
      idleText: t(normLocale, "hud.waiting"),
    };
  }

  function buildDecisionPayload(action, actorId = "vela-band") {
    if (!lastFrame?.ask) {
      return { ok: false, status: 404, code: "ASK_NOT_FOUND", error: "No active ask on Vela" };
    }
    const check = guardWristDecision({
      ask: lastFrame.ask,
      action,
      surface: "vela",
      locale: normLocale,
    });
    if (!check.ok) return check;
    return {
      ok: true,
      askId: lastFrame.ask.id,
      fenceToken: lastFrame.ask.ft,
      action,
      surface: "vela",
      actorId,
    };
  }

  return Object.freeze({
    applyCompactFrame,
    buildDecisionPayload,
    getState: () => (lastFrame ? applyCompactFrame(lastFrame) : null),
    setLocale: (next) => {
      normLocale = normalizeLocale(next);
      return normLocale;
    },
  });
}
