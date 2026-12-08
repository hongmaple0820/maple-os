/**
 * @fileoverview Bilibili DM (whitelisted owner) + Live Danmaku (sanitized pet animation ONLY) adapters.
 */

export function normalizeBilibiliDmInbound(payload = {}) {
  return {
    channel: "bilibili-dm",
    externalUid: String(payload.sender_uid ?? payload.uid ?? "").trim(),
    displayName: String(payload.uname ?? payload.sender_uid ?? "BiliUser").trim(),
    isGroup: false,
    text: String(payload.content ?? payload.text ?? "").trim(),
  };
}

function maskViewerAlias(rawName) {
  const s = String(rawName ?? "B站观众").trim();
  if (s.length <= 1) return "*";
  return `${s[0]}***`;
}

/**
 * Normalize Bilibili live danmaku into a strictly sanitized pet-animation-only event.
 * Never carries project paths, credentials, or approval/control capabilities.
 */
export function normalizeBilibiliDanmaku(payload = {}) {
  return {
    channel: "bilibili-danmaku",
    externalUid: String(payload.uid ?? "viewer").trim(),
    displayName: maskViewerAlias(payload.uname),
    isGroup: true,
    text: String(payload.msg ?? payload.text ?? "").trim(),
  };
}
