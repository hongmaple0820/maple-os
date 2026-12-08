/**
 * @fileoverview Dual-tier PluginHost scheduler (`builtin-worker` via Worker Threads
 * and `community-sandbox` via isolated child_process.fork) with lazy activationEvents
 * and host-side RPC permission + allowedHosts enforcement.
 */

import { fork } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Worker } from "node:worker_threads";
import {
  PermissionDeniedError,
  PluginValidationError,
  isHostAllowed,
  validatePluginPermissions,
} from "@magpie-deck/plugin-sdk";

const SRC_DIR = dirname(fileURLToPath(import.meta.url));
const WORKER_RUNNER_PATH = join(SRC_DIR, "plugin-worker.mjs");
const SANDBOX_RUNNER_PATH = join(SRC_DIR, "plugin-sandbox.mjs");

const RPC_METHOD_PERMISSION = Object.freeze({
  "sessions.list": "sessions:read",
  "sessions.get": "sessions:read",
  "sessions.sendMessage": "sessions:control",
  "sessions.start": "sessions:control",
  "approvals.list": "approvals:read",
  "approvals.decide": "approvals:decide",
  "workspace.readFile": "workspace:read",
  "workspace.gitCheckpoint": "workspace:git-mutate",
  "workspace.createWorktree": "workspace:git-mutate",
  "pty.spawn": "pty:spawn",
  "network.fetch": "network:outbound",
  "pet.speak": "pet:stage-control",
  "pet.animate": "pet:stage-control",
  "ui.postPanelSnapshot": "ui:panel-slot",
});

/**
 * Dual-tier PluginHost managing lazy plugin activation, RPC permission boundaries,
 * and crash isolation.
 */
export class PluginHost {
  #locale;
  #rpcHandlers;
  #onLog;
  #strictPermissions;
  #plugins = new Map();
  #nextCallId = 1;

  /**
   * @param {{
   *   locale?: string,
   *   rpcHandlers?: Record<string, (params: unknown, meta: { pluginId: string, manifest: object }) => unknown>,
   *   onLog?: (entry: { pluginId: string, level: string, message: string, meta?: unknown }) => void,
   *   strictPermissions?: boolean,
   * }} [options]
   */
  constructor({ locale = "en", rpcHandlers = {}, onLog, strictPermissions = false } = {}) {
    this.#locale = locale;
    this.#rpcHandlers = rpcHandlers;
    this.#onLog = onLog;
    this.#strictPermissions = strictPermissions;
  }

  /**
   * Register a plugin manifest and module entrypoint lazily without activating yet.
   * @param {object} manifest
   * @param {string} entryPath
   */
  register(manifest, entryPath) {
    if (typeof entryPath !== "string" || entryPath.trim().length === 0) {
      throw new TypeError("PluginHost.register requires a non-empty entryPath");
    }
    const permCheck = validatePluginPermissions(manifest, { strict: this.#strictPermissions });
    if (!permCheck.ok) {
      throw new PluginValidationError(permCheck.errors);
    }
    if (this.#plugins.has(manifest.id)) {
      throw new Error(`Plugin "${manifest.id}" is already registered`);
    }

    const record = {
      manifest: structuredClone(manifest),
      entryPath,
      grantedPermissions: new Set(permCheck.grantedPermissions),
      state: "registered", // registered | activating | active | crashed | stopped
      error: null,
      runtime: null,
      pendingCalls: new Map(),
      activatingPromise: null,
    };
    this.#plugins.set(manifest.id, record);

    return {
      id: manifest.id,
      tier: manifest.tier,
      state: record.state,
      activationEvents: [...manifest.activationEvents],
    };
  }

  async #dispatchHostRpc(record, method, params) {
    const pluginId = record.manifest.id;
    const requiredPerm = RPC_METHOD_PERMISSION[method];
    if (!requiredPerm) {
      throw new PermissionDeniedError(pluginId, "unknown-rpc", `Unknown RPC method "${method}"`);
    }
    if (!record.grantedPermissions.has(requiredPerm)) {
      throw new PermissionDeniedError(pluginId, requiredPerm, `RPC "${method}" denied by host`);
    }

    if (method === "network.fetch") {
      const hostCheck = isHostAllowed(params?.url, record.manifest.allowedHosts ?? []);
      if (!hostCheck.ok) {
        throw new PermissionDeniedError(pluginId, "network:outbound", hostCheck.reason);
      }
    }

    const handler = this.#rpcHandlers[method];
    if (typeof handler !== "function") {
      return { ok: true, stub: true, method, params };
    }
    return handler(params, { pluginId, manifest: record.manifest });
  }

  #rejectPendingCalls(record, err) {
    for (const [, pending] of record.pendingCalls) {
      pending.reject(err);
    }
    record.pendingCalls.clear();
  }

