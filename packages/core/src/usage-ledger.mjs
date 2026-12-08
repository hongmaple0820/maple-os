/**
 * @fileoverview Immutable Usage & Price-Snapshot Ledger plus multi-source Quota Arbiter.
 */

import { randomUUID } from "node:crypto";
import { COST_QUALITIES, QUOTA_SOURCE_KINDS, USAGE_PERIODS } from "@magpie-deck/contracts";

const PERIOD_MS = Object.freeze({
  "24h": 24 * 60 * 60 * 1000,
  "7d": 7 * 24 * 60 * 60 * 1000,
  "30d": 30 * 24 * 60 * 60 * 1000,
  "90d": 90 * 24 * 60 * 60 * 1000,
});

function lookupPrice(priceBook, provider, model) {
  if (!priceBook || typeof priceBook !== "object") return null;
  const fullKey = `${provider}/${model}`;
  if (priceBook[fullKey] && typeof priceBook[fullKey] === "object") {
    return priceBook[fullKey];
  }
  if (
    priceBook[provider] &&
    typeof priceBook[provider] === "object" &&
    priceBook[provider][model] &&
    typeof priceBook[provider][model] === "object"
  ) {
    return priceBook[provider][model];
  }
  if (priceBook[model] && typeof priceBook[model] === "object") {
    return priceBook[model];
  }
  return null;
}

function computeCostUsd(tokens, priceEntry) {
  const inRate = priceEntry.inputPer1M ?? priceEntry.inPer1M ?? priceEntry.input ?? null;
  const outRate = priceEntry.outputPer1M ?? priceEntry.outPer1M ?? priceEntry.output ?? null;
  if (typeof inRate !== "number" || !Number.isFinite(inRate) || typeof outRate !== "number" || !Number.isFinite(outRate)) {
    return null;
  }
  const cacheReadRate =
    priceEntry.cacheReadPer1M ?? priceEntry.cacheRead ?? 0;
  const cacheWriteRate =
    priceEntry.cacheWritePer1M ?? priceEntry.cacheWrite ?? 0;

  const usd =
    (tokens.tokensIn * inRate +
      tokens.tokensOut * outRate +
      tokens.cacheRead * cacheReadRate +
      tokens.cacheWrite * cacheWriteRate) /
    1_000_000;

  return Math.round(usd * 1_000_000_000) / 1_000_000_000;
}

function getSourcePriority(source) {
  if (typeof source.sourcePriority === "number" && Number.isFinite(source.sourcePriority)) {
    return source.sourcePriority;
  }
  switch (source.sourceKind) {
    case "local-direct":
      return 2;
    case "aggregated-ledger":
      return 1;
    default:
      return 0;
  }
}

function deriveQuotaStatus(remainingPct) {
  if (remainingPct === null || remainingPct === undefined) return "unknown";
  if (remainingPct <= 0) return "exhausted";
  if (remainingPct <= 10) return "critical";
  if (remainingPct <= 25) return "low";
  return "ok";
}

/**
 * Multi-source quota arbiter grouped by `(provider, accountId)`.
 * Rules:
 * 1) Newest `observedAt` wins.
 * 2) Equal `observedAt` tie-breaker: `local-direct` (`sourcePriority >= 2`) beats `aggregated-ledger`.
 * 3) Missing percentages (`remainingPct == null && usedPct == null`) yield `status: "unknown"`,
 *    `remainingPct: null`, NEVER `0`.
 *
 * @param {Array<{
 *   provider: string,
 *   accountId?: string,
 *   sourceKind?: "local-direct" | "aggregated-ledger" | "unknown",
 *   sourcePriority?: number,
 *   observedAt: number,
 *   remainingPct?: number | null,
 *   usedPct?: number | null,
 *   resetAt?: number | null,
 *   label?: string,
 * }>} sources
 * @returns {Array<object>}
 */
