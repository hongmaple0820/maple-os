/**
 * @fileoverview Strict <512 UTF-8 byte compact frame encoder/decoder (Blueprint §4.4).
 * Reuses canonical `encodeWearableCompactFrame` & `validateWearableCompactFrame` from `@magpie-deck/contracts`.
 */

import {
  RISK_LEVEL_RANK,
  encodeWearableCompactFrame,
  validateWearableCompactFrame,
} from "@magpie-deck/contracts";
import { formatWearableAskSummary } from "@magpie-deck/i18n";

/**
 * Encode daemon status & top ask into a <512B wearable compact frame.
 * @param {{
 *   ts?: number,
 *   busy?: number,
 *   qMin?: number | null,
 *   locale?: string,
 *   ask?: {
 *     askId?: string,
 *     id?: string,
 *     fenceToken?: number,
 *     ft?: number,
 *     environmentId?: string,
 *     hostLabel?: string,
 *     nd?: string,
 *     client?: string,
 *     ag?: string,
 *     toolName?: string,
 *     riskLevel?: string,
 *     rk?: number,
 *     summary?: string,
 *     sm?: string,
 *   } | null,
 * }} [input]
 */
export function encodeWearableFrame({
  ts = Math.floor(Date.now() / 1000),
  busy = 0,
  qMin = null,
  locale = "en",
  ask = null,
} = {}) {
  const frameInput = {
    v: 1,
    ts: Math.max(0, Math.trunc(ts)),
    busy: Math.max(0, Math.trunc(busy)),
    qMin: typeof qMin === "number" && Number.isFinite(qMin) ? Math.min(100, Math.max(0, qMin)) : null,
  };

  if (ask) {
    const riskRank =
      typeof ask.rk === "number" && Number.isInteger(ask.rk)
        ? Math.min(3, Math.max(0, ask.rk))
        : (RISK_LEVEL_RANK[ask.riskLevel] ?? 1);
    const rawSummary =
      typeof ask.sm === "string"
        ? ask.sm
        : formatWearableAskSummary(locale, {
            riskLevel: ask.riskLevel ?? "medium",
            client: ask.client ?? ask.ag ?? ask.toolName ?? "agent",
            hostLabel: ask.hostLabel ?? ask.nd ?? "pc",
            summary: ask.summary ?? ask.toolName ?? "",
          }, 360);

    frameInput.ask = {
      id: String(ask.id ?? ask.askId ?? "ask_0").slice(0, 48),
      ft: Math.max(0, Math.trunc(ask.ft ?? ask.fenceToken ?? 0)),
      nd: String(ask.nd ?? ask.hostLabel ?? ask.environmentId ?? "pc").slice(0, 32),
      ag: String(ask.ag ?? ask.client ?? ask.toolName ?? "agent").slice(0, 24),
      rk: riskRank,
      sm: rawSummary,
    };
  }

  const encoded = encodeWearableCompactFrame(frameInput);
  if (!encoded.ok) {
    const err = new Error(`Failed to encode wearable frame: ${encoded.errors.join("; ")}`);
    err.code = "WEARABLE_FRAME_TOO_LARGE";
    throw err;
  }

  return {
    frame: encoded.value,
    json: encoded.json,
    bytes: encoded.byteLength,
  };
}

/**
 * Decode and validate a wearable compact frame JSON payload or object (<512 UTF-8 bytes).
 * @param {string | object} payload
 */
export function decodeWearableFrame(payload) {
  const check = validateWearableCompactFrame(payload);
  if (!check.ok) {
    const err = new Error(`Invalid wearable frame: ${check.errors.join("; ")}`);
    err.code = "INVALID_WEARABLE_FRAME";
    throw err;
  }
  return {
    frame: check.value,
    bytes: check.byteLength,
  };
}
