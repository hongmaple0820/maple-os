/**
 * @fileoverview OneBot v11 WebSocket/HTTP adapter (NapCatQQ / Lagrange.Core compatible).
 */

export function normalizeOneBotV11Inbound(event = {}) {
  const isGroup = event.message_type === "group" || Boolean(event.group_id);
  const uid = event.user_id !== undefined ? String(event.user_id) : "";
  const raw = typeof event.raw_message === "string" ? event.raw_message : String(event.message ?? "");
  return {
    channel: "qq-onebot",
    externalUid: uid.trim(),
    displayName: String(event.sender?.card || event.sender?.nickname || `QQ-${uid}`).trim(),
    isGroup,
    text: raw.trim(),
  };
}

export function buildOneBotSendAction({ isGroup = false, targetId, text }) {
  return {
    action: isGroup ? "send_group_msg" : "send_private_msg",
    params: isGroup ? { group_id: targetId, message: text } : { user_id: targetId, message: text },
  };
}
