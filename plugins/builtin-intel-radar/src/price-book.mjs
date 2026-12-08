/**
 * @fileoverview Immutable point-in-time model pricing snapshot registry.
 */

export function createPriceBook(initialSnapshots = []) {
  const snapshots = Object.freeze(
    initialSnapshots.map((s) =>
      Object.freeze({
        provider: String(s.provider || "").trim().toLowerCase(),
        model: String(s.model || "").trim().toLowerCase(),
        effectiveFromIso: String(s.effectiveFromIso || "1970-01-01T00:00:00.000Z"),
        effectiveFromMs: Date.parse(s.effectiveFromIso || "1970-01-01T00:00:00.000Z") || 0,
        inputPer1MUsd: Number(s.inputPer1MUsd ?? 0),
        outputPer1MUsd: Number(s.outputPer1MUsd ?? 0),
        cacheReadPer1MUsd: Number(s.cacheReadPer1MUsd ?? 0),
      }),
    ),
  );

  function resolvePriceSnapshot(provider, model, atIso = new Date().toISOString()) {
    const p = String(provider || "").trim().toLowerCase();
    const m = String(model || "").trim().toLowerCase();
    const targetMs = Date.parse(atIso);
    if (!Number.isFinite(targetMs)) return null;

    const candidates = snapshots
      .filter((s) => s.provider === p && s.model === m && s.effectiveFromMs <= targetMs)
      .sort((a, b) => b.effectiveFromMs - a.effectiveFromMs);

    return candidates[0] ? { ...candidates[0] } : null;
  }

  return Object.freeze({
    listSnapshots: () => snapshots,
    resolvePriceSnapshot,
  });
}
