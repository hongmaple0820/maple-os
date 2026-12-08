import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { UsageLedger, arbitrateQuotas, createStorage, createUsageLedger } from "@magpie-deck/core";

describe("UsageLedger & Quota Arbiter", () => {
  it("locks immutable event-time cost snapshots and leaves unpriced models as unknown/null", () => {
    const storage = createStorage(":memory:");
    try {
      const priceBook = {
        "anthropic/claude-sonnet-4": {
          inputPer1M: 3.0,
          outputPer1M: 15.0,
          cacheReadPer1M: 0.3,
          cacheWritePer1M: 3.75,
          quality: "exact",
          updatedAt: "2026-12-01T00:00:00.000Z",
        },
      };
      const ledger = createUsageLedger({ storage, priceBook });
      const now = 1_700_000_000_000;

      const priced = ledger.recordUsage({
        entryId: "e-1",
        sessionId: "s-1",
        provider: "anthropic",
        model: "claude-sonnet-4",
        tokensIn: 1_000_000,
        tokensOut: 100_000,
        cacheRead: 500_000,
        observedAt: now - 3600_000,
      });
      // 3.0 + 1.5 + 0.15 = 4.65
      assert.equal(priced.costUsd, 4.65);
      assert.equal(priced.costQuality, "exact");
      assert.equal(priced.priceSnapAt, "2026-12-01T00:00:00.000Z");

      // Mutate priceBook later -> already-persisted entry remains immutable
      priceBook["anthropic/claude-sonnet-4"].inputPer1M = 999;

      // Unpriced model -> MUST be costUsd: null, costQuality: "unknown" (never 0!)
      const unpriced = ledger.recordUsage({
        entryId: "e-2",
        sessionId: "s-1",
        provider: "custom-local",
        model: "qwen-private-v9",
        tokensIn: 50_000,
        tokensOut: 10_000,
        observedAt: now - 1000,
      });
      assert.equal(unpriced.costUsd, null);
      assert.equal(unpriced.costQuality, "unknown");
      assert.equal(unpriced.priceSnapAt, null);

      const summary24h = ledger.summarizeUsage({ period: "24h", now });
      assert.equal(summary24h.entryCount, 2);
      assert.equal(summary24h.knownCostUsd, 4.65);
      assert.equal(summary24h.pricedCount, 1);
      assert.equal(summary24h.unpricedCount, 1);
      assert.equal(summary24h.tokensIn, 1_050_000);
      assert.equal(summary24h.tokensOut, 110_000);
      assert.equal(summary24h.byProvider.anthropic.knownCostUsd, 4.65);
      assert.equal(summary24h.byProvider["custom-local"].unpricedCount, 1);

      // Verify only-unpriced window returns totalCostUsd: null
      const ledger2 = new UsageLedger({ storage: createStorage(":memory:") });
      ledger2.recordUsage({
        sessionId: "s-u",
        provider: "unknown-vendor",
        model: "m-x",
        tokensIn: 100,
        tokensOut: 50,
        observedAt: now,
      });
      const unpricedOnly = ledger2.summarizeUsage({ period: "24h", now });
      assert.equal(unpricedOnly.totalCostUsd, null);
      assert.equal(unpricedOnly.unpricedCount, 1);
    } finally {
      storage.close();
    }
  });

  it("arbitrates quotas: newest observedAt wins, equal timestamp local-direct beats aggregated-ledger, missing pct stays unknown", () => {
    const result = arbitrateQuotas([
      {
        provider: "anthropic",
        accountId: "acct-1",
        sourceKind: "local-direct",
        observedAt: 1000,
        remainingPct: 40,
      },
      {
        provider: "anthropic",
        accountId: "acct-1",
        sourceKind: "aggregated-ledger",
        observedAt: 2000,
        remainingPct: 55,
      },
      // Same timestamp tie-breaker -> local-direct wins over aggregated-ledger
      {
        provider: "openai",
        accountId: "acct-2",
        sourceKind: "aggregated-ledger",
        observedAt: 5000,
        remainingPct: 12,
      },
      {
        provider: "openai",
        accountId: "acct-2",
        sourceKind: "local-direct",
        observedAt: 5000,
        remainingPct: 68,
      },
      // Missing percentage -> status: "unknown", remainingPct: null (NEVER 0)
      {
        provider: "gemini",
        accountId: "acct-3",
        sourceKind: "local-direct",
        observedAt: 7000,
        remainingPct: null,
        usedPct: null,
      },
    ]);

    const byProvider = Object.fromEntries(result.map((r) => [r.provider, r]));
    assert.equal(byProvider.anthropic.remainingPct, 55);
    assert.equal(byProvider.anthropic.sourceKind, "aggregated-ledger");

    assert.equal(byProvider.openai.remainingPct, 68);
    assert.equal(byProvider.openai.sourceKind, "local-direct");
    assert.equal(byProvider.openai.status, "ok");

    assert.equal(byProvider.gemini.remainingPct, null);
    assert.equal(byProvider.gemini.usedPct, null);
    assert.equal(byProvider.gemini.status, "unknown");
  });
});
