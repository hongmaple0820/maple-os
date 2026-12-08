/**
 * @fileoverview Entrypoint & service builder for `@magpie-deck/plugin-im-bus`.
 * Unifies WeCom/WeChat KF, optional gateway bridge, QQ Official/OneBot v11, and Bilibili DM/Danmaku.
 */

import { formatImApprovalCard, t } from "@magpie-deck/i18n";
import { definePlugin } from "@magpie-deck/plugin-sdk";
import { createImBindingStore } from "./auth-bindings.mjs";
import { parseImCommand } from "./command-parser.mjs";
import {
  buildWeComApprovalCard,
  normalizeWeComInbound,
  verifyWeComSignature,
} from "./adapters/wecom-kf.mjs";
import { normalizeWechatGatewayInbound } from "./adapters/wechat-gateway-bridge.mjs";
import { buildQqOfficialMarkdownCard, normalizeQqOfficialInbound } from "./adapters/qq-official.mjs";
import { buildOneBotSendAction, normalizeOneBotV11Inbound } from "./adapters/qq-onebot.mjs";
import { normalizeBilibiliDanmaku, normalizeBilibiliDmInbound } from "./adapters/bilibili.mjs";

export {
  buildOneBotSendAction,
  buildQqOfficialMarkdownCard,
  buildWeComApprovalCard,
  createImBindingStore,
  normalizeBilibiliDanmaku,
  normalizeBilibiliDmInbound,
  normalizeOneBotV11Inbound,
  normalizeQqOfficialInbound,
  normalizeWeComInbound,
  normalizeWechatGatewayInbound,
  parseImCommand,
  verifyWeComSignature,
};

export const MANIFEST = Object.freeze({
  id: "@builtin/im-bus",
  name: Object.freeze({
    en: "Magpie IM Bot Bus",
    zh: "鹊枢 IM 机器人总线",
  }),
  version: "0.1.0",
  main: "./src/index.mjs",
  tier: "builtin-worker",
  activationEvents: Object.freeze(["onImChannelConfigured"]),
  permissions: Object.freeze([
    "sessions:read",
    "sessions:control",
    "approvals:read",
    "approvals:decide",
    "pet:stage-control",
    "network:outbound",
  ]),
  allowedHosts: Object.freeze([
    "qyapi.weixin.qq.com",
    "api.sgroup.qq.com",
    "api.live.bilibili.com",
    "api.vc.bilibili.com",
  ]),
});

/**
 * Normalize raw channel payload or pre-parsed inbound envelope.
 */
export function normalizeChannelPayload(channel, body = {}, opts = {}) {
  if (body?.rawPayload) {
    switch (channel) {
      case "wecom":
      case "wechat-kf":
        return body.gatewayMode
          ? normalizeWechatGatewayInbound(body.rawPayload, { riskDisclaimerAccepted: Boolean(opts.riskDisclaimerAccepted ?? body.riskDisclaimerAccepted) })
          : normalizeWeComInbound({ ...body.rawPayload, kfMode: channel === "wechat-kf" });
      case "qq-official":
        return normalizeQqOfficialInbound(body.rawPayload);
      case "qq-onebot":
        return normalizeOneBotV11Inbound(body.rawPayload);
      case "bilibili-dm":
        return normalizeBilibiliDmInbound(body.rawPayload);
      case "bilibili-danmaku":
        return normalizeBilibiliDanmaku(body.rawPayload);
      default:
        break;
    }
  }

  return {
    channel,
    externalUid: String(body?.externalUid ?? body?.uid ?? "").trim(),
    displayName: String(body?.displayName ?? body?.senderAlias ?? body?.externalUid ?? "User").trim(),
    isGroup: Boolean(body?.isGroup),
    text: String(body?.text ?? "").trim(),
  };
}

/**
 * Create the IM Bot Bus service backed by SQLite `im_bindings`, TruthEngine, ApprovalGate, and McpRouter.
 */