export function arbitrateQuotas(sources = []) {
  if (!Array.isArray(sources)) {
    throw new TypeError("arbitrateQuotas(sources) requires an array");
  }

  const groups = new Map();
  for (const src of sources) {
    if (!src || typeof src !== "object" || !src.provider) continue;
    const accountId = src.accountId ?? "default";
    const key = `${src.provider}::${accountId}`;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(src);
  }

  const results = [];
  for (const [, candidates] of groups) {
    const sorted = [...candidates].sort((a, b) => {
      const obsA = Number(a.observedAt ?? 0);
      const obsB = Number(b.observedAt ?? 0);
      if (obsB !== obsA) return obsB - obsA;
      return getSourcePriority(b) - getSourcePriority(a);
    });

    const winner = sorted[0];
    const hasRemaining = typeof winner.remainingPct === "number" && Number.isFinite(winner.remainingPct);
    const hasUsed = typeof winner.usedPct === "number" && Number.isFinite(winner.usedPct);

    let remainingPct = null;
    let usedPct = null;
    if (hasRemaining && hasUsed) {
      remainingPct = Math.max(0, Math.min(100, winner.remainingPct));
      usedPct = Math.max(0, Math.min(100, winner.usedPct));
    } else if (hasRemaining) {
      remainingPct = Math.max(0, Math.min(100, winner.remainingPct));
      usedPct = Math.round((100 - remainingPct) * 100) / 100;
    } else if (hasUsed) {
      usedPct = Math.max(0, Math.min(100, winner.usedPct));
      remainingPct = Math.round((100 - usedPct) * 100) / 100;
    }

    const sourceKind = QUOTA_SOURCE_KINDS.includes(winner.sourceKind)
      ? winner.sourceKind
      : "unknown";
    const status = remainingPct === null ? "unknown" : deriveQuotaStatus(remainingPct);

    results.push({
      provider: winner.provider,
      accountId: winner.accountId ?? "default",
      sourceKind,
      observedAt: Number(winner.observedAt ?? 0),
      remainingPct,
      usedPct,
      status,
      resetAt: winner.resetAt ?? null,
      label: winner.label ?? winner.provider,
      sourceCount: candidates.length,
    });
  }

  return results;
}

/**
 * UsageLedger persisting immutable event-time cost snapshots in SQLite `usage_ledger`.
 */
export class UsageLedger {
  #storage;
  #priceBook;

  /**
   * @param {{ storage: ReturnType<import("./storage.mjs").createStorage>, priceBook?: object }} options
   */
  constructor({ storage, priceBook = {} }) {
    if (!storage || !storage.db || typeof storage.transaction !== "function") {
      throw new TypeError("UsageLedger requires a valid storage instance");
    }
    this.#storage = storage;
    this.#priceBook = priceBook;
  }

