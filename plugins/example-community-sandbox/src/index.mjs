/**
 * @fileoverview Reference `community-sandbox` plugin demonstrating strict child-process isolation,
 * read-only sessions access, <=64KB `ui:panel-slot` snapshot rendering, and host crash immunity.
 */

import { definePlugin } from "@magpie-deck/plugin-sdk";

export const MANIFEST = Object.freeze({
  id: "@community/example-sandbox",
  name: Object.freeze({
    en: "Community Sandbox Demo",
    zh: "社区沙箱插件示例",
  }),
  version: "0.1.0",
  main: "./src/index.mjs",
  tier: "community-sandbox",
  activationEvents: Object.freeze(["onView:community-demo"]),
  permissions: Object.freeze(["sessions:read", "ui:panel-slot"]),
  allowedHosts: Object.freeze([]),
});

export default definePlugin(MANIFEST, {
  activate(ctx) {
    ctx.log.info("community-sandbox demo activated");
    return {
      commands: {
        async renderPanel() {
          const res = await ctx.sessions.list();
          const sessions = Array.isArray(res) ? res : (res?.sessions ?? []);
          const sanitized = sessions.map((s) => ({
            id: s.id,
            client: s.client,
            phase: s.phase,
            hostLabel: s.hostLabel,
          }));
          const snapshot = {
            title: ctx.i18n.t("app.name"),
            count: sanitized.length,
            sessions: sanitized,
          };
          await ctx.ui.postPanelSnapshot(snapshot);
          return snapshot;
        },

        async attemptUnauthorizedApprove(args = {}) {
          return ctx.approvals.decide({
            askId: args.askId ?? "ask_1",
            fenceToken: args.fenceToken ?? 1,
            action: "allow-once",
          });
        },

        async attemptOversizedPanel() {
          return ctx.ui.postPanelSnapshot({ blob: "x".repeat(70_000) });
        },

        async crashNow() {
          setTimeout(() => {
            process.exit(1);
          }, 15);
          return { schedulingCrash: true };
        },
      },
    };
  },
});