export function createImBusService({
  storage,
  truthEngine,
  approvalGate,
  mcpRouter = null,
  broadcastEvent = () => {},
  onApprovalResolved = null,
  locale: defaultLocale = "zh",
}) {
  const bindings = createImBindingStore({ storage });

  function getOrderedSessions() {
    return truthEngine.listSessions().slice().sort((a, b) => (b.updatedAt ?? 0) - (a.updatedAt ?? 0));
  }

  function getOrderedPendingAsks() {
    return approvalGate.listAsks({ status: "pending" });
  }

  function buildCardForChannel(channel, ask, opts) {
    if (channel === "qq-official") return buildQqOfficialMarkdownCard(ask, opts);
    if (channel === "wecom" || channel === "wechat-kf") return buildWeComApprovalCard(ask, opts);
    return formatImApprovalCard(opts.locale ?? defaultLocale, ask);
  }

  async function handleInbound(channel, body = {}, opts = {}) {
    const reqLocale = opts.locale ?? body?.locale ?? defaultLocale;
    let normalized;
    try {
      normalized = normalizeChannelPayload(channel, body, {
        riskDisclaimerAccepted: opts.riskDisclaimerAccepted ?? body?.riskDisclaimerAccepted,
      });
    } catch (err) {
      return {
        ok: false,
        status: err?.statusCode ?? 400,
        code: err?.code ?? "IM_NORMALIZE_ERROR",
        error: err?.message || String(err),
      };
    }

    const cmd = parseImCommand(normalized.text);
    const auth = bindings.authorizeInbound({
      channel: normalized.channel,
      externalUid: normalized.externalUid,
      isGroup: normalized.isGroup,
      intent: cmd.intent,
    });
    if (!auth.ok) {
      return auth;
    }

    if (cmd.type === "bind") {
      return bindings.redeemBindCode({
        code: cmd.code,
        channel: normalized.channel,
        externalUid: normalized.externalUid,
        displayName: normalized.displayName,
        isGroup: normalized.isGroup,
      });
    }

    if (cmd.type === "pet-danmaku") {
      const cueEvent = {
        channel: "bilibili-danmaku",
        cue: cmd.cue,
        senderAlias: normalized.displayName,
        sanitized: true,
        at: Date.now(),
      };
      broadcastEvent("pet.danmaku", cueEvent);
      return {
        ok: true,
        status: 200,
        type: "pet-danmaku",
        ...cueEvent,
      };
    }

    if (cmd.type === "stat") {
      const sessions = getOrderedSessions();
      const pending = getOrderedPendingAsks();
      const running = sessions.filter((s) => s.phase === "running").length;
      const waiting = sessions.filter((s) => s.phase === "waiting").length;
      const reply = `${t(reqLocale, "app.name")} · running=${running}, waiting=${waiting}, pendingAsks=${pending.length}`;
      return {
        ok: true,
        status: 200,
        type: "stat",
        stats: { total: sessions.length, running, waiting, pendingAsks: pending.length },
        reply,
      };
    }

    if (cmd.type === "quota") {
      const quotas = mcpRouter ? await mcpRouter.invoke("list_quotas", {}) : { clients: [], providers: [] };
      const all = [...(quotas.clients ?? []), ...(quotas.providers ?? [])];
      const summaryLines = all.length > 0
        ? all.map((q) => `${q.name ?? q.provider ?? "quota"}: ${q.remainingPct ?? "--"}%`)
        : ["No quota data"];
      return {
        ok: true,
        status: 200,
        type: "quota",
        quotas: all,
        reply: summaryLines.join("\n"),
      };
    }

    if (cmd.type === "list") {
      const sessions = getOrderedSessions();
      const lines = sessions.map(
        (s, idx) => `${idx + 1}. [${s.phase}] ${s.client} (${s.hostLabel}) — ${s.title}`,
      );
      return {
        ok: true,
        status: 200,
        type: "list",
        sessions: sessions.map((s, idx) => ({
          index: idx + 1,
          id: s.id,
          client: s.client,
          hostLabel: s.hostLabel,
          phase: s.phase,
          title: s.title,
        })),
        reply: lines.length > 0 ? lines.join("\n") : t(reqLocale, "hud.waiting"),
      };
    }

    if (cmd.type === "decide") {
      const pending = getOrderedPendingAsks();
      const target = pending[cmd.index - 1];
      if (!target) {
        return {
          ok: false,
          status: 404,
          code: "ASK_NOT_FOUND",
          error: `Pending approval #${cmd.index} not found`,
        };
      }
      const res = approvalGate.decideAsk({
        askId: target.askId,
        fenceToken: target.fenceToken,
        action: cmd.action,
        bySurface: normalized.channel,
        actorId: normalized.externalUid,
      });
      if (res.ok && typeof onApprovalResolved === "function") {
        await onApprovalResolved(target, res);
      }
      return {
        ...res,
        type: "decide",
        askId: target.askId,
        index: cmd.index,
      };
    }

    if (cmd.type === "send") {
      const sessions = getOrderedSessions();
      const targetSess = sessions[cmd.index - 1];
      if (!targetSess) {
        return {
          ok: false,
          status: 404,
          code: "SESSION_NOT_FOUND",
          error: `Session #${cmd.index} not found`,
        };
      }
      if (!mcpRouter) {
        return { ok: false, status: 500, code: "MCP_ROUTER_UNAVAILABLE", error: "MCP router unavailable" };
      }
      const sent = await mcpRouter.invoke("send_message", {
        to: targetSess.id,
        text: cmd.message,
      });
      return {
        ok: true,
        status: 200,
        type: "send",
        targetSessionId: targetSess.id,
        sent,
      };
    }

    return {
      ok: true,
      status: 200,
      type: "help",
      reply: "Commands: /stat | /quota | /list | #1 | #1n | @1 <msg>",
    };
  }

  return Object.freeze({
    bindings,
    issueBindCode: bindings.issueBindCode,
    listBindings: bindings.listBindings,
    removeBinding: bindings.removeBinding,
    buildCardForChannel,
    handleInbound,
  });
}

export default definePlugin(MANIFEST, {
  activate(ctx) {
    ctx.log.info("im-bus plugin active");
    return {
      commands: {
        parseCommand: (args) => parseImCommand(args?.text ?? args),
        formatCard: (args) => formatImApprovalCard(args?.locale ?? "zh", args?.ask ?? {}),
      },
    };
  },
});
