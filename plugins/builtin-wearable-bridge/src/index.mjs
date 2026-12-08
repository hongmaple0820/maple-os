/**
 * @fileoverview Entrypoint & service builder for `@magpie-deck/plugin-wearable-bridge`.
 */

import { RISK_LEVEL_RANK } from "@magpie-deck/contracts";
import { definePlugin } from "@magpie-deck/plugin-sdk";
import { HAPTIC_WAVEFORMS, selectHapticPattern } from "./haptics.mjs";
import { decodeWearableFrame, encodeWearableFrame } from "./compact-codec.mjs";
import { evaluateWristActions, guardWristDecision } from "./wrist-guard.mjs";
import {
  REMOTE_INPUT_KEY,
  VENDOR_SUMMARY_LIMITS,
  buildAndroidMessagingNotification,
  handleAvrcpMediaCommand,
  resolveVendorSummaryLimit,
} from "./tier1-notify.mjs";

export {
  HAPTIC_WAVEFORMS,
  REMOTE_INPUT_KEY,
  VENDOR_SUMMARY_LIMITS,
  buildAndroidMessagingNotification,
  decodeWearableFrame,
  encodeWearableFrame,
  evaluateWristActions,
  guardWristDecision,
  handleAvrcpMediaCommand,
  resolveVendorSummaryLimit,
  selectHapticPattern,
};

export const MANIFEST = Object.freeze({
  id: "@builtin/wearable-bridge",
  name: Object.freeze({
    en: "Magpie Wearable Bridge",
    zh: "鹊枢穿戴端桥接",
  }),
  version: "0.1.0",
  main: "./src/index.mjs",
  tier: "builtin-worker",
  activationEvents: Object.freeze(["onMobilePaired"]),
  permissions: Object.freeze(["sessions:read", "approvals:read", "approvals:decide"]),
  allowedHosts: Object.freeze([]),
});

/**
 * Create daemon-coupled wearable bridge service (builds <512B frames and enforces rk>=2 breaker).
 * @param {{
 *   truthEngine: import("@magpie-deck/core").TruthEngine,
 *   approvalGate: import("@magpie-deck/core").ApprovalGate,
 *   collectQuotas?: () => Promise<Array<object>> | Array<object>,
 *   locale?: string,
 * }} deps
 */
export function createWearableBridgeService({
  truthEngine,
  approvalGate,
  collectQuotas = () => [],
  locale: defaultLocale = "en",
}) {
  async function getCompactSnapshot({ vendor = "default", locale = defaultLocale, blindAvrcpEnabled = false } = {}) {
    const sessions = truthEngine.listSessions();
    const busy = sessions.filter((s) => s.phase === "running" || s.phase === "waiting").length;
    const quotas = await collectQuotas();
    const pcts = quotas
      .map((q) => (typeof q.remainingPct === "number" ? q.remainingPct : null))
      .filter((v) => v !== null && Number.isFinite(v));
    const qMin = pcts.length > 0 ? Math.min(...pcts) : null;

    const pending = approvalGate.listAsks({ status: "pending" });
    pending.sort((a, b) => {
      const rankDiff = (RISK_LEVEL_RANK[b.riskLevel] ?? 1) - (RISK_LEVEL_RANK[a.riskLevel] ?? 1);
      if (rankDiff !== 0) return rankDiff;
      return (b.fenceToken ?? 0) - (a.fenceToken ?? 0);
    });
    const topAsk = pending[0] ?? null;
    const parentSession = topAsk ? sessions.find((s) => s.id === topAsk.sessionId) : null;
    const enrichedAsk = topAsk
      ? {
          ...topAsk,
          client: parentSession?.client ?? topAsk.toolName,
          hostLabel: parentSession?.hostLabel ?? topAsk.environmentId,
        }
      : null;

    const encoded = encodeWearableFrame({
      busy,
      qMin,
      locale,
      ask: enrichedAsk,
    });
    const guard = evaluateWristActions(enrichedAsk, { locale, quotaMinPct: qMin });
    const notification = buildAndroidMessagingNotification({
      ask: enrichedAsk,
      vendor,
      locale,
      quotaMinPct: qMin,
      blindAvrcpEnabled,
    });

    return {
      ...encoded,
      guard,
      notification,
    };
  }

  function decideFromWrist({ askId, fenceToken, action, surface = "wear-notify", actorId = "wrist", locale = defaultLocale } = {}) {
    const ask = approvalGate.getAsk(askId);
    if (!ask) {
      return { ok: false, status: 404, code: "ASK_NOT_FOUND", error: `Approval ask "${askId}" not found` };
    }
    const guard = guardWristDecision({ ask, action, surface, locale });
    if (!guard.ok) {
      return guard;
    }
    return approvalGate.decideAsk({
      askId,
      fenceToken,
      action,
      bySurface: surface,
      actorId,
    });
  }

  return Object.freeze({
    getCompactSnapshot,
    decideFromWrist,
  });
}

export default definePlugin(MANIFEST, {
  activate(ctx) {
    ctx.log.info("wearable-bridge plugin active");
    return {
      commands: {
        encodeFrame: (args) => encodeWearableFrame(args),
        evaluateGuard: (args) => evaluateWristActions(args?.ask, args),
        buildNotification: (args) => buildAndroidMessagingNotification(args),
        handleAvrcp: (args) => handleAvrcpMediaCommand(args),
      },
    };
  },
});
