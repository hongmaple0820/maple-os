/**
 * @fileoverview Runtime i18n lookup, interpolation, and wearable/IM formatters
 * for Magpie Deck (@magpie-deck/i18n). Zero external dependencies.
 */

import { DICTIONARIES, LOCALES } from "./dictionaries.mjs";

export { DICTIONARIES, LOCALES };

/**
 * Normalize an arbitrary locale tag to `"en"` or `"zh"`.
 * @param {string | null | undefined} locale
 * @returns {"en" | "zh"}
 */
export function normalizeLocale(locale) {
  if (typeof locale !== "string") return "en";
  const cleaned = locale.trim().toLowerCase();
  if (cleaned === "zh" || cleaned.startsWith("zh-") || cleaned.startsWith("zh_")) {
    return "zh";
  }
  return "en";
}

function getByPath(obj, dottedKey) {
  if (!obj || typeof dottedKey !== "string") return undefined;
  const parts = dottedKey.split(".");
  let cur = obj;
  for (const part of parts) {
    if (cur === null || typeof cur !== "object" || !(part in cur)) {
      return undefined;
    }
    cur = cur[part];
  }
  return typeof cur === "string" ? cur : undefined;
}

function interpolate(template, vars) {
  if (!vars || typeof vars !== "object") return template;
  return template.replace(/\{\{\s*([a-zA-Z0-9_.-]+)\s*\}\}/g, (match, name) => {
    if (Object.prototype.hasOwnProperty.call(vars, name) && vars[name] !== undefined) {
      return String(vars[name]);
    }
    return match;
  });
}

function truncateUtf8(str, maxBytes) {
  if (!Number.isFinite(maxBytes) || maxBytes <= 0) return "";
  if (Buffer.byteLength(str, "utf8") <= maxBytes) return str;
  const suffix = maxBytes >= 4 ? "..." : "";
  const budget = maxBytes - Buffer.byteLength(suffix, "utf8");
  let out = "";
  for (const ch of str) {
    const next = out + ch;
    if (Buffer.byteLength(next, "utf8") > budget) break;
    out = next;
  }
  return out + suffix;
}

/**
 * Translate a dotted key in the specified locale with optional `{{var}}` interpolation.
 * Falls back to English, then to the raw key if missing.
 * @param {string | null | undefined} locale
 * @param {string} key
 * @param {Record<string, unknown>} [vars]
 * @returns {string}
 */
export function t(locale, key, vars) {
  const norm = normalizeLocale(locale);
  const template =
    getByPath(DICTIONARIES[norm], key) ??
    getByPath(DICTIONARIES.en, key) ??
    key;
  return interpolate(template, vars);
}

/**
 * Create a bound translator helper for a locale.
 * @param {string | null | undefined} locale
 */
export function createTranslator(locale) {
  const norm = normalizeLocale(locale);
  return Object.freeze({
    locale: norm,
    t: (key, vars) => t(norm, key, vars),
    formatWearableAskSummary: (ask, maxBytes) =>
      formatWearableAskSummary(norm, ask, maxBytes),
    formatImApprovalCard: (ask) => formatImApprovalCard(norm, ask),
  });
}

/**
 * Format a compact UTF-8 byte-bounded summary for smartbands/smartwatches.
 * @param {string | null | undefined} locale
 * @param {{ riskLevel?: string, client?: string, toolName?: string, summary?: string, hostLabel?: string }} ask
 * @param {number} [maxBytes=120]
 * @returns {string}
 */
export function formatWearableAskSummary(locale, ask = {}, maxBytes = 120) {
  const norm = normalizeLocale(locale);
  const riskKey = ask.riskLevel || "medium";
  const riskLabel = t(norm, `approvals.riskLevels.${riskKey}`);
  const actor = ask.client || ask.hostLabel || "agent";
  const body = (ask.summary || ask.toolName || "").replace(/\s+/g, " ").trim();
  const isHighRisk = riskKey === "high" || riskKey === "critical";

  const prefix = isHighRisk
    ? `[${riskLabel}!]`
    : `[${riskLabel}]`;

  const raw = body
    ? `${prefix} ${actor}: ${body}`
    : `${prefix} ${actor}`;

  return truncateUtf8(raw, maxBytes);
}

/**
 * Format a structured IM approval card with automatic high/critical circuit-breaker lock.
 * @param {string | null | undefined} locale
 * @param {{
 *   askId?: string,
 *   fenceToken?: number,
 *   kind?: string,
 *   riskLevel?: string,
 *   hostLabel?: string,
 *   client?: string,
 *   toolName?: string,
 *   summary?: string,
 * }} ask
 * @returns {{
 *   locale: "en" | "zh",
 *   title: string,
 *   riskBadge: string,
 *   riskLevel: string,
 *   fenceToken: number,
 *   summary: string,
 *   quickAllowDisabled: boolean,
 *   actions: string[],
 *   warning: string | null,
 *   hint: string,
 *   markdown: string,
 * }}
 */
export function formatImApprovalCard(locale, ask = {}) {
  const norm = normalizeLocale(locale);
  const riskLevel = ask.riskLevel || "medium";
  const riskBadge = t(norm, `approvals.riskLevels.${riskLevel}`);
  const host = ask.hostLabel || "local";
  const client = ask.client || "agent";
  const kind = ask.kind || "approval";
  const fenceToken = Number.isInteger(ask.fenceToken) ? ask.fenceToken : 0;
  const summary = ask.summary || ask.toolName || "";
  const quickAllowDisabled = riskLevel === "high" || riskLevel === "critical";

  const title = t(norm, "im.cardHeader", {
    host,
    client,
    kind,
    fenceToken,
  });

  const warning = quickAllowDisabled
    ? t(norm, "approvals.circuitBreakerIm", { riskLevel: riskBadge })
    : null;

  const hint = quickAllowDisabled
    ? t(norm, "im.cardBlockedHint")
    : t(norm, "im.cardApproveHint");

  const actions = quickAllowDisabled
    ? ["deny"]
    : ["allow-once", "deny"];

  const lines = [
    `**${title}**`,
    `[${riskBadge}] ${summary}`,
    ...(warning ? [`> ${warning}`] : []),
    hint,
  ];

  return {
    locale: norm,
    title,
    riskBadge,
    riskLevel,
    fenceToken,
    summary,
    quickAllowDisabled,
    actions,
    warning,
    hint,
    markdown: lines.join("\n"),
  };
}
