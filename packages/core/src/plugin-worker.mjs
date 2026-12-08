/**
 * @fileoverview Worker-thread bootstrapper for `builtin-worker` Magpie Deck plugins.
 */

import { parentPort, workerData } from "node:worker_threads";
import { pathToFileURL } from "node:url";
import { createPluginContext } from "@magpie-deck/plugin-sdk";

const { manifest, entryPath, locale = "en" } = workerData;

let nextRpcId = 1;
const pendingRpc = new Map();
let pluginExports = null;
let activateResult = null;
let deactivated = false;

function rpcCall(method, params) {
  return new Promise((resolve, reject) => {
    const id = nextRpcId++;
    pendingRpc.set(id, { resolve, reject });
    parentPort.postMessage({ type: "rpc", id, method, params });
  });
}

function resolvePluginHandler(method) {
  if (activateResult && typeof activateResult[method] === "function") {
    return activateResult[method].bind(activateResult);
  }
  if (activateResult?.commands && typeof activateResult.commands[method] === "function") {
    return activateResult.commands[method].bind(activateResult.commands);
  }
  if (pluginExports?.commands && typeof pluginExports.commands[method] === "function") {
    return pluginExports.commands[method].bind(pluginExports.commands);
  }
  if (pluginExports && typeof pluginExports[method] === "function") {
    return pluginExports[method].bind(pluginExports);
  }
  return null;
}

parentPort.on("message", async (msg) => {
  if (!msg || typeof msg !== "object") return;

  if (msg.type === "rpc-result") {
    const pending = pendingRpc.get(msg.id);
    if (!pending) return;
    pendingRpc.delete(msg.id);
    if (msg.ok) {
      pending.resolve(msg.result);
    } else {
      const err = new Error(msg.error?.message || "RPC error");
      err.code = msg.error?.code;
      err.name = msg.error?.name || "Error";
      pending.reject(err);
    }
    return;
  }

  if (msg.type === "call") {
    try {
      const handler = resolvePluginHandler(msg.method);
      if (!handler) {
        throw new Error(`Plugin "${manifest.id}" does not expose method "${msg.method}"`);
      }
      const result = await handler(msg.args);
      parentPort.postMessage({ type: "call-result", id: msg.id, ok: true, result });
    } catch (err) {
      parentPort.postMessage({
        type: "call-result",
        id: msg.id,
        ok: false,
        error: { name: err?.name || "Error", code: err?.code, message: err?.message || String(err) },
      });
    }
    return;
  }

  if (msg.type === "shutdown") {
    try {
      if (!deactivated && typeof pluginExports?.deactivate === "function") {
        deactivated = true;
        await pluginExports.deactivate();
      }
      parentPort.postMessage({ type: "shutdown-ack", id: msg.id, ok: true });
    } catch (err) {
      parentPort.postMessage({
        type: "shutdown-ack",
        id: msg.id,
        ok: false,
        error: { message: err?.message || String(err) },
      });
    } finally {
      process.exit(0);
    }
  }
});

try {
  const mod = await import(pathToFileURL(entryPath).href);
  pluginExports = mod?.default ?? mod;
  const ctx = createPluginContext({
    manifest,
    rpcCall,
    locale,
    onLog: (level, message, meta) => {
      parentPort.postMessage({ type: "log", level, message, meta });
    },
  });
  if (typeof pluginExports?.activate !== "function") {
    throw new Error(`Plugin "${manifest.id}" must export activate(ctx)`);
  }
  activateResult = await pluginExports.activate(ctx);
  parentPort.postMessage({ type: "ready", ok: true });
} catch (err) {
  parentPort.postMessage({
    type: "ready",
    ok: false,
    error: { name: err?.name || "Error", code: err?.code, message: err?.message || String(err) },
  });
}
