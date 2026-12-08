/**
 * @fileoverview Official WeCom / WeChat Customer Service webhook adapter.
 */

import { createHash } from "node:crypto";
import { formatImApprovalCard } from "@magpie-deck/i18n";

export function verifyWeComSignature({ token, timestamp, nonce, encrypt = "", signature }) {
  const sorted = [String(token ?? ""), String(timestamp ?? ""), String(nonce ?? ""), String(encrypt ?? "")].sort().join("");
  const digest = createHash("sha1").update(sorted, "utf8").digest("hex");
  return digest === String(signature ?? "").toLowerCase();
}

export function normalizeWeComInbound(payload = {}) {
  return {
    channel: payload.kfMode ? "wechat-kf" : "wecom",
    externalUid: String(payload.FromUserName ?? payload.external_userid ?? "").trim(),
    displayName: String(payload.senderName ?? payload.FromUserName ?? "WeChat User").trim(),
    isGroup: Boolean(payload.ChatId || payload.isGroup),
    text: String(payload.Content ?? payload.text ?? "").trim(),
  };
}

export function buildWeComApprovalCard(ask, { index = 1, locale = "zh" } = {}) {
  const card = formatImApprovalCard(locale, ask);
  return {
    channel: "wecom",
    msgtype: "template_card",
    template_card: {
      card_type: "button_interaction",
      main_title: { title: `#${index} ${card.title}`, desc: card.riskBadge },
      sub_title_text: card.summary,
      button_list: card.quickAllowDisabled
        ? [{ text: card.warning || "Verify on PC/Phone", type: 0, key: `open_${ask.askId}` }, { text: `#${index}n Deny`, type: 2, key: `deny_${ask.askId}` }]
        : [{ text: `#${index} Allow`, type: 1, key: `allow_${ask.askId}` }, { text: `#${index}n Deny`, type: 2, key: `deny_${ask.askId}` }],
    },
    card,
  };
}
