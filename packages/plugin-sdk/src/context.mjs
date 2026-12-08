/**
 * @fileoverview Permission-gated runtime context proxy for Magpie Deck plugins.
 */

import { UI_SANDBOX_MAX_PAYLOAD_BYTES } from "@magpie-deck/contracts";
import { createTranslator } from "@magpie-deck/i18n";
import { PermissionDeniedError, PluginValidationError } from "./errors.mjs";
import { isHostAllowed, validatePluginPermissions } from "./permissions.mjs";

/**
 * Create a restricted capability context based on manifest.permissions.
 * Any unauthorized method call throws PermissionDeniedError synchronously.
 * @param {{
 *   manifest: object,
 *   rpcCall: (method: string, params?: unknown) => Promise<unknown>,
 *   locale?: string,
 *   onLog?: (level: string, msg: string, meta?: unknown) => void,
 * }} options
 */
export function createPluginContext({ manifest, rpcCall, locale = "en", onLog }) {
  const permCheck = validatePluginPermissions(manifest);
  if (!permCheck.ok) {
    throw new PluginValidationError(permCheck.errors);
  }
  if (typeof rpcCall !== "function") {
    throw new TypeError("createPluginContext requires an rpcCall function");
  }

  const pluginId = manifest.id;
  const granted = new Set(permCheck.grantedPermissions);
  const allowedHosts = Array.isArray(manifest.allowedHosts) ? [...manifest.allowedHosts] : [];
  const i18n = createTranslator(locale);

  function requirePerm(perm, detail) {
    if (!granted.has(perm)) {
      throw new PermissionDeniedError(pluginId, perm, detail);
    }
  }

  return Object.freeze({
    pluginId,
    tier: manifest.tier,
    permissions: Object.freeze([...granted]),
    i18n,

    log: Object.freeze({
      info: (msg, meta) => onLog?.("info", msg, meta),
      warn: (msg, meta) => onLog?.("warn", msg, meta),
      error: (msg, meta) => onLog?.("error", msg, meta),
    }),

    sessions: Object.freeze({
      list: (params = {}) => {
        requirePerm("sessions:read");
        return rpcCall("sessions.list", params);
      },
      get: (sessionId) => {
        requirePerm("sessions:read");
        return rpcCall("sessions.get", { sessionId });
      },
      sendMessage: (params) => {
        requirePerm("sessions:control");
        return rpcCall("sessions.sendMessage", params);
      },
      start: (params) => {
        requirePerm("sessions:control");
        return rpcCall("sessions.start", params);
      },
    }),

    approvals: Object.freeze({
      list: (params = {}) => {
        requirePerm("approvals:read");
        return rpcCall("approvals.list", params);
      },
      decide: (params) => {
        requirePerm("approvals:decide");
        return rpcCall("approvals.decide", params);
      },
    }),

    workspace: Object.freeze({
      readFile: (params) => {
        requirePerm("workspace:read");
        return rpcCall("workspace.readFile", params);
      },
      gitCheckpoint: (params) => {
        requirePerm("workspace:git-mutate");
        return rpcCall("workspace.gitCheckpoint", params);
      },
      createWorktree: (params) => {
        requirePerm("workspace:git-mutate");
        return rpcCall("workspace.createWorktree", params);
      },
    }),

    pty: Object.freeze({
      spawn: (params) => {
        requirePerm("pty:spawn");
        return rpcCall("pty.spawn", params);
      },
    }),

    network: Object.freeze({
      fetch: (url, init = {}) => {
        requirePerm("network:outbound");
        const hostCheck = isHostAllowed(url, allowedHosts);
        if (!hostCheck.ok) {
          throw new PermissionDeniedError(pluginId, "network:outbound", hostCheck.reason);
        }
        return rpcCall("network.fetch", { url, init });
      },
    }),

    pet: Object.freeze({
      speak: (params) => {
        requirePerm("pet:stage-control");
        return rpcCall("pet.speak", params);
      },
      animate: (params) => {
        requirePerm("pet:stage-control");
        return rpcCall("pet.animate", params);
      },
    }),

    ui: Object.freeze({
      postPanelSnapshot: (snapshot) => {
        requirePerm("ui:panel-slot");
        const bytes = Buffer.byteLength(JSON.stringify(snapshot ?? null), "utf8");
        if (bytes > UI_SANDBOX_MAX_PAYLOAD_BYTES) {
          throw new RangeError(
            `UI panel snapshot payload (${bytes} bytes) exceeds ${UI_SANDBOX_MAX_PAYLOAD_BYTES} bytes limit`,
          );
        }
        return rpcCall("ui.postPanelSnapshot", snapshot);
      },
    }),
  });
}
