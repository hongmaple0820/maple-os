import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  MANIFEST,
  computeResetConsensus,
  createPriceBook,
  formatAiBriefing,
  formatFreeTokenDeals,
} from "../src/index.mjs";

describe("@magpie-deck/plugin-intel-radar", () => {
  it("computes offline reset consensus, resolves immutable historical prices, and formats bilingual feeds", () => {
    assert.equal(MANIFEST.id, "@builtin/intel-radar");

    const resets = computeResetConsensus([
      { provider: "claude", resetAtMs: 1_700_000_010_000, sourceKind: "local-direct" },
      { provider: "claude", resetAtMs: 1_700_000_020_000, sourceKind: "aggregated-ledger" },
      { provider: "codex", resetAtMs: 1_700_000_500_000, sourceKind: "local-direct" },
    ]);
    assert.equal(resets.length, 2);
    assert.equal(resets[0].confidence, "high");
    assert.equal(resets[0].consensusResetAtMs, 1_700_000_015_000);

    const book = createPriceBook([
      { provider: "anthropic", model: "claude-sonnet", effectiveFromIso: "2026-01-01T00:00:00Z", inputPer1MUsd: 3.0 },
      { provider: "anthropic", model: "claude-sonnet", effectiveFromIso: "2026-06-01T00:00:00Z", inputPer1MUsd: 2.5 },
    ]);
    assert.equal(book.resolvePriceSnapshot("anthropic", "claude-sonnet", "2026-03-15T12:00:00Z").inputPer1MUsd, 3.0);
    assert.equal(book.resolvePriceSnapshot("anthropic", "claude-sonnet", "2026-07-01T00:00:00Z").inputPer1MUsd, 2.5);

    const briefing = formatAiBriefing(
      [{ id: "b1", provider: "openai", titleEn: "Model Release", titleZh: "模型发布", summaryEn: "EN", summaryZh: "ZH" }],
      "zh",
    );
    assert.equal(briefing[0].title, "模型发布");

    const deals = formatFreeTokenDeals(
      [{ id: "d1", provider: "gemini", quotaLabelEn: "Free tier", quotaLabelZh: "免费额度", verifiedOfficial: true }],
      "en",
    );
    assert.equal(deals[0].quotaLabel, "Free tier");
  });
});
