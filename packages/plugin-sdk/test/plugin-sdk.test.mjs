import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  PermissionDeniedError,
  PluginValidationError,
  definePlugin,
  validatePluginPermissions,
  createPluginContext,
  createTestHostStub,
} from "../src/index.mjs";

const sampleManifest = {
  id: "@community/test-notifier",
  name: { en: "Test Notifier", zh: "测试通知器" },
  version: "0.1.0",
  tier: "community-sandbox",
  main: "./index.mjs",
  activationEvents: ["onStartup"],
  permissions: ["sessions:read", "network:outbound", "ui:panel-slot"],
  allowedHosts: ["api.github.com", "*.hongmaple.top"],
};

describe("@magpie-deck/plugin-sdk definePlugin and permissions", () => {
  it("validates manifest and flags elevated permissions on community-sandbox", () => {
    const res = validatePluginPermissions({
      ...sampleManifest,
      permissions: ["sessions:read", "workspace:git-mutate"],
    });
    assert.equal(res.ok, true);
    assert.deepEqual(res.requiresHostApproval, ["workspace:git-mutate"]);
    assert.equal(res.warnings.length, 1);

    const strictRes = validatePluginPermissions(
      {
        ...sampleManifest,
        permissions: ["sessions:read", "workspace:git-mutate"],
      },
      { strict: true },
    );
    assert.equal(strictRes.ok, false);
  });

  it("throws PluginValidationError for invalid manifest or missing activate", () => {
    assert.throws(
      () =>
        definePlugin(
          { ...sampleManifest, allowedHosts: [] },
          { activate: () => {} },
        ),
      PluginValidationError,
    );

    assert.throws(
      () => definePlugin(sampleManifest, {}),
      PluginValidationError,
    );
  });
});

describe("@magpie-deck/plugin-sdk context isolation and test host stub", () => {
  it("enforces permissions and allowedHosts, throwing PermissionDeniedError", async () => {
    const plugin = definePlugin(sampleManifest, {
      async activate(ctx) {
        const list = await ctx.sessions.list();
        await ctx.network.fetch("https://scale-os.hongmaple.top/status");
        return list;
      },
    });

    const stub = createTestHostStub({
      locale: "zh",
      handlers: {
        "sessions.list": async () => ({ sessions: [{ id: "s1" }] }),
        "network.fetch": async ({ url }) => ({ status: 200, url }),
      },
    });

    const ctx = await stub.mount(plugin);
    assert.equal(ctx.i18n.locale, "zh");
    assert.equal(ctx.i18n.t("common.author"), "鸿枫 / hongmaple");

    const calls = stub.getCalls();
    assert.equal(calls.length, 2);
    assert.equal(calls[0].method, "sessions.list");
    assert.equal(calls[1].method, "network.fetch");

    // Unauthorized capability throws PermissionDeniedError
    assert.throws(
      () => ctx.approvals.decide({ askId: "a1", action: "allow-once" }),
      (err) => err instanceof PermissionDeniedError && err.permission === "approvals:decide",
    );
    assert.throws(
      () => ctx.workspace.gitCheckpoint({ sessionId: "s1" }),
      (err) => err instanceof PermissionDeniedError && err.permission === "workspace:git-mutate",
    );

    // Unlisted outbound host throws PermissionDeniedError
    assert.throws(
      () => ctx.network.fetch("https://evil.example.org/exfil"),
      (err) => err instanceof PermissionDeniedError && err.permission === "network:outbound",
    );

    // Oversized UI panel payload is rejected
    assert.throws(
      () => ctx.ui.postPanelSnapshot({ blob: "x".repeat(70_000) }),
      RangeError,
    );

    await stub.unmount(sampleManifest.id);
    assert.equal(stub.getMounted(sampleManifest.id), null);
  });

  it("supports direct createPluginContext and event bus on stub", async () => {
    const ctx = createPluginContext({
      manifest: {
        ...sampleManifest,
        tier: "builtin-worker",
        permissions: ["pet:stage-control"],
      },
      rpcCall: async (method, params) => ({ method, params }),
      locale: "en",
    });

    const res = await ctx.pet.speak({ text: "Tests passed!" });
    assert.equal(res.method, "pet.speak");

    const stub = createTestHostStub();
    let seen = null;
    stub.on("ask.created", (payload) => {
      seen = payload;
    });
    const delivered = await stub.emit("ask.created", { askId: "a1" });
    assert.equal(delivered, 1);
    assert.deepEqual(seen, { askId: "a1" });
  });
});
