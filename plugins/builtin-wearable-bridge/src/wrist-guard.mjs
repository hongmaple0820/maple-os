/**
 * @fileoverview Wrist high-risk circuit breaker (`rk >= 2` physically hides approve actions).
 */

import { RISK_LEVEL_RANK } from "@magpie-deck/contracts";
import { t } from "@magpie-deck/i18n";
import { selectHapticPattern } from "./haptics.mjs";

function resolveRiskRank(ask) {
  if (!ask) return 0;
  if (typeof ask.rk === "number" && Number.isInteger(ask.rk)) return ask.rk;
  return RISK_LEVEL_RANK[ask.riskLevel] ?? 1;
}

/**
 * Compute wrist UI capabilities for a given ask or compact ask frame.
 * @param {object | null | undefined} ask
 * @param {{ locale?: string, quotaMinPct?: number | null }} [opts]
 */
export function evaluateWristActions(ask, { locale = "en", quotaMinPct = null } = {}) {
  const rk = resolveRiskRank(ask);
  const circuitBroken = Boolean(ask) && rk >= 2;
  const haptic = selectHapticPattern({
    eventType: ask ? (circuitBroken ? "high-risk" : "ask") : "task-done",
    riskLevel: rk,
    quotaMinPct,
  });

  if (!ask) {
    return {
      rk: 0,
      circuitBroken: false,
      canApproveOnWrist: false,
      visibleActions: [],
      warningText: null,
      haptic,
    };
  }

  return {
    rk,
    circuitBroken,
    canApproveOnWrist: !circuitBroken,
    visibleActions: circuitBroken ? ["deny", "open-on-phone"] : ["allow-once", "deny", "reply"],
    warningText: circuitBroken ? t(locale, "approvals.highRiskBlocked") : null,
    haptic,
  };
}

/**
 * Enforce wrist decision circuit breaker before forwarding to ApprovalGate.
 * @param {{ ask: object | null | undefined, action: string, surface?: string, locale?: string }} input
 */
export function guardWristDecision({ ask, action, surface = "wear-notify", locale = "en" }) {
  const rk = resolveRiskRank(ask);
  if (rk >= 2 && action !== "deny") {
    return {
      ok: false,
      status: 403,
      code: "WEARABLE_HIGH_RISK_BLOCKED",
      error: t(locale, "approvals.highRiskBlocked"),
      rk,
      surface,
    };
  }
  return { ok: true, status: 200, rk, surface };
}
