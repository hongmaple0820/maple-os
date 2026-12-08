/**
 * @fileoverview Deterministic multi-source quota reset consensus calculator (offline-first).
 */

export function computeResetConsensus(observations = []) {
  const byProvider = new Map();
  for (const obs of observations) {
    if (!obs || typeof obs.provider !== "string" || typeof obs.resetAtMs !== "number") continue;
    const key = obs.provider.trim().toLowerCase();
    if (!byProvider.has(key)) byProvider.set(key, []);
    byProvider.get(key).push(obs);
  }

  const out = [];
  for (const [provider, items] of byProvider) {
    const sorted = items.slice().sort((a, b) => a.resetAtMs - b.resetAtMs);
    const mid = Math.floor(sorted.length / 2);
    const medianMs = sorted.length % 2 === 1
      ? sorted[mid].resetAtMs
      : Math.round((sorted[mid - 1].resetAtMs + sorted[mid].resetAtMs) / 2);
    const maxSpreadMs = sorted.length > 1
      ? sorted[sorted.length - 1].resetAtMs - sorted[0].resetAtMs
      : 0;
    const directCount = sorted.filter((i) => i.sourceKind === "local-direct").length;

    out.push({
      provider,
      consensusResetAtIso: new Date(medianMs).toISOString(),
      consensusResetAtMs: medianMs,
      sampleCount: sorted.length,
      directSourceCount: directCount,
      spreadMs: maxSpreadMs,
      confidence: maxSpreadMs <= 60_000 && sorted.length >= 2 ? "high" : sorted.length >= 1 ? "medium" : "low",
    });
  }
  return out;
}
