/**
 * @fileoverview 3D Interactive Thermal Handover Receipt 2.0 for Magpie Deck.
 * Zero dependencies; dt-adaptive 3-segment spring physics, pointer drag/flick inertia,
 * thermal/cyber theme toggle, in-place DOM updates without interrupting active drag,
 * 2x Canvas PNG export, print, and Away Mode handover highlights.
 */

import { tClient } from "./i18n-client.mjs";
import { maskCost, maskPath } from "./privacy.mjs";

const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

function shortNum(n) {
  const num = Number(n ?? 0);
  if (!Number.isFinite(num)) return "0";
  if (num >= 1_000_000) return `${(num / 1_000_000).toFixed(2)}M`;
  if (num >= 1_000) return `${(num / 1_000).toFixed(1)}K`;
  return String(Math.round(num));
}

function fmtPct(rate) {
  if (typeof rate !== "number" || !Number.isFinite(rate)) return "--";
  return `${Math.round(rate * 100)}%`;
}

function fmtMoney(costUsd, currency = "USD", privacyMode = false) {
  if (privacyMode) return maskCost(costUsd);
  if (typeof costUsd === "string") return costUsd;
  if (typeof costUsd !== "number" || !Number.isFinite(costUsd)) return "N/A";
  const symbol = currency === "CNY" ? "¥" : "$";
  const rate = currency === "CNY" ? 7.2 : 1;
  return `${symbol}${(costUsd * rate).toFixed(2)}`;
}

function fmtDuration(ms, locale = "en") {
  const mins = Math.max(0, Math.round(Number(ms ?? 0) / 60_000));
  if (mins < 60) return locale === "zh" ? `${mins} 分钟` : `${mins}m`;
  const hrs = Math.floor(mins / 60);
  const rem = mins % 60;
  return locale === "zh" ? `${hrs}小时${rem}分` : `${hrs}h ${rem}m`;
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

function svgEl(tag, attrs = {}) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attrs)) {
    node.setAttribute(k, String(v));
  }
  return node;
}

/**
 * Normalize an Away Handover Receipt (`magpie-deck.handover-receipt.v2`) into
 * a deterministic 3D receipt render model (works in Node tests and Browser DOM).
 */
export function buildHandoverReceiptModel(
  receipt = {},
  { locale = "en", theme = "thermal", currency = "USD", privacyMode } = {},
) {
  const normLocale = locale === "zh" ? "zh" : "en";
  const masked = Boolean(privacyMode ?? receipt?.privacyMode);
  const sessions = receipt?.sessions ?? {};
  const approvals = receipt?.approvals ?? {};
  const usage = receipt?.usage ?? {};
  const quotas = receipt?.quotas ?? {};

  const orderNo = String(receipt?.orderNo || `MD-${Date.now().toString(36).toUpperCase().slice(-6)}`);
  const stamp = String(receipt?.stamp || "ALL CLEAR");
  const generatedAt = Number(receipt?.generatedAt ?? Date.now());
  const durationMs = Number(receipt?.durationMs ?? 0);
  const printedAt = new Date(generatedAt).toLocaleString(
    normLocale === "zh" ? "zh-CN" : "en-US",
    { hour12: false },
  );

  const reviewItems = Array.isArray(sessions.reviewItems)
    ? sessions.reviewItems.slice(0, 6).map((item) => ({
        sessionId: item.sessionId,
        client: item.client || "agent",
        hostLabel: item.hostLabel || "local",
        phase: item.phase || "unknown",
        title: item.title || item.sessionId,
        projectPath: masked ? maskPath(item.projectPath) : (item.projectPath || ""),
        reason: item.reason || "verify",
      }))
    : [];

  const pendingItems = Array.isArray(approvals.items)
    ? approvals.items.slice(0, 6).map((a) => ({
        askId: a.askId,
        toolName: a.toolName || "tool",
        riskLevel: a.riskLevel || "medium",
        summary: a.summary || a.toolName || "",
      }))
    : [];

  const totalTokens = Number(usage.totalTokens ?? 0);
  const costText = fmtMoney(usage.costUsd, currency, masked);

  return {
    schema: receipt?.schema || "magpie-deck.handover-receipt.v2",
    locale: normLocale,
    theme: theme === "cyber" ? "cyber" : "thermal",
    currency,
    privacyMode: masked,
    orderNo,
    stamp,
    printedAt,
    awayWindow: fmtDuration(durationMs, normLocale),
    sessions: {
      total: Number(sessions.total ?? 0),
      running: Number(sessions.running ?? 0),
      waiting: Number(sessions.waiting ?? 0),
      idle: Number(sessions.idle ?? 0),
      unknown: Number(sessions.unknown ?? 0),
      reviewItems,
    },
    approvals: {
      pendingCount: Number(approvals.pendingCount ?? 0),
      resolvedCount: Number(approvals.resolvedCount ?? 0),
      highRiskPendingCount: Number(approvals.highRiskPendingCount ?? 0),
      items: pendingItems,
    },
    usage: {
      tokensIn: Number(usage.tokensIn ?? 0),
      tokensOut: Number(usage.tokensOut ?? 0),
      cacheRead: Number(usage.cacheRead ?? 0),
      totalTokens,
      cacheHitRate: usage.cacheHitRate ?? null,
      costText,
      costQuality: usage.costQuality || "unknown",
    },
    quotas: {
      lowestRemainingPct: quotas.lowestRemainingPct ?? null,
      rateLimitedCount: Number(quotas.rateLimitedCount ?? 0),
    },
  };
}

