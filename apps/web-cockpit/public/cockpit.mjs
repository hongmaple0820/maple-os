/**
 * @fileoverview Main Cockpit SPA controller for @magpie-deck/web-cockpit.
 */

import { renderHudWidget } from "./hud.mjs";
import {
  decideApproval,
  fetchHandoverReceipt,
  fetchHudSnapshot,
  fetchStageState,
  fetchWorkbenchStatus,
  fetchWorkbenchTree,
  getAuthToken,
  interactStage,
  invokeMcpTool,
  openEventStream,
} from "./shared/api.mjs";
import {
  applyThemeToDocument,
  normalizeClientLocale,
  tClient,
} from "./shared/i18n-client.mjs";
import { applyPrivacyMask } from "./shared/privacy.mjs";
import { mountOrUpdate3DReceipt } from "./shared/receipt3d.mjs";
import { createSandboxedPanelHost } from "./shared/sandbox-host.mjs";

export function startCockpitApp({
  doc = globalThis.document,
  win = globalThis.window,
} = {}) {
  if (!doc || !win) return null;

  const state = {
    locale: "en",
    theme: "auto",
    receiptTheme: "thermal",
    privacyMode: false,
    focusShieldActive: false,
    hudMode: "bar",
    activeTab: "overview",
    connected: false,
    hudSnapshot: null,
    stageState: null,
    receipt: null,
  };

  const els = {
    brandTitle: doc.getElementById("brand-title"),
    brandSub: doc.getElementById("brand-sub"),
    connPill: doc.getElementById("conn-pill"),
    hudModeSelect: doc.getElementById("hud-mode-select"),
    localeBtn: doc.getElementById("locale-btn"),
    themeSelect: doc.getElementById("theme-select"),
    privacyBtn: doc.getElementById("privacy-btn"),
    shieldBtn: doc.getElementById("shield-btn"),
    hudPreviewSlot: doc.getElementById("hud-preview-slot"),
    approvalsTitle: doc.getElementById("approvals-title"),
    approvalsList: doc.getElementById("approvals-list"),
    quotasTitle: doc.getElementById("quotas-title"),
    quotasList: doc.getElementById("quotas-list"),
    sessionsTitle: doc.getElementById("sessions-title"),
    sessionsList: doc.getElementById("sessions-list"),
    receiptMount: doc.getElementById("receipt-mount"),
    stagePanelTitle: doc.getElementById("stage-panel-title"),
    stagePreviewCanvas: doc.getElementById("stage-preview-canvas"),
    sandboxTitle: doc.getElementById("sandbox-title"),
    sandboxSub: doc.getElementById("sandbox-sub"),
    sandboxMount: doc.getElementById("sandbox-mount"),
    sandboxLog: doc.getElementById("sandbox-log"),
    patPipBtn: doc.getElementById("pat-pip-btn"),
    refreshBtn: doc.getElementById("refresh-btn"),
    stagePatBtn: doc.getElementById("stage-pat-btn"),
    stageSocialBtn: doc.getElementById("stage-social-btn"),
    sandboxPushBtn: doc.getElementById("sandbox-push-btn"),
    wbLoadBtn: doc.getElementById("wb-load-btn"),
    wbStatus: doc.getElementById("wb-status"),
    wbTree: doc.getElementById("wb-tree"),
  };

  const sandboxHost = createSandboxedPanelHost({
    container: els.sandboxMount,
    pluginId: "builtin.cockpit-preview",
    title: "Sandboxed Community Slot",
    onAction: (actionEvt) => {
      if (els.sandboxLog) {
        els.sandboxLog.textContent = `${tClient(state.locale, "sandbox.lastAction")}: ${actionEvt.action} (${actionEvt.byteLength} B)`;
      }
      if (actionEvt.action === "refresh-request") {
        refreshAll();
      }
    },
    onRejected: (rej) => {
      if (els.sandboxLog) {
        els.sandboxLog.textContent = `${tClient(state.locale, "sandbox.rejected")}: ${rej.code}`;
      }
    },
  });

  function renderHeader() {
    const loc = state.locale;
    applyThemeToDocument(state.theme, doc);
    if (els.brandTitle) els.brandTitle.textContent = tClient(loc, "appName");
    if (els.brandSub) els.brandSub.textContent = tClient(loc, "subtitle");
    if (els.connPill) {
      els.connPill.textContent = state.connected
        ? tClient(loc, "connected")
        : tClient(loc, "disconnected");
      els.connPill.classList.toggle("live", state.connected);
    }
    if (els.privacyBtn) {
      els.privacyBtn.textContent = `${tClient(loc, "controls.privacyMode")}: ${state.privacyMode ? "ON" : "OFF"}`;
      els.privacyBtn.classList.toggle("primary", state.privacyMode);
    }
    if (els.shieldBtn) {
      els.shieldBtn.textContent = `${tClient(loc, "controls.focusShield")}: ${state.focusShieldActive ? "ON" : "OFF"}`;
      els.shieldBtn.classList.toggle("primary", state.focusShieldActive);
    }
    if (els.hudModeSelect) els.hudModeSelect.value = state.hudMode;
    if (els.themeSelect) els.themeSelect.value = state.theme;
    if (els.approvalsTitle) els.approvalsTitle.textContent = tClient(loc, "approvals.title");
    if (els.quotasTitle) els.quotasTitle.textContent = tClient(loc, "quotas.title");
    if (els.sessionsTitle) els.sessionsTitle.textContent = tClient(loc, "sessions.title");
    if (els.stagePanelTitle) els.stagePanelTitle.textContent = tClient(loc, "stage.title");
    if (els.sandboxTitle) els.sandboxTitle.textContent = tClient(loc, "sandbox.title");
    if (els.sandboxSub) els.sandboxSub.textContent = tClient(loc, "sandbox.subtitle");
  }

  function renderOverview() {
    const loc = state.locale;
    const rawSnap = state.hudSnapshot ?? {};
    const snap = state.privacyMode ? applyPrivacyMask(rawSnap, true) : rawSnap;

    if (els.hudPreviewSlot) {
      renderHudWidget(els.hudPreviewSlot, snap, {
        locale: loc,
        privacyMode: state.privacyMode,
        onModeChange: async (hudMode) => {
          state.hudMode = hudMode;
          await invokeMcpTool("update_hud_settings", { hudMode });
          await refreshAll();
        },
        onPatPip: async () => {
          await interactStage({ action: "pat", petId: "pip" });
          await refreshAll();
        },
        onDecideApproval: async (ask, action) => {
          await decideApproval(ask.askId, {
            fenceToken: ask.fenceToken,
            action,
            bySurface: "web-cockpit",
            actorId: "cockpit-user",
          });
          await refreshAll();
        },
      });
    }

    // Approvals
    if (els.approvalsList) {
      const asks = Array.isArray(snap.asks) ? snap.asks : [];
      if (asks.length === 0) {
        const empty = doc.createElement("div");
        empty.className = "empty-row";
        empty.textContent = tClient(loc, "approvals.none");
        els.approvalsList.replaceChildren(empty);
      } else {
        const nodes = asks.map((ask, idx) => {
          const row = doc.createElement("div");
          row.className = "item-row";
          const info = doc.createElement("div");
          info.className = "item-main";
          info.textContent = `[Alt+${idx + 1}] [${String(ask.riskLevel || "medium").toUpperCase()}] ${ask.toolName} — ${ask.summary || ""}`;
          const btns = doc.createElement("div");
          btns.className = "btn-row";
          for (const [act, key] of [
            ["allow-once", "approvals.allowOnce"],
            ["allow-always", "approvals.alwaysAllow"],
            ["deny", "approvals.deny"],
          ]) {
            const b = doc.createElement("button");
            b.type = "button";
            b.className = `mh-btn xs ${act === "deny" ? "danger" : "primary"}`;
            b.textContent = tClient(loc, key);
            b.addEventListener("click", async () => {
              await decideApproval(ask.askId, {
                fenceToken: ask.fenceToken,
                action: act,
                bySurface: "web-cockpit",
                actorId: "cockpit-user",
              });
              await refreshAll();
            });
            btns.append(b);
          }
          row.append(info, btns);
          return row;
        });
        els.approvalsList.replaceChildren(...nodes);
      }
    }

    // Quotas & Usage
    if (els.quotasList) {
      const usage = snap.usageSummary ?? {};
      const quotas = Array.isArray(snap.quotas)
        ? snap.quotas
        : [
            ...(Array.isArray(snap.quotas?.clients) ? snap.quotas.clients : []),
            ...(Array.isArray(snap.quotas?.providers) ? snap.quotas.providers : []),
          ];
      const rows = [];
      const tokRow = doc.createElement("div");
      tokRow.className = "item-row";
      tokRow.textContent = `${tClient(loc, "quotas.tokens24h")}: ${usage.totalTokens ?? 0} · ${tClient(loc, "quotas.cost24h")}: ${
        state.privacyMode ? "$**.**" : (usage.totalCostUsd ?? "N/A")
      }`;
      rows.push(tokRow);

      for (const q of quotas.slice(0, 6)) {
        const qr = doc.createElement("div");
        qr.className = "item-row";
        const pctText = q.remainingPct === null || q.remainingPct === undefined ? "--" : `${q.remainingPct}%`;
        qr.textContent = `${q.provider || q.client || "provider"} (${q.accountId || "default"}): ${pctText} ${tClient(loc, "quotas.remaining")}`;
        rows.push(qr);
      }
      els.quotasList.replaceChildren(...rows);
    }

    // Sessions
    if (els.sessionsList) {
      const sessions = Array.isArray(snap.sessions) ? snap.sessions : [];
      if (sessions.length === 0) {
        const empty = doc.createElement("div");
        empty.className = "empty-row";
        empty.textContent = tClient(loc, "sessions.empty");
        els.sessionsList.replaceChildren(empty);
      } else {
        const rows = sessions.map((s) => {
          const r = doc.createElement("div");
          r.className = "item-row";
          const phaseLabel = tClient(loc, `phases.${s.phase || "unknown"}`);
          r.textContent = `[${phaseLabel}] ${s.client}@${s.hostLabel || "local"} · ${s.title || s.id} · ${s.projectPath} (${tClient(loc, "sessions.sourcePrefix")} ${s.source?.kind ?? "none"})`;
          return r;
        });
        els.sessionsList.replaceChildren(...rows);
      }
    }
  }

  function renderStagePreview() {
    if (!els.stagePreviewCanvas || !state.stageState) return;
    const pets = state.stageState.pets ?? [];
    const planes = state.stageState.paperPlanes ?? [];
    const items = pets.map((p) => {
      const card = doc.createElement("div");
      card.className = "stage-mini-pet";
      card.style.borderColor = p.color || "#38bdf8";
      const title = doc.createElement("div");
      title.className = "mini-pet-name";
      title.textContent = `${p.name} (${p.hostLabel}) · ${p.state}`;
      const bubble = doc.createElement("div");
      bubble.className = "mini-pet-bubble";
      bubble.textContent = p.bubble?.text || p.anim || "breath";
      card.append(title, bubble);
      return card;
    });
    if (planes.length > 0) {
      const pl = doc.createElement("div");
      pl.className = "stage-mini-plane";
      pl.textContent = `${tClient(state.locale, "stage.paperPlaneTitle")}: ${planes.map((p) => p.summary).join(" | ")}`;
      items.push(pl);
    }
    els.stagePreviewCanvas.replaceChildren(...items);
  }

  function renderReceipt() {
    if (!els.receiptMount || !state.receipt) return;
    mountOrUpdate3DReceipt(els.receiptMount, {
      receipt: state.receipt,
      locale: state.locale,
      theme: state.receiptTheme,
      privacyMode: state.privacyMode,
      currency: state.hudSnapshot?.settings?.currency ?? "USD",
      onChangeTheme: (nextTheme) => {
        state.receiptTheme = nextTheme;
        renderReceipt();
      },
    });
  }

  function renderAll() {
    renderHeader();
    renderOverview();
    renderStagePreview();
    renderReceipt();
    if (state.hudSnapshot) {
      sandboxHost.pushSnapshot(
        state.privacyMode
          ? applyPrivacyMask(state.hudSnapshot, true)
          : state.hudSnapshot,
      );
    }
  }

  async function refreshAll() {
    try {
      const [hudRes, stageRes, recRes] = await Promise.all([
        fetchHudSnapshot({ privacy: state.privacyMode }),
        fetchStageState({ privacy: state.privacyMode }),
        fetchHandoverReceipt({ privacy: state.privacyMode }),
      ]);
      state.hudSnapshot = hudRes?.snapshot ?? hudRes;
      state.stageState = stageRes?.stage ?? stageRes;
      state.receipt = recRes?.receipt ?? recRes;
      state.hudMode = state.hudSnapshot?.hudMode ?? state.hudMode;
      state.focusShieldActive = Boolean(state.stageState?.focusShield?.active);
      state.connected = true;
      renderAll();
    } catch {
      state.connected = false;
      renderHeader();
    }
  }

  // Tab switching
  for (const btn of doc.querySelectorAll(".tab-btn")) {
    btn.addEventListener("click", () => {
      const tab = btn.dataset.tab;
      state.activeTab = tab;
      for (const b of doc.querySelectorAll(".tab-btn")) {
        b.classList.toggle("active", b.dataset.tab === tab);
      }
      for (const p of doc.querySelectorAll(".tab-panel")) {
        p.classList.toggle("active", p.id === `panel-${tab}`);
      }
    });
  }

  els.hudModeSelect?.addEventListener("change", async (ev) => {
    state.hudMode = ev.target.value;
    await invokeMcpTool("update_hud_settings", { hudMode: state.hudMode });
    await refreshAll();
  });

  els.localeBtn?.addEventListener("click", async () => {
    state.locale = normalizeClientLocale(state.locale === "en" ? "zh" : "en");
    await interactStage({ action: "settings", locale: state.locale });
    await refreshAll();
  });

  els.themeSelect?.addEventListener("change", async (ev) => {
    state.theme = ev.target.value;
    await invokeMcpTool("update_hud_settings", { theme: state.theme });
    renderAll();
  });

  els.privacyBtn?.addEventListener("click", async () => {
    state.privacyMode = !state.privacyMode;
    await invokeMcpTool("update_hud_settings", { privacyMode: state.privacyMode });
    await refreshAll();
  });

  els.shieldBtn?.addEventListener("click", async () => {
    await interactStage({
      action: "focusShield",
      active: !state.focusShieldActive,
      reason: "manual",
    });
    await refreshAll();
  });

  els.patPipBtn?.addEventListener("click", async () => {
    await interactStage({ action: "pat", petId: "pip" });
    await refreshAll();
  });

  els.stagePatBtn?.addEventListener("click", async () => {
    await interactStage({ action: "pat", petId: "pip" });
    await refreshAll();
  });

  els.stageSocialBtn?.addEventListener("click", async () => {
    await interactStage({ action: "social" });
    await refreshAll();
  });

  els.refreshBtn?.addEventListener("click", () => refreshAll());
  els.sandboxPushBtn?.addEventListener("click", () => {
    if (state.hudSnapshot) sandboxHost.pushSnapshot(state.hudSnapshot);
  });
  els.wbLoadBtn?.addEventListener("click", async () => {
    try {
      const firstSess = (state.hudSnapshot?.sessions ?? [])[0];
      if (!firstSess?.projectPath) {
        const st = await fetchWorkbenchStatus();
        if (els.wbStatus) els.wbStatus.textContent = `Workbench activated=${Boolean(st.activated)} activePtys=${st.activePtys ?? 0}`;
        return;
      }
      const tree = await fetchWorkbenchTree({ rootDir: firstSess.projectPath, maxDepth: 2, maxEntries: 50 });
      if (els.wbStatus) els.wbStatus.textContent = `${tree.root} (${tree.totalReturned} entries)`;
      if (els.wbTree) {
        const rows = (tree.entries ?? []).map((e) => {
          const item = doc.createElement("div");
          item.className = "item-row";
          item.textContent = `${e.kind === "dir" ? "[DIR]" : "[FILE]"} ${e.path}`;
          return item;
        });
        els.wbTree.replaceChildren(...rows);
      }
    } catch (err) {
      if (els.wbStatus) els.wbStatus.textContent = err?.message || "Workbench load failed";
    }
  });

  const token = getAuthToken({ win });
  const es = openEventStream(
    {
      onOpen: () => {
        state.connected = true;
        renderHeader();
      },
      onError: () => {
        state.connected = false;
        renderHeader();
      },
      "hud.updated": (payload) => {
        state.hudSnapshot = state.privacyMode
          ? applyPrivacyMask(payload, true)
          : payload;
        renderAll();
      },
      "stage.updated": (payload) => {
        state.stageState = state.privacyMode
          ? applyPrivacyMask(payload, true)
          : payload;
        renderStagePreview();
      },
      "receipt.handover": (payload) => {
        state.receipt = state.privacyMode
          ? applyPrivacyMask(payload, true)
          : payload;
        renderReceipt();
      },
      "session.updated": () => refreshAll(),
      "ask.created": () => refreshAll(),
      "ask.resolved": () => refreshAll(),
      "message.sent": () => refreshAll(),
      "usage.recorded": () => refreshAll(),
    },
    { token },
  );

  refreshAll();

  return Object.freeze({
    state,
    refreshAll,
    sandboxHost,
    destroy: () => {
      es?.close?.();
      sandboxHost.destroy();
    },
  });
}

if (typeof globalThis.window !== "undefined" && typeof globalThis.document !== "undefined") {
  if (globalThis.document.getElementById("panel-overview")) {
    startCockpitApp();
  }
}
