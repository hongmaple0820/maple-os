export interface HarmonyAsk {
  id: string;
  ft: number;
  nd: string;
  ag: string;
  rk: number;
  sm: string;
}

export interface HarmonyCompactFrame {
  v: number;
  ts: number;
  busy: number;
  qMin: number;
  collab?: boolean;
  ask?: HarmonyAsk;
}

export const MORSE_PATTERNS: Record<string, number[]> = {
  'task-completed': [60],
  'pending-normal-ask': [80, 90, 80, 90, 220],
  'high-risk-or-low-quota': [280, 80, 280, 80, 280],
  'paper-plane-collab': [45, 70, 45],
};

export function decodeHarmonyFrame(raw: string): HarmonyCompactFrame {
  if (new TextEncoder().encode(raw).length > 512) {
    throw new Error('Wear Engine frame exceeded 512B budget');
  }
  return JSON.parse(raw) as HarmonyCompactFrame;
}

export function buildHarmonyDecision(ask: HarmonyAsk, action: 'allow-once' | 'deny'): string {
  if (action !== 'deny' && ask.rk >= 2) {
    throw new Error('403 HIGH_RISK_CIRCUIT_BREAKER: rk>=2 approve locked on Huawei Watch');
  }
  return JSON.stringify({
    type: 'wear-decide',
    channel: 'wearable',
    askId: ask.id,
    fenceToken: ask.ft,
    action,
  });
}