function buildBarcodeSvg(seed, isCyber = false) {
  const svg = svgEl("svg", {
    class: "rc-barcode",
    viewBox: "0 0 220 32",
    "aria-hidden": "true",
  });
  const fill = isCyber ? "#cbd5e1" : "#1b1f27";
  let x = 6;
  const safeSeed = seed || "MAGPIEDECK";
  for (let i = 0; i < 42 && x < 214; i++) {
    const code = safeSeed.charCodeAt(i % safeSeed.length) + i * 17;
    const w = (code % 3) + 1;
    if (i % 2 === 0) {
      svg.append(svgEl("rect", { x, y: 2, width: w, height: 24, fill }));
    }
    x += w + ((code % 2) + 1.5);
  }
  return svg;
}

/**
 * Render a 2x high-DPI thermal/cyber handover receipt PNG onto an HTML5 canvas.
 */
export function renderReceiptCanvas(model, doc = globalThis.document) {
  const isCyber = model.theme === "cyber";
  const loc = model.locale;
  const scale = 2;
  const W = 368;
  const lineH = 19;
  const rows = [];

  rows.push({ kind: "title", text: "MAGPIE DECK · AWAY HANDOVER" });
  rows.push({ kind: "sub", text: `${model.printedAt}  #${model.orderNo}` });
  rows.push({ kind: "sub", text: `WINDOW ${model.awayWindow} · ${model.privacyMode ? "PRIVACY ON" : "LOCAL"}` });
  rows.push({ kind: "dash" });

  rows.push({ kind: "sec", left: tClient(loc, "receipt.sessionsSec"), right: "COUNT" });
  rows.push({
    kind: "kv",
    left: tClient(loc, "receipt.totalSessions"),
    right: `${model.sessions.total} / ${model.sessions.running} run`,
  });
  rows.push({
    kind: "kv",
    left: tClient(loc, "receipt.waitingSessions"),
    right: `${model.sessions.waiting} wait · ${model.sessions.unknown} unk`,
  });
  rows.push({ kind: "dash" });

  rows.push({ kind: "sec", left: tClient(loc, "receipt.approvalsSec"), right: "FENCE" });
  rows.push({
    kind: "kv",
    left: tClient(loc, "receipt.pendingResolved"),
    right: `${model.approvals.pendingCount} / ${model.approvals.resolvedCount}`,
  });
  if (model.approvals.highRiskPendingCount > 0) {
    rows.push({
      kind: "warn",
      left: tClient(loc, "receipt.highRisk"),
      right: String(model.approvals.highRiskPendingCount),
    });
  }
  for (const item of model.approvals.items.slice(0, 3)) {
    rows.push({
      kind: "kv",
      left: `[${String(item.riskLevel).toUpperCase()}] ${item.toolName}`,
      right: item.askId.slice(0, 12),
    });
  }
  rows.push({ kind: "dash" });

  rows.push({ kind: "sec", left: tClient(loc, "receipt.usageSec"), right: "TOKENS" });
  rows.push({
    kind: "kv",
    left: tClient(loc, "receipt.tokensInOut"),
    right: `${shortNum(model.usage.tokensIn)} / ${shortNum(model.usage.tokensOut)}`,
  });
  rows.push({
    kind: "kv",
    left: tClient(loc, "receipt.cacheHit"),
    right: `${shortNum(model.usage.cacheRead)} (${fmtPct(model.usage.cacheHitRate)})`,
  });
  if (model.quotas.lowestRemainingPct !== null) {
    rows.push({
      kind: "kv",
      left: tClient(loc, "receipt.lowestQuota"),
      right: `${model.quotas.lowestRemainingPct}%`,
    });
  }

  if (model.sessions.reviewItems.length > 0) {
    rows.push({ kind: "dash" });
    rows.push({ kind: "sec", left: tClient(loc, "receipt.reviewSec"), right: "PHASE" });
    for (const r of model.sessions.reviewItems.slice(0, 3)) {
      rows.push({
        kind: "kv",
        left: `${r.client}@${r.hostLabel}`,
        right: `${r.phase}:${r.reason}`,
      });
    }
  }

  rows.push({ kind: "double" });
  rows.push({
    kind: "total",
    left: "TOTAL HANDOVER",
    right: `${shortNum(model.usage.totalTokens)} · ${model.usage.costText}`,
  });
  rows.push({ kind: "stamp", text: `[ ${model.stamp} ]` });

  const H = 48 + rows.length * lineH + 74;
  const canvas = doc.createElement("canvas");
  canvas.width = W * scale;
  canvas.height = H * scale;
  const ctx = canvas.getContext("2d");
  ctx.scale(scale, scale);

  ctx.fillStyle = isCyber ? "#070b14" : "#0f131b";
  ctx.fillRect(0, 0, W, H);

  const px = 14;
  const py = 14;
  const pw = W - 28;
  const ph = H - 28;
  const tooth = 8;

  ctx.save();
  ctx.shadowColor = "rgba(0,0,0,0.48)";
  ctx.shadowBlur = 18;
  ctx.shadowOffsetY = 8;
  ctx.beginPath();
  ctx.moveTo(px, py + 6);
  for (let x = px; x < px + pw; x += tooth) {
    ctx.lineTo(x + tooth / 2, py);
    ctx.lineTo(Math.min(x + tooth, px + pw), py + 6);
  }
  ctx.lineTo(px + pw, py + ph - 6);
  for (let x = px + pw; x > px; x -= tooth) {
    ctx.lineTo(x - tooth / 2, py + ph);
    ctx.lineTo(Math.max(x - tooth, px), py + ph - 6);
  }
  ctx.closePath();
  ctx.fillStyle = isCyber ? "#111827" : "#faf7f0";
  ctx.fill();
  ctx.restore();

  let y = py + 28;
  const leftX = px + 16;
  const rightX = px + pw - 16;

  for (const r of rows) {
    if (r.kind === "title") {
      ctx.font = "700 13px 'JetBrains Mono', monospace";
      ctx.fillStyle = isCyber ? "#f8fafc" : "#111827";
      ctx.textAlign = "center";
      ctx.fillText(r.text, W / 2, y);
    } else if (r.kind === "sub") {
      ctx.font = "400 10px 'JetBrains Mono', monospace";
      ctx.fillStyle = isCyber ? "#94a3b8" : "#6b7280";
      ctx.textAlign = "center";
      ctx.fillText(r.text, W / 2, y);
    } else if (r.kind === "dash" || r.kind === "double") {
      ctx.strokeStyle = isCyber ? "#334155" : "#cbd5e1";
      ctx.setLineDash(r.kind === "dash" ? [3, 3] : []);
      ctx.lineWidth = r.kind === "double" ? 1.5 : 1;
      ctx.beginPath();
      ctx.moveTo(leftX, y - 4);
      ctx.lineTo(rightX, y - 4);
      ctx.stroke();
      ctx.setLineDash([]);
    } else if (r.kind === "sec") {
      ctx.font = "700 10px 'JetBrains Mono', monospace";
      ctx.fillStyle = isCyber ? "#38bdf8" : "#475569";
      ctx.textAlign = "left";
      ctx.fillText(r.left, leftX, y);
      ctx.textAlign = "right";
      ctx.fillText(r.right, rightX, y);
    } else if (r.kind === "kv" || r.kind === "warn") {
      ctx.font = "500 11px 'JetBrains Mono', monospace";
      ctx.fillStyle = r.kind === "warn" ? "#f43f5e" : isCyber ? "#e2e8f0" : "#1f2937";
      ctx.textAlign = "left";
      ctx.fillText(String(r.left).slice(0, 26), leftX, y);
      ctx.textAlign = "right";
      ctx.fillText(String(r.right), rightX, y);
    } else if (r.kind === "total") {
      ctx.font = "800 12px 'JetBrains Mono', monospace";
      ctx.fillStyle = isCyber ? "#ffffff" : "#0f172a";
      ctx.textAlign = "left";
      ctx.fillText(r.left, leftX, y + 2);
      ctx.textAlign = "right";
      ctx.fillText(r.right, rightX, y + 2);
    } else if (r.kind === "stamp") {
      ctx.font = "700 10.5px 'JetBrains Mono', monospace";
      ctx.fillStyle = isCyber ? "#818cf8" : "#4f46e5";
      ctx.textAlign = "center";
      ctx.fillText(r.text, W / 2, y + 4);
    }
    y += lineH;
  }

  let bx = leftX + 24;
  for (let i = 0; i < 40 && bx < rightX - 24; i++) {
    const code = model.orderNo.charCodeAt(i % model.orderNo.length) + i * 17;
    const bw = (code % 3) + 1;
    if (i % 2 === 0) {
      ctx.fillStyle = isCyber ? "#e2e8f0" : "#111827";
      ctx.fillRect(bx, y + 2, bw, 24);
    }
    bx += bw + ((code % 2) + 1.8);
  }
  ctx.font = "400 9.5px 'JetBrains Mono', monospace";
  ctx.fillStyle = isCyber ? "#94a3b8" : "#64748b";
  ctx.textAlign = "center";
  ctx.fillText("MAGPIE DECK · ZERO-TRUST HANDOVER", W / 2, y + 40);

  return canvas;
}

