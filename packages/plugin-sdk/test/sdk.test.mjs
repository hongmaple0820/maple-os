import { test } from "node:test";
import assert from "node:assert/strict";
import { PassThrough } from "node:stream";
import {
  ALLOWED_PERMISSIONS,
  createTestHostStub,
  definePlugin,
  SCHEMA_VERSION,
  startStdioRpcServer,
  validateManifest,
} from "../src/index.mjs";

const SAMPLE_MANIFEST = {
  schema: SCHEMA_VERSION,
  id: "community.sample-sdk-plugin",
  name: { en: "SDK Test Plugin", zh: "SDK 测试插件" },
  version: "2.0.0",
  tier: "external-rpc",
  runtime: { command: "node", args: ["index.mjs"], transport: "stdio-jsonrpc" },
  activationEvents: ["onStartup"],
  permissions: ["sessions:read", "ui:panel-slot"],
  uiSlot: {
    id: "panel",
    title: { en: "Panel", zh: "面板" },
    entry: "ui/panel.html",
    sandbox: "allow-scripts",
  },
};

test("validateManifest enforces schema, safe ids, and sandboxed uiSlot", () => {
  assert.equal(validateManifest(SAMPLE_MANIFEST).id, "community.sample-sdk-plugin");
  assert.ok(ALLOWED_PERMISSIONS.includes("pet:stage-control"));
  assert.throws(
    () => validateManifest({ ...SAMPLE_MANIFEST, id: "../escape" }),
    /Unsafe|must match/i
  );
  assert.throws(
    () =>
      validateManifest({
        ...SAMPLE_MANIFEST,
        uiSlot: { ...SAMPLE_MANIFEST.uiSlot, sandbox: "allow-same-origin" },
      }),
    /allow-scripts/
  );
});

test("startStdioRpcServer handles initialize, ping, custom method, and unknown method", async () => {
  const def = definePlugin({
    manifest: SAMPLE_MANIFEST,
    methods: {
      echo: (params) => ({ ok: true, params }),
    },
  });

  const host = createTestHostStub(def);
  const initStub = await host.call("initialize");
  assert.equal(initStub.ok, true);

  const input = new PassThrough();
  const output = new PassThrough();
  const lines = [];
  output.setEncoding("utf8");
  output.on("data", (chunk) => {
    for (const part of chunk.split("\n")) {
      if (part.trim()) lines.push(JSON.parse(part));
    }
  });

  const srv = startStdioRpcServer(def, { input, output });
  input.write(`${JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params: {} })}\n`);
  input.write(`${JSON.stringify({ jsonrpc: "2.0", id: 2, method: "echo", params: { msg: "hi" } })}\n`);
  input.write(`${JSON.stringify({ jsonrpc: "2.0", id: 3, method: "unknown", params: {} })}\n`);
  input.write(`${JSON.stringify({ jsonrpc: "2.0", id: 4, method: "shutdown", params: {} })}\n`);

  await new Promise((r) => setTimeout(r, 40));
  srv.close();

  assert.equal(lines.length, 4);
  assert.equal(lines[0].result.ok, true);
  assert.equal(lines[1].result.params.msg, "hi");
  assert.equal(lines[2].error.code, -32601);
  assert.equal(lines[3].result.ok, true);
});
