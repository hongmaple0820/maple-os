/**
 * @fileoverview Bilingual AI briefing & free token deal formatter for Intel Radar.
 */

import { normalizeLocale } from "@magpie-deck/i18n";

export function formatAiBriefing(items = [], locale = "en") {
  const norm = normalizeLocale(locale);
  return items.map((item) => ({
    id: item.id,
    provider: item.provider,
    title: norm === "zh" ? (item.titleZh ?? item.titleEn ?? item.title ?? "") : (item.titleEn ?? item.titleZh ?? item.title ?? ""),
    summary: norm === "zh" ? (item.summaryZh ?? item.summaryEn ?? item.summary ?? "") : (item.summaryEn ?? item.summaryZh ?? item.summary ?? ""),
    publishedAt: item.publishedAt ?? null,
    url: item.url ?? null,
  }));
}

export function formatFreeTokenDeals(deals = [], locale = "en") {
  const norm = normalizeLocale(locale);
  return deals.map((d) => ({
    id: d.id,
    provider: d.provider,
    quotaLabel: norm === "zh" ? (d.quotaLabelZh ?? d.quotaLabelEn ?? "") : (d.quotaLabelEn ?? d.quotaLabelZh ?? ""),
    expiresAt: d.expiresAt ?? null,
    verifiedOfficial: Boolean(d.verifiedOfficial),
    url: d.url ?? null,
  }));
}
