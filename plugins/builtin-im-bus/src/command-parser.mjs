/**
 * @fileoverview Minimalist IM command parser for Magpie Deck (`/stat`, `/quota`, `/list`, `#1`, `#1n`, `@1 <text>`, `/bind`, `#投喂`, `#加油`).
 */

export function parseImCommand(rawText) {
  const text = String(rawText ?? "").trim();
  if (!text) {
    return { type: "unknown", intent: "query", raw: text };
  }

  const bindMatch = /^\/bind\s+(\d{6})$/i.exec(text);
  if (bindMatch) {
    return { type: "bind", intent: "bind", code: bindMatch[1], raw: text };
  }

  if (/^\/stat\b/i.test(text)) {
    return { type: "stat", intent: "query", raw: text };
  }
  if (/^\/quota\b/i.test(text)) {
    return { type: "quota", intent: "query", raw: text };
  }
  if (/^\/list\b/i.test(text)) {
    return { type: "list", intent: "query", raw: text };
  }

  const denyMatch = /^#(\d+)n$/i.exec(text);
  if (denyMatch) {
    return {
      type: "decide",
      intent: "decide",
      index: Number(denyMatch[1]),
      action: "deny",
      raw: text,
    };
  }

  const allowMatch = /^#(\d+)$/.exec(text);
  if (allowMatch) {
    return {
      type: "decide",
      intent: "decide",
      index: Number(allowMatch[1]),
      action: "allow-once",
      raw: text,
    };
  }

  const sendMatch = /^@(\d+)\s+([\s\S]+)$/.exec(text);
  if (sendMatch) {
    return {
      type: "send",
      intent: "control",
      index: Number(sendMatch[1]),
      message: sendMatch[2].trim(),
      raw: text,
    };
  }

  if (text === "#投喂" || text === "#加油" || /^#(?:feed|cheer)\b/i.test(text)) {
    const cue = text === "#投喂" || /^#feed\b/i.test(text) ? "feed" : "cheer";
    return {
      type: "pet-danmaku",
      intent: "pet",
      cue,
      raw: text,
    };
  }

  return { type: "unknown", intent: "query", raw: text };
}
