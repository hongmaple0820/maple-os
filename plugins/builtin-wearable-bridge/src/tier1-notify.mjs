/**
 * @fileoverview Tier 1 Universal Android NotificationCompat.MessagingStyle + RemoteInput + AVRCP adapter.
 */

import { RISK_LEVEL_RANK } from "@magpie-deck/contracts";
import { formatWearableAskSummary, t } from "@magpie-deck/i18n";
import { evaluateWristActions } from "./wrist-guard.mjs";

export const VENDOR_SUMMARY_LIMITS = Object.freeze({
  xiaomi: 72,
  huawei: 84,
  oppo: 72,
  vivo: 72,
  samsung: 120,
  default: 64,
});

export const REMOTE_INPUT_KEY = "magpie_reply";

/**
 * Resolve vendor summary UTF-8 byte cap.
 * @param {string} [vendor="default"]
 * @returns {number}
 */
export function resolveVendorSummaryLimit(vendor = "default") {
  const key = String(vendor ?? "default").trim().toLowerCase();
  return VENDOR_SUMMARY_LIMITS[key] ?? VENDOR_SUMMARY_LIMITS.default;
}

/**
 * Build an Android MessagingStyle + RemoteInput notification payload ready for wearable mirroring.
 * @param {{
 *   ask: object | null,
 *   vendor?: string,
 *   locale?: string,
 *   quotaMinPct?: number | null,
 *   blindAvrcpEnabled?: boolean,
 * }} input
 */
export function buildAndroidMessagingNotification({
  ask,
  vendor = "default",
  locale = "en",
  quotaMinPct = null,
  blindAvrcpEnabled = false,
} = {}) {
  const maxBytes = resolveVendorSummaryLimit(vendor);
  const guard = evaluateWristActions(ask, { locale, quotaMinPct });
  const channelId = guard.circuitBroken ? "magpie_ask_critical" : "magpie_ask_standard";

  if (!ask) {
    return {
      style: "MessagingStyle",
      channelId,
      vendor: String(vendor || "default").toLowerCase(),
      maxSummaryBytes: maxBytes,
      title: t(locale, "app.name"),
      text: t(locale, "hud.waiting"),
      actions: [],
      remoteInputKey: null,
      hapticWaveform: [...guard.haptic.pattern],
      circuitBroken: false,
      blindAvrcpReady: false,
    };
  }

  const text = formatWearableAskSummary(locale, ask, maxBytes);
  const actions = [];
  if (!guard.circuitBroken) {
    actions.push({ id: "allow-once", label: t(locale, "approvals.allowOnce"), destructive: false });
  }
  actions.push({ id: "deny", label: t(locale, "approvals.deny"), destructive: true });
  actions.push({
    id: "reply",
    label: t(locale, "sessions.replyPlaceholder"),
    remoteInputKey: REMOTE_INPUT_KEY,
  });

  return {
    style: "MessagingStyle",
    channelId,
    vendor: String(vendor || "default").toLowerCase(),
    maxSummaryBytes: maxBytes,
    askId: ask.askId ?? ask.id,
    fenceToken: ask.fenceToken ?? ask.ft ?? 0,
    title: `${ask.hostLabel || ask.nd || "PC"} · ${ask.client || ask.ag || "agent"}`,
    text,
    textBytes: Buffer.byteLength(text, "utf8"),
    actions: actions.slice(0, 3),
    remoteInputKey: REMOTE_INPUT_KEY,
    hapticWaveform: [...guard.haptic.pattern],
    circuitBroken: guard.circuitBroken,
    blindAvrcpReady: Boolean(blindAvrcpEnabled) && guard.rk === 0,
  };
}

/**
 * Handle optional AVRCP headphone/watch media-button triple-tap blind confirmation.
 * Strictly permitted ONLY for low-risk (`rk === 0`) asks.
 * @param {{ taps: number, ask: object | null | undefined }} input
 */
export function handleAvrcpMediaCommand({ taps, ask }) {
  if (!ask) {
    return { ok: false, status: 404, code: "ASK_NOT_FOUND", error: "No pending ask for AVRCP" };
  }
  const rk = typeof ask.rk === "number" ? ask.rk : (RISK_LEVEL_RANK[ask.riskLevel] ?? 1);
  if (rk !== 0) {
    return {
      ok: false,
      status: 403,
      code: "AVRCP_LOW_RISK_ONLY",
      error: "AVRCP blind confirmation is strictly restricted to low-risk asks",
      rk,
    };
  }
  if (taps === 3) {
    return { ok: true, status: 200, action: "allow-once", surface: "wear-notify" };
  }
  if (taps === 2) {
    return { ok: true, status: 200, action: "deny", surface: "wear-notify" };
  }
  return { ok: false, status: 400, code: "UNRECOGNIZED_AVRCP_TAPS", error: "Unsupported tap count" };
}
