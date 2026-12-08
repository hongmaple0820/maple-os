/**
 * @fileoverview HUD 4-mode renderer (`bar`, `notch`, `orb` dual half-rings SVG, `dock` vertical side bar)
 * with en/zh i18n, dark/light theme, privacyMode masking, and Alt+1..9 quick approval cards.
 */

import { tClient } from "./shared/i18n-client.mjs";
import { applyPrivacyMask } from "./shared/privacy.mjs";

export const HUD_MODES = Object.freeze(["bar", "notch", "orb", "dock"]);

export function buildOrbSvgMarkup({
  quotaPct = 100,
  running = 0,
  waiting = 0,
  total = 0,
} = {}) {
  const safeQuota =
    typeof quotaPct === "number" && Number.isFinite(quotaPct)
      ? Math.max(0, Math.min(100, quotaPct))
      : 100;
  const activeRatio = total > 0 ? Math.min(1, (running + waiting) / Math.max(1, total)) : 0;

  // Half-ring circumference for r=26 is pi * 26 ~= 81.68
  const halfCirc = Math.PI * 26;
  const leftFill = (safeQuota / 100) * halfCirc;
  const rightFill = activeRatio * halfCirc;
  const leftColor = safeQuota <= 15 ? "#f43f5e" : safeQuota <= 35 ? "#f59e0b" : "#22d3ee";
  const rightColor = waiting > 0 ? "#f59e0b" : running > 0 ? "#10b981" : "#64748b";

  return `<svg class="hud-orb-svg" viewBox="0 0 68 68" width="68" height="68" aria-hidden="true">
    <circle cx="34" cy="34" r="26" fill="none" stroke="rgba(148,163,184,0.22)" stroke-width="5"/>
    <path d="M 34 60 A 26 26 0 0 1 34 8" fill="none" stroke="${leftColor}" stroke-width="5" stroke-linecap="round"
      stroke-dasharray="${leftFill.toFixed(1)} ${halfCirc.toFixed(1)}"/>
    <path d="M 34 8 A 26 26 0 0 1 34 60" fill="none" stroke="${rightColor}" stroke-width="5" stroke-linecap="round"
      stroke-dasharray="${rightFill.toFixed(1)} ${halfCirc.toFixed(1)}"/>
    <circle cx="34" cy="34" r="18" fill="rgba(15,23,42,0.88)"/>
    <text x="34" y="32" text-anchor="middle" fill="#f8fafc" font-size="11" font-weight="700">${running}/${waiting}</text>
    <text x="34" y="44" text-anchor="middle" fill="#94a3b8" font-size="8.5">${Math.round(safeQuota)}%</text>
  </svg>`;
}