function populateSegments(segTop, segMid, segBot, model) {
  const loc = model.locale;
  const isCyber = model.theme === "cyber";

  // Top segment: Header & Sessions summary
  const cTop = el("div", "rc-content");
  cTop.append(
    el("div", "rc-brand", "MAGPIE DECK · HANDOVER 2.0"),
    el("div", "rc-meta", `${model.printedAt} · #${model.orderNo}`),
    el("div", "rc-meta", `${model.awayWindow} · ${model.privacyMode ? "PRIVACY MASKED" : "DIRECT"}`),
    el("div", "rc-dash"),
  );
  const sHead = el("div", "rc-row head");
  sHead.append(el("span", "", tClient(loc, "receipt.sessionsSec")), el("span", "", "SUMMARY"));
  cTop.append(sHead);
  const sRow1 = el("div", "rc-row");
  sRow1.append(
    el("span", "rc-k", tClient(loc, "receipt.totalSessions")),
    el("span", "rc-v", `${model.sessions.total} · ${model.sessions.running} run`),
  );
  const sRow2 = el("div", "rc-row");
  sRow2.append(
    el("span", "rc-k", tClient(loc, "receipt.waitingSessions")),
    el("span", "rc-v", `${model.sessions.waiting} wait · ${model.sessions.unknown} unk`),
  );
  cTop.append(sRow1, sRow2);
  segTop.replaceChildren(cTop);

  // Middle segment: Approvals, Cache & Cost, Review Items
  const cMid = el("div", "rc-content");
  cMid.append(el("div", "rc-dash"));
  const aHead = el("div", "rc-row head");
  aHead.append(el("span", "", tClient(loc, "receipt.approvalsSec")), el("span", "", "FENCE"));
  cMid.append(aHead);
  const aRow = el("div", "rc-row");
  aRow.append(
    el("span", "rc-k", tClient(loc, "receipt.pendingResolved")),
    el("span", "rc-v", `${model.approvals.pendingCount} / ${model.approvals.resolvedCount}`),
  );
  cMid.append(aRow);

  if (model.approvals.highRiskPendingCount > 0) {
    const hRow = el("div", "rc-row warn");
    hRow.append(
      el("span", "rc-k", tClient(loc, "receipt.highRisk")),
      el("span", "rc-v", String(model.approvals.highRiskPendingCount)),
    );
    cMid.append(hRow);
  }

  for (const item of model.approvals.items.slice(0, 3)) {
    const r = el("div", "rc-row");
    r.append(
      el("span", "rc-k", `[${String(item.riskLevel).toUpperCase()}] ${item.toolName}`),
      el("span", "rc-v", item.summary.slice(0, 22)),
    );
    cMid.append(r);
  }

  cMid.append(el("div", "rc-dash"));
  const uHead = el("div", "rc-row head");
  uHead.append(el("span", "", tClient(loc, "receipt.usageSec")), el("span", "", "24H"));
  cMid.append(uHead);
  const uRow1 = el("div", "rc-row");
  uRow1.append(
    el("span", "rc-k", tClient(loc, "receipt.tokensInOut")),
    el("span", "rc-v", `${shortNum(model.usage.tokensIn)} / ${shortNum(model.usage.tokensOut)}`),
  );
  const uRow2 = el("div", "rc-row");
  uRow2.append(
    el("span", "rc-k", tClient(loc, "receipt.cacheHit")),
    el("span", "rc-v", `${shortNum(model.usage.cacheRead)} (${fmtPct(model.usage.cacheHitRate)})`),
  );
  cMid.append(uRow1, uRow2);
  segMid.replaceChildren(cMid);

  // Bottom segment: Review items + Totals + Barcode
  const cBot = el("div", "rc-content");
  cBot.append(el("div", "rc-dash"));
  const rHead = el("div", "rc-row head");
  rHead.append(
    el("span", "", tClient(loc, "receipt.reviewSec")),
    el("span", "", `${model.sessions.reviewItems.length}`),
  );
  cBot.append(rHead);
  if (model.sessions.reviewItems.length === 0) {
    const empty = el("div", "rc-row muted");
    empty.append(el("span", "", tClient(loc, "receipt.noReview")), el("span", "", "OK"));
    cBot.append(empty);
  } else {
    for (const item of model.sessions.reviewItems.slice(0, 3)) {
      const rr = el("div", "rc-row");
      rr.append(
        el("span", "rc-k", `${item.client} · ${item.hostLabel}`),
        el("span", "rc-v", `${item.phase} (${item.projectPath})`),
      );
      cBot.append(rr);
    }
  }

  cBot.append(el("div", "rc-dash"));
  const tot = el("div", "rc-row total");
  tot.append(
    el("span", "", "TOTAL"),
    el("span", "privacy-blur", `${shortNum(model.usage.totalTokens)} · ${model.usage.costText}`),
  );
  cBot.append(tot);
  cBot.append(
    el("div", "rc-stamp", model.stamp),
    buildBarcodeSvg(model.orderNo, isCyber),
    el("div", "rc-foot", tClient(loc, "receipt.footer")),
  );
  segBot.replaceChildren(cBot);
}

