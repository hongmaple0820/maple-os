/**
 * @fileoverview Entrypoint for `@magpie-deck/plugin-intel-radar`.
 */

import { definePlugin } from "@magpie-deck/plugin-sdk";
import { computeResetConsensus } from "./reset-consensus.mjs";
import { createPriceBook } from "./price-book.mjs";
import { formatAiBriefing, formatFreeTokenDeals } from "./briefing-deals.mjs";

export {
  computeResetConsensus,
  createPriceBook,
  formatAiBriefing,
  formatFreeTokenDeals,
};

export const MANIFEST = Object.freeze({
  id: "@builtin/intel-radar",
  name: Object.freeze({
    en: "Magpie Intel Radar",
    zh: "鹊枢 AI 情报雷达",
  }),
  version: "0.1.0",
  main: "./src/index.mjs",
  tier: "builtin-worker",
  activationEvents: Object.freeze(["onStartup"]),
  permissions: Object.freeze(["sessions:read"]),
  allowedHosts: Object.freeze([]),
});

export default definePlugin(MANIFEST, {
  activate(ctx) {
    ctx.log.info("intel-radar plugin active");
    return {
      commands: {
        computeResets: (args) => computeResetConsensus(args?.observations ?? []),
        formatBriefing: (args) => formatAiBriefing(args?.items ?? [], args?.locale ?? "en"),
        formatDeals: (args) => formatFreeTokenDeals(args?.deals ?? [], args?.locale ?? "en"),
      },
    };
  },
});
