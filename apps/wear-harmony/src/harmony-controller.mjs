/**
 * @fileoverview Huawei Wear Engine controller with non-Huawei Tier 1 notification fallback.
 */

import { normalizeLocale, t } from "@magpie-deck/i18n";
import {
  buildAndroidMessagingNotification,
  decodeWearableFrame,
  evaluateWristActions,
  guardWristDecision,
} from "@magpie-deck/plugin-wearable-bridge";

export function isHuaweiHostBrand(hostBrand = "") {
  const s = String(hostBrand || "").trim().toLowerCase();
  return s.includes("huawei") || s.includes("honor");
}

export function createHarmonyController({ hostBrand = "huawei", locale = "en" } = {}) {
  let normLocale = normalizeLocale(locale);
  let lastFrame = null;

  function routeCompactFrame(payload) {
    const { frame, bytes } = decodeWearableFrame(payload);
    lastFrame = frame;
    const guard = evaluateWristActions(frame.ask, {
      locale: normLocale,
      quotaMinPct: frame.qMin,
    });

    if (isHuaweiHostBrand(hostBrand)) {
      return {
        transport: "wear-engine-p2p",
        surface: "harmony",
        frameBytes: bytes,
        frame,
        guard,
        title: t(normLocale, "app.name"),
      };
    }

    const fallbackNotification = buildAndroidMessagingNotification({
      ask: frame.ask ?? null,
      vendor: hostBrand || "default",
      locale: normLocale,
      quotaMinPct: frame.qMin,
    });
    return {
      transport: "tier1-messaging-fallback",
      surface: "wear-notify",
      frameBytes: bytes,
      frame,
      guard,
      fallbackNotification,
    };
  }

  function decideOnWatch(action, actorId = "harmony-watch") {
    if (!lastFrame?.ask) {
      return { ok: false, status: 404, code: "ASK_NOT_FOUND", error: "No pending ask" };
    }
    const surface = isHuaweiHostBrand(hostBrand) ? "harmony" : "wear-notify";
    const check = guardWristDecision({
      ask: lastFrame.ask,
      action,
      surface,
      locale: normLocale,
    });
    if (!check.ok) return check;
    return {
      ok: true,
      askId: lastFrame.ask.id,
      fenceToken: lastFrame.ask.ft,
      action,
      surface,
      actorId,
    };
  }

  return Object.freeze({
    isHuaweiHost: () => isHuaweiHostBrand(hostBrand),
    routeCompactFrame,
    decideOnWatch,
  });
}