/**
 * Mount or update the 3D Interactive Thermal Handover Receipt 2.0 in place
 * without resetting physics state or interrupting active pointer drags.
 */
export function mountOrUpdate3DReceipt(container, props = {}) {
  if (!container) return container;
  const loc = props.locale === "zh" ? "zh" : "en";
  let ctrl = container.__rcCtrl;
  const model = buildHandoverReceiptModel(props.receipt, {
    locale: loc,
    theme: props.theme,
    currency: props.currency,
    privacyMode: props.privacyMode,
  });

  if (!ctrl || !container.contains(ctrl.wrap)) {
    const wrap = el("section", "card receipt-card");
    const head = el("div", "card-head");
    const titleWrap = el("div", "rc-head-left");
    const titleEl = el("h2", "", tClient(loc, "receipt.title"));
    const badgeEl = el("span", "mh-pill live", tClient(loc, "receipt.badge"));
    titleWrap.append(titleEl, badgeEl);

    const ctrls = el("div", "rc-top-ctrls");
    const themeBtn = el("button", "mh-btn xs");
    themeBtn.type = "button";
    ctrls.append(themeBtn);
    head.append(titleWrap, ctrls);
    wrap.append(head);

    const stage = el("div", "rc-stage");
    const slot = el("div", "rc-slot");
    const slotLbl = el("span", "rc-slot-lbl", tClient(loc, "receipt.slotLabel"));
    slot.append(el("span", "rc-slot-led"), slotLbl);
    stage.append(slot);

    const paperWrap = el("div", "rc-paper-wrap");
    const paper = el("div", "rc-paper");
    const sheen = el("div", "rc-sheen");
    const segTop = el("div", "rc-seg rc-seg-top");
    const segMid = el("div", "rc-seg rc-seg-mid");
    const segBot = el("div", "rc-seg rc-seg-bot");
    const bodyTop = el("div", "rc-body");
    const bodyMid = el("div", "rc-body");
    const bodyBot = el("div", "rc-body");
    segBot.append(bodyBot);
    segMid.append(bodyMid, segBot);
    segTop.append(bodyTop, segMid);
    paper.append(sheen, segTop);
    paperWrap.append(paper);
    stage.append(paperWrap);
    wrap.append(stage);

    const acts = el("div", "rc-actions");
    const statusEl = el("span", "rc-status muted");
    const reprintBtn = el("button", "mh-btn ghost xs", tClient(loc, "receipt.reprint"));
    reprintBtn.type = "button";
    const copyBtn = el("button", "mh-btn primary xs", tClient(loc, "receipt.copyPng"));
    copyBtn.type = "button";
    const saveBtn = el("button", "mh-btn xs", tClient(loc, "receipt.savePng"));
    saveBtn.type = "button";
    const printBtn = el("button", "mh-btn xs", tClient(loc, "receipt.print"));
    printBtn.type = "button";

    acts.append(reprintBtn, copyBtn, saveBtn, printBtn);
    wrap.append(acts, statusEl);
    container.replaceChildren(wrap);

    const phys = {
      x: 0, y: 0, rx: 0, ry: 0, rz: 0, bend1: 0, bend2: 0,
      vx: 0, vy: 0, vrx: 0, vry: 0, vrz: 0, vb1: 0, vb2: 0,
      tx: 0, ty: 0, trx: 0, try: 0, trz: 0, tb1: 0, tb2: 0,
      dragging: false,
      startX: 0, startY: 0,
      lastX: 0, lastY: 0, lastMoveT: 0,
      relVx: 0, relVy: 0,
      raf: null,
      lastTs: 0,
    };

    const stepPhysics = (ts) => {
      if (!phys.lastTs) phys.lastTs = ts;
      const dt = Math.min(0.033, Math.max(0.004, (ts - phys.lastTs) / 1000));
      phys.lastTs = ts;
      const f = dt * 60;

      const stiffness = phys.dragging ? 0.36 : 0.14;
      const damping = Math.pow(phys.dragging ? 0.68 : 0.84, f);
      const step = 1 - Math.pow(1 - stiffness, f);

      phys.vx = (phys.vx + (phys.tx - phys.x) * step) * damping;
      phys.vy = (phys.vy + (phys.ty - phys.y) * step) * damping;
      phys.vrx = (phys.vrx + (phys.trx - phys.rx) * step) * damping;
      phys.vry = (phys.vry + (phys.try - phys.ry) * step) * damping;
      phys.vrz = (phys.vrz + (phys.trz - phys.rz) * step) * damping;
      const targetB1 = phys.dragging ? phys.tb1 : clamp(-phys.vy * 0.65 - phys.vrx * 0.35, -18, 18);
      const targetB2 = phys.dragging ? phys.tb2 : clamp(-phys.vy * 0.9 + phys.vx * 0.25, -24, 24);
      phys.vb1 = (phys.vb1 + (targetB1 - phys.bend1) * step) * Math.pow(0.86, f);
      phys.vb2 = (phys.vb2 + (targetB2 - phys.bend2) * step) * Math.pow(0.84, f);

      phys.x += phys.vx * f;
      phys.y += phys.vy * f;
      phys.rx += phys.vrx * f;
      phys.ry += phys.vry * f;
      phys.rz += phys.vrz * f;
      phys.bend1 += phys.vb1 * f;
      phys.bend2 += phys.vb2 * f;

      const stretch = 1 + Math.max(0, phys.y) * 0.0014;
      paper.style.transform = `translate3d(${phys.x.toFixed(2)}px, ${phys.y.toFixed(2)}px, 0) rotateX(${phys.rx.toFixed(2)}deg) rotateY(${phys.ry.toFixed(2)}deg) rotateZ(${phys.rz.toFixed(2)}deg) scaleY(${stretch.toFixed(4)})`;
      segMid.style.transform = `rotateX(${phys.bend1.toFixed(2)}deg) rotateZ(${(phys.vx * 0.14).toFixed(2)}deg)`;
      segBot.style.transform = `rotateX(${phys.bend2.toFixed(2)}deg) rotateZ(${(phys.vx * 0.22).toFixed(2)}deg)`;
      sheen.style.background = `linear-gradient(${120 + phys.ry * 2.5}deg, rgba(255,255,255,${Math.min(0.42, Math.abs(phys.ry) / 36 + 0.06).toFixed(3)}) 0%, transparent 55%)`;

      const energy =
        Math.abs(phys.vx) + Math.abs(phys.vy) + Math.abs(phys.vrx) + Math.abs(phys.vry) + Math.abs(phys.vrz) +
        Math.abs(phys.vb1) + Math.abs(phys.vb2) +
        Math.abs(phys.tx - phys.x) + Math.abs(phys.ty - phys.y) + Math.abs(phys.bend1) + Math.abs(phys.bend2);

      if ((phys.dragging || energy > 0.05) && paper.isConnected) {
        phys.raf = requestAnimationFrame(stepPhysics);
      } else {
        phys.raf = null;
        phys.lastTs = 0;
      }
    };

    const wake = () => {
      if (!phys.raf) {
        phys.lastTs = 0;
        phys.raf = requestAnimationFrame(stepPhysics);
      }
    };

    paper.addEventListener("pointerdown", (ev) => {
      if (ev.button !== 0) return;
      phys.dragging = true;
      phys.startX = ev.clientX;
      phys.startY = ev.clientY;
      phys.lastX = ev.clientX;
      phys.lastY = ev.clientY;
      phys.lastMoveT = performance.now();
      phys.relVx = 0;
      phys.relVy = 0;
      paper.setPointerCapture?.(ev.pointerId);
      paper.classList.add("grabbing");
      wake();
    });

    paper.addEventListener("pointermove", (ev) => {
      const rect = paper.getBoundingClientRect();
      const nx = ((ev.clientX - rect.left) / Math.max(1, rect.width) - 0.5) * 2;
      const ny = ((ev.clientY - rect.top) / Math.max(1, rect.height) - 0.5) * 2;
      if (phys.dragging) {
        const now = performance.now();
        const edt = Math.max(4, now - phys.lastMoveT);
        phys.relVx = clamp(((ev.clientX - phys.lastX) / edt) * 14, -22, 22);
        phys.relVy = clamp(((ev.clientY - phys.lastY) / edt) * 14, -22, 22);
        phys.lastX = ev.clientX;
        phys.lastY = ev.clientY;
        phys.lastMoveT = now;

        const dx = ev.clientX - phys.startX;
        const dy = ev.clientY - phys.startY;
        phys.tx = clamp(dx * 0.56, -78, 78);
        phys.ty = clamp(dy * 0.52, -20, 74);
        phys.try = clamp(dx * 0.24, -26, 26);
        phys.trx = clamp(-dy * 0.16, -20, 20);
        phys.trz = clamp(-dx * 0.11, -15, 15);
        phys.tb1 = clamp(-dy * 0.12 + ny * 6, -16, 16);
        phys.tb2 = clamp(-dy * 0.18 + Math.abs(nx) * 8, -22, 22);
      } else {
        phys.try = nx * 12;
        phys.trx = -ny * 9;
        phys.trz = nx * -1.6;
      }
      wake();
    });

    const release = () => {
      if (phys.dragging) {
        phys.dragging = false;
        paper.classList.remove("grabbing");
        phys.vx += phys.relVx * 0.85;
        phys.vy += phys.relVy * 0.85;
        phys.vb1 += -phys.relVy * 0.65;
        phys.vb2 += -phys.relVy * 1.1;
      }
      phys.tx = 0;
      phys.ty = 0;
      phys.trx = 0;
      phys.try = 0;
      phys.trz = 0;
      phys.tb1 = 0;
      phys.tb2 = 0;
      wake();
    };
    paper.addEventListener("pointerup", release);
    paper.addEventListener("pointercancel", release);
    paper.addEventListener("pointerleave", () => {
      if (!phys.dragging) release();
    });

    reprintBtn.addEventListener("click", () => {
      paper.classList.remove("printing");
      void paper.offsetWidth;
      paper.classList.add("printing");
      phys.vy = 8;
      phys.vrx = -12;
      phys.vb1 = -10;
      phys.vb2 = 14;
      wake();
      statusEl.textContent = tClient(ctrl.model.locale, "receipt.reprinted");
    });

    copyBtn.addEventListener("click", async () => {
      const m = ctrl.model;
      copyBtn.disabled = true;
      try {
        const canvas = renderReceiptCanvas(m);
        const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
        if (blob && navigator.clipboard && typeof ClipboardItem !== "undefined") {
          await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
          statusEl.textContent = tClient(m.locale, "receipt.copied");
        } else {
          throw new Error("clipboard-unavailable");
        }
      } catch {
        const canvas = renderReceiptCanvas(m);
        const a = document.createElement("a");
        a.download = `magpie-handover-${m.orderNo}.png`;
        a.href = canvas.toDataURL("image/png");
        a.click();
        statusEl.textContent = tClient(m.locale, "receipt.saved");
      } finally {
        copyBtn.disabled = false;
      }
    });

    saveBtn.addEventListener("click", () => {
      const m = ctrl.model;
      const canvas = renderReceiptCanvas(m);
      const a = document.createElement("a");
      a.download = `magpie-handover-${m.orderNo}.png`;
      a.href = canvas.toDataURL("image/png");
      a.click();
      statusEl.textContent = tClient(m.locale, "receipt.saved");
    });

    printBtn.addEventListener("click", () => {
      document.body.classList.add("printing-receipt");
      const cleanup = () => document.body.classList.remove("printing-receipt");
      window.addEventListener("afterprint", cleanup, { once: true });
      window.print();
      setTimeout(cleanup, 1500);
    });

    ctrl = {
      wrap,
      titleEl,
      badgeEl,
      slotLbl,
      themeBtn,
      reprintBtn,
      copyBtn,
      saveBtn,
      printBtn,
      paper,
      segTop,
      segMid,
      segBot,
      bodyTop,
      bodyMid,
      bodyBot,
      props,
      model,
    };
    container.__rcCtrl = ctrl;
  }

  ctrl.props = props;
  ctrl.model = model;
  ctrl.paper.classList.toggle("theme-cyber", model.theme === "cyber");
  ctrl.titleEl.textContent = tClient(loc, "receipt.title");
  ctrl.badgeEl.textContent = tClient(loc, "receipt.badge");
  ctrl.slotLbl.textContent = tClient(loc, "receipt.slotLabel");
  ctrl.reprintBtn.textContent = tClient(loc, "receipt.reprint");
  ctrl.copyBtn.textContent = tClient(loc, "receipt.copyPng");
  ctrl.saveBtn.textContent = tClient(loc, "receipt.savePng");
  ctrl.printBtn.textContent = tClient(loc, "receipt.print");
  ctrl.themeBtn.textContent =
    model.theme === "cyber" ? tClient(loc, "receipt.cyber") : tClient(loc, "receipt.thermal");
  ctrl.themeBtn.onclick = () =>
    ctrl.props.onChangeTheme?.(model.theme === "cyber" ? "thermal" : "cyber");

  populateSegments(ctrl.bodyTop, ctrl.bodyMid, ctrl.bodyBot, model);
  return ctrl.wrap;
}
