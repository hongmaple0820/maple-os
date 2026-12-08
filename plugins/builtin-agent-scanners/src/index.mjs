/**
 * @fileoverview Entrypoint for `@magpie-deck/plugin-agent-scanners`.
 */

import { definePlugin } from "@magpie-deck/plugin-sdk";
import { AGENT_CLIENT_CATALOG, getClientDescriptor } from "./catalog.mjs";
import { isForbiddenConfigArtifact, scanClientDirectory } from "./scanner.mjs";

export {
  AGENT_CLIENT_CATALOG,
  getClientDescriptor,
  isForbiddenConfigArtifact,
  scanClientDirectory,
};

export const MANIFEST = Object.freeze({
  id: "@builtin/agent-scanners",
  name: Object.freeze({
    en: "Magpie 29 Agent Scanners",
    zh: "鹊枢 29 客户端状态扫描器",
  }),
  version: "0.1.0",
  main: "./src/index.mjs",
  tier: "builtin-worker",
  activationEvents: Object.freeze(["onStartup"]),
  permissions: Object.freeze(["sessions:read", "workspace:read"]),
  allowedHosts: Object.freeze([]),
});

export default definePlugin(MANIFEST, {
  activate(ctx) {
    ctx.log.info(`agent-scanners loaded ${AGENT_CLIENT_CATALOG.length} client descriptors`);
    return {
      commands: {
        listCatalog: () => AGENT_CLIENT_CATALOG,
        scanDirectory: (args) => scanClientDirectory(args),
      },
    };
  },
});
