export const MAX_FRAME_BYTES = 512;

export const HAPTIC_PATTERNS = Object.freeze({
  "task-completed": { mode: "short", patternMs: [60] },
  "pending-normal-ask": { mode: "long", patternMs: [80, 90, 80, 90, 220] },
  "high-risk-or-low-quota": { mode: "long", patternMs: [280, 80, 280, 80, 280] },
  "paper-plane-collab": { mode: "short", patternMs: [45, 70, 45] },
});

export function parseVelaCompactFrame(rawJson) {
  if (typeof rawJson !== "string") {
    throw new Error("Vela frame must be string");
  }
  const byteLen = new TextEncoder().encode(rawJson).length;
  if (byteLen > MAX_FRAME_BYTES) {
    throw new Error(`Vela frame exceeded ${MAX_FRAME_BYTES}B (${byteLen}B)`);
  }
  const obj = JSON.parse(rawJson);
  const qMin = typeof obj.qMin === "number" ? obj.qMin : 255;
  return {
    v: Number(obj.v || 1),
    ts: Number(obj.ts || 0),
    busy: Number(obj.busy || 0),
    qMinRaw: qMin,
    qMinDisplay: qMin === 255 ? "—" : `${Math.max(0, Math.min(100, qMin))}%`,
    collab: Boolean(obj.collab),
    ask: obj.ask
      ? {
          id: String(obj.ask.id || ""),
          ft: Number(obj.ask.ft || 0),
          nd: String(obj.ask.nd || ""),
          ag: String(obj.ask.ag || ""),
          rk: Number(obj.ask.rk ?? 3),
          sm: String(obj.ask.sm || ""),
          highRiskLocked: Number(obj.ask.rk ?? 3) >= 2,
        }
      : null,
  };
}

export function buildVelaDecisionPayload(ask, action) {
  if (!ask || !ask.id) {
    throw new Error("Missing ask context");
  }
  if (action !== "deny" && ask.rk >= 2) {
    throw new Error("403 HIGH_RISK_CIRCUIT_BREAKER: Approve forbidden on wrist when rk >= 2");
  }
  return JSON.stringify({
    type: "wear-decide",
    channel: "wearable",
    askId: ask.id,
    fenceToken: ask.ft,
    action: action === "deny" ? "deny" : "allow-once",
  });
}

export function playMorseWaveform(vibratorModule, waveformName, scheduleFn = setTimeout) {
  const spec = HAPTIC_PATTERNS[waveformName] || HAPTIC_PATTERNS["task-completed"];
  const pulses = [];
  let offsetMs = 0;
  for (let i = 0; i < spec.patternMs.length; i += 1) {
    const durationMs = spec.patternMs[i];
    if (i % 2 === 0) {
      const mode = durationMs >= 150 ? "long" : "short";
      const fire = () => {
        if (vibratorModule && typeof vibratorModule.vibrate === "function") {
          vibratorModule.vibrate({ mode, durationMs });
        }
      };
      if (offsetMs === 0) {
        fire();
      } else {
        scheduleFn(fire, offsetMs);
      }
      pulses.push({ delayMs: offsetMs, durationMs, mode });
    }
    offsetMs += durationMs;
  }
  return pulses;
}
