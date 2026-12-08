/**
 * @fileoverview Official QQ Bot API adapter (Markdown native interactive buttons + DM/group distinction).
 */

import { formatImApprovalCard } from "@magpie-deck/i18n";

export function normalizeQqOfficialInbound(payload = {}) {
  const isGroup = Boolean(payload.group_openid || payload.channel_id || payload.isGroup);
  return {
    channel: "qq-official",
    externalUid: String(payload.author?.user_openid ?? payload.author?.id ?? payload.userId ?? "").trim(),
    displayName: String(payload.author?.username ?? payload.displayName ?? "QQ User").trim(),
    isGroup,
    text: String(payload.content ?? payload.text ?? "").trim(),
  };
}

export function buildQqOfficialMarkdownCard(ask, { index = 1, locale = "zh" } = {}) {
  const card = formatImApprovalCard(locale, ask);
  const buttons = card.quickAllowDisabled
    ? [{ label: `#${index}n 拒绝`, actionData: `#${index}n`, style: 0 }]
    : [{ label: `#${index} 批准`, actionData: `#${index}`, style: 1 }, { label: `#${index}n 拒绝`, actionData: `#${index}n`, style: 0 }];
  return {
    channel: "qq-official",
    msg_type: 2,
    markdown: { content: `**#${index} ${card.title}**\n\n${card.markdown}` },
    keyboard: { content: { rows: [{ buttons }] } },
    card,
  };
}
