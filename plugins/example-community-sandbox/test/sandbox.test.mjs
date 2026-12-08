import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { createPluginHost } from "@magpie-deck/core";
import { MANIFEST } from "../src/index.mjs";

const ENTRY_PATH = join(dirname(fileURLToPath(import.meta.url)), "..", "src", "index.mjs");

describe("@magpie-deck/plugin-example-sandbox", () => {
  it("enforces child-process RPC permissions, <=64KB UI panel cap, and isolates plugin crashes without affecting host", async () => {
    const postedSnapshots = [];
    const host = createPluginHost({
      locale: "zh",
      strictPermissions: true,
      rpcHandlers: {
        "sessions.list": () => [
          { id: "s1", client: "claude", phase: "running", hostLabel: "Dev-PC", projectPath: "E:/secret" },
        ],
        "ui.postPanelSnapshot": (snap) => {
          postedSnapshots.push(snap);
          return { ok: true };
        },
      },
    });

    try {
      host.register(MANIFEST, ENTRY_PATH);
      assert.equal(host.getPluginState(MANIFEST.id).state, "registered");

      await host.triggerEvent("onView:community-demo");
      assert.equal(host.getPluginState(MANIFEST.id).state, "active");

      const panel = await host.callPlugin(MANIFEST.id, "renderPanel");
      assert.equal(panel.count, 1);
      assert.equal(panel.sessions[0].projectPath, undefined);
      assert.equal(postedSnapshots.length, 1);

      await assert.rejects(
        () => host.callPlugin(MANIFEST.id, "attemptUnauthorizedApprove"),
        /denied/i,
      );

      await assert.rejects(
        () => host.callPlugin(MANIFEST.id, "attemptOversizedPanel"),
        /exceeds/i,
      );

      // Intentional child crash -> host stays healthy and marks plugin crashed
      await host.callPlugin(MANIFEST.id, "crashNow");
      const deadline = Date.now() + 3000;
      while (Date.now() < deadline && host.getPluginState(MANIFEST.id).state !== "crashed") {
        await new Promise((r) => setTimeout(r, 25));
      }
      assert.equal(host.getPluginState(MANIFEST.id).state, "crashed");
    } finally {
      await host.shutdown();
    }
  });
});
