import { createInterface } from "node:readline";

export const SCHEMA_VERSION = "magpie-deck.plugin.v2";
export const PETPACK_SCHEMA_VERSION = "magpie-deck.petpack.v1";

export const ALLOWED_PERMISSIONS = Object.freeze([
  "sessions:read",
  "approvals:read",
  "pet:stage-control",
  "network:outbound",
  "ui:panel-slot",
]);

const SAFE_ID_RE = /^[A-Za-z0-9._-]{1,96}$/;

/**
 * Validates a `magpie-deck.plugin.v2` manifest object matching `crates/magpie-contracts/src/plugin.rs`.
 */
export function validateManifest(manifest) {
  const errors = [];
  if (!manifest || typeof manifest !== "object") {
    throw new Error("Plugin manifest must be an object");
  }
  if (manifest.schema !== SCHEMA_VERSION) {
    errors.push(`schema must be ${SCHEMA_VERSION}`);
  }
  if (typeof manifest.id !== "string" || !SAFE_ID_RE.test(manifest.id) || manifest.id.includes("..")) {
    errors.push("id must match ^[A-Za-z0-9._-]{1,96}$ without '..'");
  }
  if (!manifest.name || typeof manifest.name.en !== "string" || typeof manifest.name.zh !== "string") {
    errors.push("name must provide bilingual { en, zh } strings");
  }
  if (typeof manifest.version !== "string" || !manifest.version.trim()) {
    errors.push("version must be a non-empty string");
  }
  if (!["builtin-crate", "asset-pack", "external-rpc"].includes(manifest.tier)) {
    errors.push("tier must be one of builtin-crate | asset-pack | external-rpc");
  }
  if (manifest.tier === "external-rpc") {
    if (!manifest.runtime || typeof manifest.runtime.command !== "string" || !manifest.runtime.command.trim()) {
      errors.push("external-rpc plugins require runtime.command");
    }
    if (manifest.runtime?.transport !== "stdio-jsonrpc") {
      errors.push("external-rpc plugins require runtime.transport = 'stdio-jsonrpc'");
    }
  }
  const perms = Array.isArray(manifest.permissions) ? manifest.permissions : [];
  for (const p of perms) {
    if (!ALLOWED_PERMISSIONS.includes(p)) {
      errors.push(`unsupported permission '${p}'`);
    }
  }
  if (manifest.uiSlot) {
    if (manifest.uiSlot.sandbox !== "allow-scripts") {
      errors.push("uiSlot.sandbox must be strictly 'allow-scripts'");
    }
    const entry = String(manifest.uiSlot.entry || "");
    if (!entry || entry.startsWith("/") || entry.includes("..")) {
      errors.push("uiSlot.entry must be a safe relative path without '..'");
    }
  }
  if (errors.length > 0) {
    throw new Error(`Invalid plugin manifest: ${errors.join("; ")}`);
  }
  return manifest;
}

/**
 * Helper to define a validated external plugin descriptor and method map.
 */
export function definePlugin(definition) {
  if (!definition || typeof definition !== "object") {
    throw new Error("definePlugin expects { manifest, methods }");
  }
  const manifest = validateManifest(definition.manifest);
  const methods = definition.methods && typeof definition.methods === "object" ? definition.methods : {};
  return Object.freeze({ manifest, methods });
}

/**
 * Starts a newline-delimited JSON-RPC 2.0 server over stdio compatible with `crates/magpie-plugin-host/src/external_rpc.rs`.
 */
export function startStdioRpcServer(pluginDef, { input = process.stdin, output = process.stdout } = {}) {
  const { manifest, methods } = pluginDef?.manifest ? pluginDef : definePlugin(pluginDef);
  const rl = createInterface({ input, crlfDelay: Infinity });

  const writeLine = (obj) => {
    const line = `${JSON.stringify(obj)}\n`;
    if (Buffer.byteLength(line, "utf8") > 64 * 1024) {
      output.write(
        `${JSON.stringify({
          jsonrpc: "2.0",
          id: obj.id ?? null,
          error: { code: -32603, message: "Response exceeded 64 KiB cap" },
        })}\n`
      );
      return;
    }
    output.write(line);
  };

  let queue = Promise.resolve();
  rl.on("line", (rawLine) => {
    queue = queue.then(async () => {
      const trimmed = rawLine.trim();
      if (!trimmed) return;
      let req;
      try {
        req = JSON.parse(trimmed);
      } catch {
        return;
      }
      const id = req.id ?? null;
      const method = String(req.method || "");
      const params = req.params ?? {};

      if (method === "initialize") {
        const custom =
          typeof methods.initialize === "function" ? await methods.initialize(params) : {};
        writeLine({
          jsonrpc: "2.0",
          id,
          result: {
            ok: true,
            plugin: manifest.id,
            version: manifest.version,
            hasDaemonTokenEnv: Boolean(process.env.MAGPIE_DAEMON_TOKEN),
            ...(custom && typeof custom === "object" ? custom : {}),
          },
        });
        return;
      }

      if (method === "ping") {
        writeLine({ jsonrpc: "2.0", id, result: { pong: true, plugin: manifest.id, pid: process.pid } });
        return;
      }

      if (method === "shutdown") {
        if (typeof methods.shutdown === "function") {
          await methods.shutdown(params);
        }
        writeLine({ jsonrpc: "2.0", id, result: { ok: true } });
        rl.close();
        return;
      }

      const handler = methods[method];
      if (typeof handler !== "function") {
        writeLine({
          jsonrpc: "2.0",
          id,
          error: { code: -32601, message: `Method not found: ${method}` },
        });
        return;
      }

      try {
        const result = await handler(params);
        writeLine({ jsonrpc: "2.0", id, result: result ?? null });
      } catch (err) {
        writeLine({
          jsonrpc: "2.0",
          id,
          error: { code: -32000, message: err instanceof Error ? err.message : String(err) },
        });
      }
    });
  });

  return { close: () => rl.close() };
}

/**
 * In-memory test host stub for unit-testing plugins without spawning a full Rust daemon.
 */
export function createTestHostStub(pluginDef) {
  const { manifest, methods } = pluginDef?.manifest ? pluginDef : definePlugin(pluginDef);
  return {
    manifest,
    async call(method, params = {}) {
      if (method === "initialize") {
        const extra = typeof methods.initialize === "function" ? await methods.initialize(params) : {};
        return { ok: true, plugin: manifest.id, version: manifest.version, ...extra };
      }
      if (method === "ping") {
        return { pong: true, plugin: manifest.id };
      }
      const fn = methods[method];
      if (typeof fn !== "function") {
        throw new Error(`Method not found: ${method}`);
      }
      return fn(params);
    },
  };
}