  #handleRuntimeMessage(record, sendFn, msg) {
    if (!msg || typeof msg !== "object") return;

    if (msg.type === "log") {
      this.#onLog?.({
        pluginId: record.manifest.id,
        level: msg.level,
        message: msg.message,
        meta: msg.meta,
      });
      return;
    }

    if (msg.type === "rpc") {
      Promise.resolve(this.#dispatchHostRpc(record, msg.method, msg.params))
        .then((result) => {
          sendFn({ type: "rpc-result", id: msg.id, ok: true, result });
        })
        .catch((err) => {
          sendFn({
            type: "rpc-result",
            id: msg.id,
            ok: false,
            error: {
              name: err?.name || "Error",
              code: err?.code,
              message: err?.message || String(err),
            },
          });
        });
      return;
    }

    if (msg.type === "call-result") {
      const pending = record.pendingCalls.get(msg.id);
      if (!pending) return;
      record.pendingCalls.delete(msg.id);
      if (msg.ok) {
        pending.resolve(msg.result);
      } else {
        const err = new Error(msg.error?.message || "Plugin call failed");
        err.code = msg.error?.code;
        err.name = msg.error?.name || "Error";
        pending.reject(err);
      }
    }
  }

  /**
   * Activate a registered plugin in its tier-appropriate isolation boundary.
   * @param {string} pluginId
   */
  async activate(pluginId) {
    const record = this.#plugins.get(pluginId);
    if (!record) {
      throw new Error(`Plugin "${pluginId}" is not registered`);
    }
    if (record.state === "active") {
      return this.getPluginState(pluginId);
    }
    if (record.activatingPromise) {
      return record.activatingPromise;
    }

    record.state = "activating";
    record.error = null;

    if (record.manifest.tier === "builtin-worker") {
      record.activatingPromise = this.#activateBuiltinWorker(record);
    } else {
      record.activatingPromise = this.#activateCommunitySandbox(record);
    }

    try {
      await record.activatingPromise;
      return this.getPluginState(pluginId);
    } finally {
      record.activatingPromise = null;
    }
  }

  #activateBuiltinWorker(record) {
    return new Promise((resolve, reject) => {
      const worker = new Worker(WORKER_RUNNER_PATH, {
        workerData: {
          manifest: record.manifest,
          entryPath: record.entryPath,
          locale: this.#locale,
        },
      });
      record.runtime = {
        kind: "worker",
        handle: worker,
        send: (msg) => worker.postMessage(msg),
      };

      let settled = false;

      worker.on("message", (msg) => {
        if (msg?.type === "ready") {
          if (settled) return;
          settled = true;
          if (msg.ok) {
            record.state = "active";
            resolve();
          } else {
            record.state = "crashed";
            record.error = msg.error?.message || "Worker activation failed";
            const err = new Error(record.error);
            err.code = msg.error?.code;
            reject(err);
          }
          return;
        }
        this.#handleRuntimeMessage(record, (m) => worker.postMessage(m), msg);
      });

      worker.on("error", (err) => {
        record.state = "crashed";
        record.error = err?.message || String(err);
        this.#rejectPendingCalls(record, err);
        if (!settled) {
          settled = true;
          reject(err);
        }
      });

      worker.on("exit", (code) => {
        if (record.state !== "stopped" && code !== 0) {
          record.state = "crashed";
          record.error = record.error || `Worker exited unexpectedly with code ${code}`;
          const err = new Error(record.error);
          this.#rejectPendingCalls(record, err);
          if (!settled) {
            settled = true;
            reject(err);
          }
        }
      });
    });
  }

  #activateCommunitySandbox(record) {
    return new Promise((resolve, reject) => {
      const cleanEnv = {
        MAGPIE_PLUGIN_SANDBOX: "1",
        NODE_ENV: process.env.NODE_ENV ?? "production",
        ...(process.env.PATH ? { PATH: process.env.PATH } : {}),
        ...(process.env.SystemRoot ? { SystemRoot: process.env.SystemRoot } : {}),
      };

      const child = fork(SANDBOX_RUNNER_PATH, [], {
        env: cleanEnv,
        silent: true,
      });

      record.runtime = {
        kind: "child",
        handle: child,
        send: (msg) => child.send(msg),
      };

      let settled = false;

      child.on("message", (msg) => {
        if (msg?.type === "ready") {
          if (settled) return;
          settled = true;
          if (msg.ok) {
            record.state = "active";
            resolve();
          } else {
            record.state = "crashed";
            record.error = msg.error?.message || "Sandbox activation failed";
            const err = new Error(record.error);
            err.code = msg.error?.code;
            reject(err);
          }
          return;
        }
        this.#handleRuntimeMessage(record, (m) => child.send(m), msg);
      });

      child.on("error", (err) => {
        record.state = "crashed";
        record.error = err?.message || String(err);
        this.#rejectPendingCalls(record, err);
        if (!settled) {
          settled = true;
          reject(err);
        }
      });

      child.on("exit", (code, signal) => {
        if (record.state !== "stopped" && (code !== 0 || signal)) {
          record.state = "crashed";
          record.error = record.error || `Sandbox process exited (code=${code}, signal=${signal})`;
          const err = new Error(record.error);
          this.#rejectPendingCalls(record, err);
          if (!settled) {
            settled = true;
            reject(err);
          }
        }
      });

      child.send({
        type: "init",
        manifest: record.manifest,
        entryPath: record.entryPath,
        locale: this.#locale,
      });
    });
  }

  /**
   * Lazily activate all registered plugins matching an activationEvent (e.g. `onStartup`, `onView:workbench`).
   * Isolates per-plugin activation failures so one faulty plugin does not crash the host.
   * @param {string} eventName
   */
  async triggerEvent(eventName) {
    const matched = [];
    for (const [pluginId, record] of this.#plugins) {
      const events = record.manifest.activationEvents ?? [];
      if (events.includes(eventName) || events.includes("*")) {
        matched.push(pluginId);
      }
    }

    const results = [];
    for (const pluginId of matched) {
      try {
        const info = await this.activate(pluginId);
        results.push({ pluginId, ok: true, state: info.state });
      } catch (err) {
        results.push({ pluginId, ok: false, state: "crashed", error: err?.message || String(err) });
      }
    }
    return results;
  }

  /**
   * Call an exposed method/command on an active plugin.
   * @param {string} pluginId
   * @param {string} method
   * @param {unknown} [args]
   * @param {{ timeoutMs?: number }} [options]
   */
  async callPlugin(pluginId, method, args, { timeoutMs = 5000 } = {}) {
    const record = this.#plugins.get(pluginId);
    if (!record) {
      throw new Error(`Plugin "${pluginId}" is not registered`);
    }
    if (record.state !== "active" || !record.runtime) {
      throw new Error(`Plugin "${pluginId}" is not active (state=${record.state})`);
    }

    const id = this.#nextCallId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        if (record.pendingCalls.has(id)) {
          record.pendingCalls.delete(id);
          reject(new Error(`Plugin call "${pluginId}.${method}" timed out after ${timeoutMs}ms`));
        }
      }, timeoutMs);

      record.pendingCalls.set(id, {
        resolve: (val) => {
          clearTimeout(timer);
          resolve(val);
        },
        reject: (err) => {
          clearTimeout(timer);
          reject(err);
        },
      });

      record.runtime.send({ type: "call", id, method, args });
    });
  }

  getPluginState(pluginId) {
    const record = this.#plugins.get(pluginId);
    if (!record) return null;
    return {
      id: record.manifest.id,
      tier: record.manifest.tier,
      state: record.state,
      error: record.error,
      activationEvents: [...record.manifest.activationEvents],
      permissions: [...record.grantedPermissions],
    };
  }

  listPlugins() {
    return [...this.#plugins.keys()].map((id) => this.getPluginState(id));
  }

  /**
   * Gracefully shut down all active workers and sandboxed child processes.
   */
  async shutdown() {
    const tasks = [];
    for (const [, record] of this.#plugins) {
      if (!record.runtime) {
        record.state = "stopped";
        continue;
      }
      const runtime = record.runtime;
      record.state = "stopped";
      this.#rejectPendingCalls(record, new Error("PluginHost shutting down"));

      tasks.push(
        new Promise((resolve) => {
          const done = () => resolve();
          const timer = setTimeout(async () => {
            try {
              if (runtime.kind === "worker") {
                await runtime.handle.terminate();
              } else {
                runtime.handle.kill("SIGKILL");
              }
            } catch {
              /* ignore */
            }
            done();
          }, 1000);

          runtime.handle.once("exit", () => {
            clearTimeout(timer);
            done();
          });

          try {
            runtime.send({ type: "shutdown", id: this.#nextCallId++ });
          } catch {
            clearTimeout(timer);
            done();
          }
        }),
      );
      record.runtime = null;
    }
    await Promise.all(tasks);
  }
}

/**
 * Factory helper for creating a PluginHost instance.
 * @param {object} [options]
 */
export function createPluginHost(options) {
  return new PluginHost(options);
}
