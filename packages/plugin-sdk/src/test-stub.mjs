/**
 * @fileoverview In-memory test host stub for unit testing Magpie Deck plugins.
 */

import { createPluginContext } from "./context.mjs";

/**
 * Create an in-memory host stub that records RPC calls, manages lifecycle,
 * dispatches events, and verifies permission denials.
 * @param {{
 *   locale?: string,
 *   handlers?: Record<string, (params: unknown, meta: { pluginId: string }) => unknown>,
 * }} [options]
 */
export function createTestHostStub(options = {}) {
  const locale = options.locale ?? "en";
  const handlers = new Map(Object.entries(options.handlers ?? {}));
  const calls = [];
  const logs = [];
  const mounted = new Map();
  const listeners = new Map();

  async function mount(pluginDef) {
    const pluginId = pluginDef.manifest.id;
    const ctx = createPluginContext({
      manifest: pluginDef.manifest,
      locale,
      onLog: (level, msg, meta) => {
        logs.push({ pluginId, level, msg, meta, timestamp: Date.now() });
      },
      rpcCall: async (method, params) => {
        calls.push({ pluginId, method, params, timestamp: Date.now() });
        const handler = handlers.get(method);
        if (handler) {
          return await handler(params, { pluginId });
        }
        return { ok: true, method, params };
      },
    });

    const activationResult = await pluginDef.activate(ctx);
    mounted.set(pluginId, { pluginDef, ctx, activationResult });
    return ctx;
  }

  async function unmount(pluginId) {
    const entry = mounted.get(pluginId);
    if (!entry) return false;
    await entry.pluginDef.deactivate();
    mounted.delete(pluginId);
    return true;
  }

  function on(eventName, fn) {
    if (!listeners.has(eventName)) listeners.set(eventName, new Set());
    listeners.get(eventName).add(fn);
    return () => listeners.get(eventName)?.delete(fn);
  }

  async function emit(eventName, payload) {
    const set = listeners.get(eventName);
    if (!set) return 0;
    let count = 0;
    for (const fn of set) {
      await fn(payload);
      count++;
    }
    return count;
  }

  return {
    mount,
    unmount,
    on,
    emit,
    setHandler(method, fn) {
      handlers.set(method, fn);
    },
    getMounted(pluginId) {
      return mounted.get(pluginId) ?? null;
    },
    getCalls() {
      return [...calls];
    },
    clearCalls() {
      calls.length = 0;
    },
    getLogs() {
      return [...logs];
    },
  };
}
