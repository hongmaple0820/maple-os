/**
 * @fileoverview Wrist Haptic Vocabulary (Blueprint §9.4).
 * Zero dependencies; deterministic waveform selection across task completion,
 * low/medium asks, high-risk/low-quota alerts, and PaperPlane collaborations.
 */

import { RISK_LEVEL_RANK } from "@magpie-deck/contracts";

export const HAPTIC_WAVEFORMS = Object.freeze({
  taskDone: Object.freeze([60]),
  askLowMed: Object.freeze([80, 90, 80, 90, 220]),
  highRiskOrLowQuota: Object.freeze([280, 80, 280, 80, 280]),
  paperPlane: Object.freeze([45, 70, 45]),
});

/**
 * Select the canonical haptic waveform for an event.
 * @param {{
 *   eventType?: "task-done" | "ask" | "high-risk" | "low-quota" | "paper-plane",
 *   riskLevel?: "low" | "medium" | "high" | "critical" | number,
 *   quotaMinPct?: number | null,
 * }} [opts]
 * @returns {{ id: string, pattern: readonly number[] }}
 */
export function selectHapticPattern({ eventType = "ask", riskLevel = "low", quotaMinPct = null } = {}) {
  const rk = typeof riskLevel === "number" ? riskLevel : (RISK_LEVEL_RANK[riskLevel] ?? 1);
  if (
    eventType === "high-risk" ||
    eventType === "low-quota" ||
    rk >= 2 ||
    (typeof quotaMinPct === "number" && Number.isFinite(quotaMinPct) && quotaMinPct < 10)
  ) {
    return { id: "highRiskOrLowQuota", pattern: HAPTIC_WAVEFORMS.highRiskOrLowQuota };
  }
  if (eventType === "task-done") {
    return { id: "taskDone", pattern: HAPTIC_WAVEFORMS.taskDone };
  }
  if (eventType === "paper-plane") {
    return { id: "paperPlane", pattern: HAPTIC_WAVEFORMS.paperPlane };
  }
  return { id: "askLowMed", pattern: HAPTIC_WAVEFORMS.askLowMed };
}
