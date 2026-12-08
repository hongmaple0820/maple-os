/**
 * @fileoverview watchOS companion protocol (wrist voice-to-PC-task dispatch,
 * WidgetKit quota gauge state, <512B frame decode, and rk>=2 circuit breaker).
 */

import { normalizeLocale, t } from "@magpie-deck/i18n";
import {
  decodeWearableFrame,
  evaluateWristActions,
  guardWristDecision,
} from "@magpie-deck/plugin-wearable-bridge";

export function createWatchOsSession({ locale = "en" } = {}) {
  let normLocale = normalizeLocale(locale);
  let lastFrame = null;

  function ingestCompactFrame(payload) {
    const { frame, bytes } = decodeWearableFrame(payload);
    lastFrame = frame;
    const guard = evaluateWristActions(frame.ask, {
      locale: normLocale,
      quotaMinPct: frame.qMin,
    });
    const qPct = frame.qMin === null ? null : Math.round(frame.qMin);

    return {
      frameBytes: bytes,
      title: t(normLocale, "app.name"),
      complication: {
        busyCount: frame.busy,
        quotaMinPct: qPct,
        gaugeNormalized: qPct === null ? 0 : qPct / 100,
      },
      ask: frame.ask ?? null,
      guard,
    };
  }

  function createVoiceTaskCommand({ transcript, targetEnvironmentId, targetSessionId = null } = {}) {
    const cleaned = String(transcript ?? "").trim();
    if (!cleaned) {
      return { ok: false, status: 400, code: "EMPTY_VOICE_TRANSCRIPT", error: "Voice transcript cannot be empty" };
    }
    if (!targetEnvironmentId) {
      return { ok: false, status: 400, code: "MISSING_TARGET_NODE", error: "targetEnvironmentId is required" };
    }
    return {
      ok: true,
      surface: "watchos",
      targetEnvironmentId,
      targetSessionId,
      message: cleaned,
      ts: Date.now(),
    };
  }

  function decidePendingAsk(action, actorId = "apple-watch") {
    if (!lastFrame?.ask) {
      return { ok: false, status: 404, code: "ASK_NOT_FOUND", error: "No pending ask on watch" };
    }
    const check = guardWristDecision({
      ask: lastFrame.ask,
      action,
      surface: "watchos",
      locale: normLocale,
    });
    if (!check.ok) return check;
    return {
      ok: true,
      askId: lastFrame.ask.id,
      fenceToken: lastFrame.ask.ft,
      action,
      surface: "watchos",
      actorId,
    };
  }

  return Object.freeze({
    ingestCompactFrame,
    createVoiceTaskCommand,
    decidePendingAsk,
  });
}