  /**
   * Record an immutable usage event with event-time price snapshot.
   * Unpriced models NEVER fabricate `$0.00`: they store `costUsd: null, costQuality: "unknown"`.
   *
   * @param {{
   *   entryId?: string,
   *   sessionId: string,
   *   provider: string,
   *   model: string,
   *   tokensIn?: number,
   *   tokensOut?: number,
   *   cacheRead?: number,
   *   cacheWrite?: number,
   *   costUsd?: number | null,
   *   costQuality?: "exact" | "backfilled" | "approximate" | "unknown",
   *   priceSnapAt?: string | null,
   *   observedAt?: number,
   * }} entry
   * @param {object} [priceBookOverride]
   */
  recordUsage(entry, priceBookOverride) {
    if (!entry || !entry.sessionId || !entry.provider || !entry.model) {
      throw new TypeError("recordUsage requires sessionId, provider, and model");
    }

    const entryId = entry.entryId ?? `usg_${randomUUID()}`;
    const observedAt = typeof entry.observedAt === "number" && Number.isFinite(entry.observedAt)
      ? entry.observedAt
      : Date.now();
    const tokensIn = Math.max(0, Math.trunc(entry.tokensIn ?? 0));
    const tokensOut = Math.max(0, Math.trunc(entry.tokensOut ?? 0));
    const cacheRead = Math.max(0, Math.trunc(entry.cacheRead ?? 0));
    const cacheWrite = Math.max(0, Math.trunc(entry.cacheWrite ?? 0));

    const activeBook = priceBookOverride ?? this.#priceBook;
    const priceEntry = lookupPrice(activeBook, entry.provider, entry.model);

    let costUsd = null;
    let costQuality = "unknown";
    let priceSnapAt = null;

    if (priceEntry) {
      const computed = computeCostUsd(
        { tokensIn, tokensOut, cacheRead, cacheWrite },
        priceEntry,
      );
      if (computed !== null) {
        costUsd = computed;
        const requestedQuality = entry.costQuality ?? priceEntry.quality ?? "exact";
        costQuality = COST_QUALITIES.includes(requestedQuality) && requestedQuality !== "unknown"
          ? requestedQuality
          : "exact";
        priceSnapAt = entry.priceSnapAt ?? priceEntry.updatedAt ?? new Date(observedAt).toISOString();
      }
    } else if (
      typeof entry.costUsd === "number" &&
      Number.isFinite(entry.costUsd) &&
      entry.costUsd >= 0 &&
      entry.costQuality &&
      entry.costQuality !== "unknown" &&
      COST_QUALITIES.includes(entry.costQuality)
    ) {
      costUsd = entry.costUsd;
      costQuality = entry.costQuality;
      priceSnapAt = entry.priceSnapAt ?? new Date(observedAt).toISOString();
    }

    this.#storage.transaction((db) => {
      db.prepare(
        `INSERT INTO usage_ledger (
          entry_id, session_id, provider, model, tokens_in, tokens_out,
          cache_read, cache_write, cost_usd, cost_quality, price_snap_at, observed_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      ).run(
        entryId,
        entry.sessionId,
        entry.provider,
        entry.model,
        tokensIn,
        tokensOut,
        cacheRead,
        cacheWrite,
        costUsd,
        costQuality,
        priceSnapAt,
        observedAt,
      );
    });

    return {
      entryId,
      sessionId: entry.sessionId,
      provider: entry.provider,
      model: entry.model,
      tokensIn,
      tokensOut,
      cacheRead,
      cacheWrite,
      costUsd,
      costQuality,
      priceSnapAt,
      observedAt,
    };
  }

  /**
   * Summarize usage across `24h`, `7d`, `30d`, or `90d`.
   * @param {{ period?: "24h" | "7d" | "30d" | "90d", now?: number }} [options]
   */
  summarizeUsage({ period = "24h", now = Date.now() } = {}) {
    if (!USAGE_PERIODS.includes(period)) {
      throw new RangeError(`period must be one of [${USAGE_PERIODS.join(", ")}]`);
    }
    const since = now - PERIOD_MS[period];
    const rows = this.#storage.db
      .prepare("SELECT * FROM usage_ledger WHERE observed_at >= ? ORDER BY observed_at DESC")
      .all(since);

    let tokensIn = 0;
    let tokensOut = 0;
    let cacheRead = 0;
    let cacheWrite = 0;
    let knownCostUsd = 0;
    let pricedCount = 0;
    let unpricedCount = 0;
    const byProvider = {};
    const byModel = {};

    for (const row of rows) {
      const tIn = Number(row.tokens_in ?? 0);
      const tOut = Number(row.tokens_out ?? 0);
      const cRead = Number(row.cache_read ?? 0);
      const cWrite = Number(row.cache_write ?? 0);
      const hasKnownCost =
        row.cost_usd !== null &&
        row.cost_usd !== undefined &&
        row.cost_quality !== "unknown";
      const rowCost = hasKnownCost ? Number(row.cost_usd) : 0;

      tokensIn += tIn;
      tokensOut += tOut;
      cacheRead += cRead;
      cacheWrite += cWrite;
      if (hasKnownCost) {
        knownCostUsd += rowCost;
        pricedCount += 1;
      } else {
        unpricedCount += 1;
      }

      if (!byProvider[row.provider]) {
        byProvider[row.provider] = {
          provider: row.provider,
          tokensIn: 0,
          tokensOut: 0,
          cacheRead: 0,
          cacheWrite: 0,
          knownCostUsd: 0,
          pricedCount: 0,
          unpricedCount: 0,
        };
      }
      const pBucket = byProvider[row.provider];
      pBucket.tokensIn += tIn;
      pBucket.tokensOut += tOut;
      pBucket.cacheRead += cRead;
      pBucket.cacheWrite += cWrite;
      if (hasKnownCost) {
        pBucket.knownCostUsd += rowCost;
        pBucket.pricedCount += 1;
      } else {
        pBucket.unpricedCount += 1;
      }

      const modelKey = `${row.provider}/${row.model}`;
      if (!byModel[modelKey]) {
        byModel[modelKey] = {
          provider: row.provider,
          model: row.model,
          tokensIn: 0,
          tokensOut: 0,
          cacheRead: 0,
          cacheWrite: 0,
          knownCostUsd: 0,
          pricedCount: 0,
          unpricedCount: 0,
        };
      }
      const mBucket = byModel[modelKey];
      mBucket.tokensIn += tIn;
      mBucket.tokensOut += tOut;
      mBucket.cacheRead += cRead;
      mBucket.cacheWrite += cWrite;
      if (hasKnownCost) {
        mBucket.knownCostUsd += rowCost;
        mBucket.pricedCount += 1;
      } else {
        mBucket.unpricedCount += 1;
      }
    }

    return {
      period,
      since,
      until: now,
      entryCount: rows.length,
      tokensIn,
      tokensOut,
      cacheRead,
      cacheWrite,
      totalTokens: tokensIn + tokensOut + cacheRead + cacheWrite,
      knownCostUsd: Math.round(knownCostUsd * 1_000_000_000) / 1_000_000_000,
      totalCostUsd: pricedCount > 0 ? Math.round(knownCostUsd * 1_000_000_000) / 1_000_000_000 : null,
      pricedCount,
      unpricedCount,
      byProvider,
      byModel,
    };
  }

  /**
   * Delegate multi-source quota arbitration.
   * @param {Array<object>} sources
   */
  arbitrateQuotas(sources) {
    return arbitrateQuotas(sources);
  }
}

/**
 * Factory helper for creating a UsageLedger instance.
 * @param {{ storage: ReturnType<import("./storage.mjs").createStorage>, priceBook?: object }} options
 */
export function createUsageLedger(options) {
  return new UsageLedger(options);
}