export function buildHudViewModel(rawSnapshot = {}, { locale, privacyMode } = {}) {
  const effectivePrivacy = Boolean(privacyMode ?? rawSnapshot?.privacyMode);
  const snap = effectivePrivacy
    ? applyPrivacyMask(rawSnapshot, true)
    : rawSnapshot;
  const loc = locale === "zh" || snap?.locale === "zh" ? "zh" : "en";
  const mode = HUD_MODES.includes(snap?.hudMode) ? snap.hudMode : "bar";
  const counts = snap?.counts ?? {
    total: 0,
    running: 0,
    waiting: 0,
    idle: 0,
    pendingApprovals: 0,
  };
  const asks = Array.isArray(snap?.asks) ? snap.asks.slice(0, 9) : [];
  const lowestQuota =
    typeof snap?.lowestQuotaRemainingPct === "number"
      ? snap.lowestQuotaRemainingPct
      : null;

  return {
    locale: loc,
    mode,
    privacyMode: effectivePrivacy,
    focusShieldActive: Boolean(snap?.focusShield?.active),
    attentionLevel: snap?.attentionLevel ?? "L0-ambient",
    counts,
    lowestQuota,
    asks: asks.map((ask, idx) => ({
      ...ask,
      slot: idx + 1,
      slotBadge: `${tClient(loc, "approvals.slotPrefix")}${idx + 1}`,
    })),
    sessions: Array.isArray(snap?.sessions) ? snap.sessions : [],
  };
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

export function renderHudWidget(
  container,
  snapshot,
  {
    locale,
    privacyMode,
    readOnly = false,
    onDecideApproval,
    onModeChange,
    onPatPip,
  } = {},
) {
  if (!container) return null;
  const vm = buildHudViewModel(snapshot, { locale, privacyMode });
  const loc = vm.locale;

  const root = el("div", `hud-shell hud-mode-${vm.mode}`);
  root.dataset.hudMode = vm.mode;
  root.dataset.attention = vm.attentionLevel;
  root.dataset.privacy = vm.privacyMode ? "1" : "0";

  const pill = el("div", "hud-surface");

  if (vm.mode === "orb") {
    const orbBtn = el("button", "hud-orb-btn");
    orbBtn.type = "button";
    orbBtn.title = tClient(loc, "controls.patPip");
    orbBtn.innerHTML = buildOrbSvgMarkup({
      quotaPct: vm.lowestQuota ?? 100,
      running: vm.counts.running,
      waiting: vm.counts.waiting,
      total: vm.counts.total,
    });
    orbBtn.addEventListener("click", () => onPatPip?.("pip"));
    pill.append(orbBtn);
  } else {
    const brand = el("button", "hud-brand", "🐦");
    brand.type = "button";
    brand.title = tClient(loc, "controls.patPip");
    brand.addEventListener("click", () => onPatPip?.("pip"));

    const stats = el("div", "hud-stats");
    const runChip = el(
      "span",
      "hud-chip run",
      `${tClient(loc, "phases.running")} ${vm.counts.running}`,
    );
    const waitChip = el(
      "span",
      `hud-chip ${vm.counts.waiting > 0 ? "wait" : "muted"}`,
      `${tClient(loc, "phases.waiting")} ${vm.counts.waiting}`,
    );
    const quotaChip = el(
      "span",
      "hud-chip quota",
      vm.lowestQuota !== null
        ? `${vm.lowestQuota}% ${tClient(loc, "quotas.remaining")}`
        : `${vm.counts.total} sess`,
    );
    stats.append(runChip, waitChip, quotaChip);
    pill.append(brand, stats);
  }

  if (vm.focusShieldActive) {
    pill.append(el("span", "hud-shield-tag", tClient(loc, "stage.focusQuiet")));
  }
  if (vm.privacyMode) {
    pill.append(el("span", "hud-privacy-tag", "PRIVACY"));
  }

  if (!readOnly && typeof onModeChange === "function") {
    const modeRow = el("div", "hud-mode-pills");
    for (const m of HUD_MODES) {
      const btn = el(
        "button",
        `hud-mode-btn ${vm.mode === m ? "active" : ""}`,
        tClient(loc, `hudModes.${m}`),
      );
      btn.type = "button";
      btn.addEventListener("click", () => onModeChange(m));
      modeRow.append(btn);
    }
    pill.append(modeRow);
  }

  root.append(pill);

  // Quick approval cards with Alt+1..9 slot badges
  if (!readOnly && vm.asks.length > 0) {
    const cards = el("div", "hud-approval-tray");
    for (const ask of vm.asks) {
      const card = el("div", `hud-ask-card risk-${ask.riskLevel || "medium"}`);
      const top = el("div", "hud-ask-head");
      top.append(
        el("span", "hud-slot-badge", ask.slotBadge),
        el("span", "hud-risk-badge", String(ask.riskLevel || "medium").toUpperCase()),
        el("span", "hud-ask-tool", ask.toolName || "tool"),
      );
      const summary = el("div", "hud-ask-summary", ask.summary || ask.toolName || "");
      const acts = el("div", "hud-ask-actions");

      const allowOnceBtn = el("button", "hud-act allow", tClient(loc, "approvals.allowOnce"));
      allowOnceBtn.type = "button";
      allowOnceBtn.addEventListener("click", () =>
        onDecideApproval?.(ask, "allow-once"),
      );

      const allowAlwaysBtn = el("button", "hud-act always", tClient(loc, "approvals.alwaysAllow"));
      allowAlwaysBtn.type = "button";
      allowAlwaysBtn.addEventListener("click", () =>
        onDecideApproval?.(ask, "allow-always"),
      );

      const denyBtn = el("button", "hud-act deny", tClient(loc, "approvals.deny"));
      denyBtn.type = "button";
      denyBtn.addEventListener("click", () =>
        onDecideApproval?.(ask, "deny"),
      );

      acts.append(allowOnceBtn, allowAlwaysBtn, denyBtn);
      card.append(top, summary, acts);
      cards.append(card);
    }
    root.append(cards);
  }

  container.replaceChildren(root);
  return root;
}
