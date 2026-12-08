/**
 * @fileoverview Optional external WeChat personal gateway bridge (strict process-isolated HTTP/OneBot callback).
 * Never touches official web scraping; requires explicit user risk disclaimer acceptance.
 */

export function normalizeWechatGatewayInbound(payload = {}, { riskDisclaimerAccepted = false } = {}) {
  if (!riskDisclaimerAccepted) {
    const err = new Error("External WeChat gateway bridge requires riskDisclaimerAccepted: true");
    err.code = "GATEWAY_DISCLAIMER_REQUIRED";
    err.statusCode = 403;
    throw err;
  }
  return {
    channel: "wechat-kf",
    externalUid: String(payload.user_id ?? payload.senderId ?? "").trim(),
    displayName: String(payload.nickname ?? payload.senderName ?? "WeChat Bridge User").trim(),
    isGroup: payload.message_type === "group" || Boolean(payload.group_id || payload.isGroup),
    text: String(payload.raw_message ?? payload.message ?? payload.text ?? "").trim(),
  };
}
