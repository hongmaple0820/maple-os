/**
 * @fileoverview Built-in HUD & Multi-Pet Stage plugin (@magpie-deck/plugin-hud-stage).
 * Bridges TruthEngine, ApprovalGate, UsageLedger, and MCP send_message events into
 * HUD 4-mode snapshots, PaperPlane trajectories, Focus Shield, and Away Handover Receipt 2.0.
 */

import { HUD_MODES } from "@magpie-deck/contracts";
import { normalizeLocale, t } from "@magpie-deck/i18n";
import { definePlugin } from "@magpie-deck/plugin-sdk";
import { PetStageEngine } from "@magpie-deck/pet-engine";

export const MANIFEST = Object.freeze({
  id: "@builtin/hud-stage",
  name: Object.freeze({
    en: "HUD & Multi-Pet Stage",
    zh: "HUD 与多桌宠舞台",
  }),
  version: "0.1.0",
  main: "./src/index.mjs",
  tier: "builtin-worker",
  activationEvents: Object.freeze(["onStartup"]),
  permissions: Object.freeze([
    "sessions:read",
    "approvals:read",
    "pet:stage-control",
    "ui:panel-slot",
  ]),
  contributes: Object.freeze({
    hudWidgets: Object.freeze(["bar", "notch", "orb", "dock"]),
    petPacks: Object.freeze(["pip-cyber-magpie"]),
  }),
});

const DEFAULT_SETTINGS = Object.freeze({
  enabled: true,
  hudMode: "bar",
  position: "top-center",
  theme: "auto",
  opacity: 0.94,
  notch: false,
  alwaysOnTop: true,
  quotaPolarity: "remaining",
  currency: "USD",
  privacyMode: false,
  onlyActive: false,
  showAllProviders: false,
});

export function maskProjectPath(rawPath) {
  if (typeof rawPath !== "string" || rawPath.trim().length === 0) {
    return "~/proj/***";
  }
  return "~/proj/***";
}

export function maskAccountEmail(rawEmail) {
  if (typeof rawEmail !== "string" || rawEmail.trim().length === 0) {
    return "***@***";
  }
  const trimmed = rawEmail.trim();
  const atIdx = trimmed.indexOf("@");
  if (atIdx > 0) {
    return `${trimmed[0]}***@***`;
  }
  return "***@***";
}

export function maskCostUsd(_value) {
  return "$**.**";
}

function maskSession(session) {
  if (!session || typeof session !== "object") return session;
  const masked = {
    ...session,
    projectPath: maskProjectPath(session.projectPath),
  };
  if (session.folder !== undefined) {
    masked.folder = maskProjectPath(session.folder);
  }
  if (session.worktreePath !== undefined && session.worktreePath !== null) {
    masked.worktreePath = "~/worktree/***";
  }
  if (session.accountEmail !== undefined) {
    masked.accountEmail = maskAccountEmail(session.accountEmail);
  }
  if (session.tokens24h && typeof session.tokens24h === "object") {
    masked.tokens24h = {
      ...session.tokens24h,
      costUsd: maskCostUsd(session.tokens24h.costUsd),
    };
  }
  return masked;
}

function maskAsk(ask) {
  if (!ask || typeof ask !== "object") return ask;
  return {
    ...ask,
    ...(ask.projectPath !== undefined ? { projectPath: maskProjectPath(ask.projectPath) } : {}),
    rawArguments: "***",
  };
}

function maskQuotaEntry(entry) {
  if (!entry || typeof entry !== "object") return entry;
  const next = { ...entry };
  if (next.accountEmail !== undefined) {
    next.accountEmail = maskAccountEmail(next.accountEmail);
  }
  if (typeof next.accountId === "string" && next.accountId.includes("@")) {
    next.accountId = maskAccountEmail(next.accountId);
  }
  return next;
}

function maskUsageSummary(usage) {
  if (!usage || typeof usage !== "object") return usage;
  const next = { ...usage };
  if ("knownCostUsd" in next) next.knownCostUsd = maskCostUsd(next.knownCostUsd);
  if ("totalCostUsd" in next) next.totalCostUsd = maskCostUsd(next.totalCostUsd);
  if ("costUsd" in next) next.costUsd = maskCostUsd(next.costUsd);
  if ("cacheSavedUsd" in next) next.cacheSavedUsd = maskCostUsd(next.cacheSavedUsd);
  if (next.cost && typeof next.cost === "object") {
    next.cost = {
      ...next.cost,
      ...("knownCostUsd" in next.cost ? { knownCostUsd: maskCostUsd(next.cost.knownCostUsd) } : {}),
      ...("totalCostUsd" in next.cost ? { totalCostUsd: maskCostUsd(next.cost.totalCostUsd) } : {}),
      ...("usd" in next.cost ? { usd: maskCostUsd(next.cost.usd) } : {}),
      ...("cacheSavedUsd" in next.cost ? { cacheSavedUsd: maskCostUsd(next.cost.cacheSavedUsd) } : {}),
    };
  }
  if (next.byProvider && typeof next.byProvider === "object") {
    const maskedProviders = {};
    for (const [k, v] of Object.entries(next.byProvider)) {
      maskedProviders[k] = {
        ...v,
        ...("knownCostUsd" in v ? { knownCostUsd: maskCostUsd(v.knownCostUsd) } : {}),
        ...("costUsd" in v ? { costUsd: maskCostUsd(v.costUsd) } : {}),
      };
    }
    next.byProvider = maskedProviders;
  }
  return next;
}

/**
 * Deterministically mask sensitive fields (`projectPath`, `accountEmail`, `costUsd`)
 * across a HUD snapshot, stage state, or handover receipt when `privacyMode` is true.
 *
 * @param {object} data
 * @param {boolean} [privacyMode=true]
 */
export function applyPrivacyMask(data, privacyMode = true) {
  if (!privacyMode || !data || typeof data !== "object") return data;
  const copy = structuredClone(data);
  copy.privacyMode = true;

  if (copy.accountEmail !== undefined) {
    copy.accountEmail = maskAccountEmail(copy.accountEmail);
  }
  if (copy.projectPath !== undefined) {
    copy.projectPath = maskProjectPath(copy.projectPath);
  }
  if (copy.costUsd !== undefined) {
    copy.costUsd = maskCostUsd(copy.costUsd);
  }

  if (Array.isArray(copy.sessions)) {
    copy.sessions = copy.sessions.map(maskSession);
  } else if (copy.sessions && typeof copy.sessions === "object") {
    if (Array.isArray(copy.sessions.reviewItems)) {
      copy.sessions.reviewItems = copy.sessions.reviewItems.map((item) => ({
        ...item,
        ...(item.projectPath !== undefined ? { projectPath: maskProjectPath(item.projectPath) } : {}),
      }));
    }
  }

  if (Array.isArray(copy.asks)) {
    copy.asks = copy.asks.map(maskAsk);
  }
  if (copy.approvals && Array.isArray(copy.approvals.items)) {
    copy.approvals.items = copy.approvals.items.map(maskAsk);
  }

  if (Array.isArray(copy.quotas)) {
    copy.quotas = copy.quotas.map(maskQuotaEntry);
  } else if (copy.quotas && typeof copy.quotas === "object") {
    if (Array.isArray(copy.quotas.clients)) {
      copy.quotas.clients = copy.quotas.clients.map(maskQuotaEntry);
    }
    if (Array.isArray(copy.quotas.providers)) {
      copy.quotas.providers = copy.quotas.providers.map(maskQuotaEntry);
    }
    if (Array.isArray(copy.quotas.items)) {
      copy.quotas.items = copy.quotas.items.map(maskQuotaEntry);
    }
  }

  if (copy.usageSummary) {
    copy.usageSummary = maskUsageSummary(copy.usageSummary);
  }
  if (copy.usage) {
    copy.usage = maskUsageSummary(copy.usage);
  }
  if (Array.isArray(copy.pets)) {
    copy.pets = copy.pets.map((p) => ({
      ...p,
      ...(p.projectPath !== undefined ? { projectPath: maskProjectPath(p.projectPath) } : {}),
    }));
  }

  return copy;
}

function summarizeCounts(sessions = [], asks = []) {
  const counts = {
    total: sessions.length,
    running: 0,
    waiting: 0,
    idle: 0,
    ended: 0,
    unknown: 0,
  };
  for (const s of sessions) {
    if (s?.phase && Object.prototype.hasOwnProperty.call(counts, s.phase)) {
      counts[s.phase] += 1;
    }
  }
  const pendingAsks = asks.filter((a) => !a.status || a.status === "pending");
  return {
    ...counts,
    pendingApprovals: pendingAsks.length,
  };
}

function normalizeQuotaHint(quotas) {
  const list = Array.isArray(quotas)
    ? quotas
    : [
        ...(Array.isArray(quotas?.clients) ? quotas.clients : []),
        ...(Array.isArray(quotas?.providers) ? quotas.providers : []),
      ];
  const numeric = list
    .map((q) => q?.remainingPct)
    .filter((v) => typeof v === "number" && Number.isFinite(v));
  if (numeric.length === 0) return null;
  return Math.min(...numeric);
}

/**
 * Create a stateful controller bridging TruthEngine, ApprovalGate, UsageLedger,
 * MCP `send_message`, Focus Shield, and Away Handover Receipt 2.0.
 */
export function createHudStageController({
  locale = "en",
  hostLabel = "local",
  stageWidth = 1280,
  stageHeight = 720,
  initialSettings = {},
  onEvent,
} = {}) {
  let currentLocale = normalizeLocale(locale);
  let currentSettings = {
    ...DEFAULT_SETTINGS,
    ...initialSettings,
    hudMode: HUD_MODES.includes(initialSettings?.hudMode)
      ? initialSettings.hudMode
      : DEFAULT_SETTINGS.hudMode,
  };

  const stageEngine = new PetStageEngine({
    locale: currentLocale,
    hostLabel,
    stageWidth,
    stageHeight,
  });

  let latestInputs = {
    sessions: [],
    asks: [],
    usageSummary: null,
    quotas: [],
    accountEmail: null,
  };
  let latestHudSnapshot = null;
  let latestHandoverReceipt = null;
  let receiptSeq = 1;

  function setLocale(nextLocale) {
    currentLocale = normalizeLocale(nextLocale);
    stageEngine.setLocale(currentLocale);
    return currentLocale;
  }

  function buildHudSnapshot(payload = {}) {
    const now = typeof payload.now === "number" ? payload.now : Date.now();
    if (payload.locale) {
      setLocale(payload.locale);
    }

    if (payload.settings && typeof payload.settings === "object") {
      currentSettings = {
        ...currentSettings,
        ...payload.settings,
      };
      if (!HUD_MODES.includes(currentSettings.hudMode)) {
        currentSettings.hudMode = DEFAULT_SETTINGS.hudMode;
      }
    }

    const sessions = Array.isArray(payload.sessions)
      ? payload.sessions
      : latestInputs.sessions;
    const asks = Array.isArray(payload.asks) ? payload.asks : latestInputs.asks;
    const usageSummary =
      payload.usageSummary !== undefined
        ? payload.usageSummary
        : latestInputs.usageSummary;
    const quotas =
      payload.quotas !== undefined ? payload.quotas : latestInputs.quotas;
    const accountEmail =
      payload.accountEmail !== undefined
        ? payload.accountEmail
        : latestInputs.accountEmail;

    latestInputs = {
      sessions: [...sessions],
      asks: [...asks],
      usageSummary,
      quotas,
      accountEmail,
    };

    if (payload.focusShield && typeof payload.focusShield === "object") {
      stageEngine.setFocusShield(
        Boolean(payload.focusShield.active),
        payload.focusShield.reason ?? "none",
        now,
      );
    }

    const lowestQuota = normalizeQuotaHint(quotas);
    if (lowestQuota !== null) {
      stageEngine.setQuotaHint(lowestQuota);
    }

    const stage = stageEngine.syncSessions(sessions, now);
    const counts = summarizeCounts(sessions, asks);

    const visibleSessions = currentSettings.onlyActive
      ? sessions.filter((s) => s.phase === "running" || s.phase === "waiting")
      : sessions;

    const attentionLevel =
      counts.pendingApprovals > 0 || counts.waiting > 0
        ? "L2-actionable"
        : stage.focusShield.active
          ? "L0-ambient"
          : counts.running > 0
            ? "L1-glanceable"
            : "L0-ambient";

    const rawSnapshot = {
      schema: "magpie-deck.hud-snapshot.v1",
      generatedAt: now,
      locale: currentLocale,
      hudMode: currentSettings.hudMode,
      settings: { ...currentSettings },
      privacyMode: Boolean(payload.privacyMode ?? currentSettings.privacyMode),
      attentionLevel,
      focusShield: stage.focusShield,
      counts,
      lowestQuotaRemainingPct: lowestQuota,
      ...(accountEmail ? { accountEmail } : {}),
      sessions: visibleSessions,
      asks: asks.filter((a) => !a.status || a.status === "pending"),
      usageSummary: usageSummary ?? {
        period: "24h",
        tokensIn: 0,
        tokensOut: 0,
        cacheRead: 0,
        cacheWrite: 0,
        totalTokens: 0,
        knownCostUsd: 0,
        totalCostUsd: null,
        pricedCount: 0,
        unpricedCount: 0,
        byProvider: {},
        byModel: {},
      },
      quotas: quotas ?? [],
      stage,
      labels: {
        title: t(currentLocale, "hud.title"),
        modeLabel: t(currentLocale, `hud.modes.${currentSettings.hudMode}`),
        focusShield: t(currentLocale, "hud.focusShield"),
        privacyMode: t(currentLocale, "hud.privacyMode"),
      },
    };

    latestHudSnapshot = rawSnapshot;
    onEvent?.("hud.snapshot", rawSnapshot);

    return rawSnapshot.privacyMode
      ? applyPrivacyMask(rawSnapshot, true)
      : rawSnapshot;
  }

  function handleMcpSendMessage(evt = {}) {
    const now = typeof evt.now === "number" ? evt.now : Date.now();
    const paperPlane = stageEngine.onSendMessage(evt, now);
    const stage = stageEngine.getSnapshot(now);
    onEvent?.("stage.paper_plane", { paperPlane, stage });
    return {
      ok: true,
      paperPlane,
      stage,
    };
  }

  function setFocusShield(payloadOrActive, reasonArg, nowArg) {
    let active;
    let reason;
    let now;
    if (
      payloadOrActive !== null &&
      typeof payloadOrActive === "object" &&
      !Array.isArray(payloadOrActive)
    ) {
      active = Boolean(payloadOrActive.active);
      reason = payloadOrActive.reason ?? (active ? "fullscreen" : "none");
      now = typeof payloadOrActive.now === "number" ? payloadOrActive.now : Date.now();
    } else {
      active = Boolean(payloadOrActive);
      reason = reasonArg ?? (active ? "fullscreen" : "none");
      now = typeof nowArg === "number" ? nowArg : Date.now();
    }

    const focusShield = stageEngine.setFocusShield(active, reason, now);
    const stage = stageEngine.getSnapshot(now);
    onEvent?.("stage.focus_shield", { focusShield, stage });
    return {
      ok: true,
      focusShield,
      stage,
    };
  }

  function buildAwayHandoverSummary(payload = {}) {
    const now = typeof payload.now === "number" ? payload.now : Date.now();
    if (payload.locale) {
      setLocale(payload.locale);
    }
    const period = payload.period ?? "24h";
    const awaySince =
      typeof payload.awaySince === "number" ? payload.awaySince : now - 60 * 60 * 1000;
    const sessions = Array.isArray(payload.sessions)
      ? payload.sessions
      : latestInputs.sessions;
    const asks = Array.isArray(payload.asks) ? payload.asks : latestInputs.asks;
    const usage =
      payload.usageSummary !== undefined
        ? payload.usageSummary
        : latestInputs.usageSummary;
    const quotas =
      payload.quotas !== undefined ? payload.quotas : latestInputs.quotas;
    const privacyMode = Boolean(payload.privacyMode ?? currentSettings.privacyMode);

    const counts = summarizeCounts(sessions, asks);
    const pendingAsks = asks.filter((a) => !a.status || a.status === "pending");
    const resolvedAsks = asks.filter((a) => a.status === "resolved");
    const highRiskPending = pendingAsks.filter(
      (a) => a.riskLevel === "high" || a.riskLevel === "critical",
    );

    const tokensIn = Number(usage?.tokensIn ?? usage?.totals?.tokensIn ?? 0);
    const tokensOut = Number(usage?.tokensOut ?? usage?.totals?.tokensOut ?? 0);
    const cacheRead = Number(usage?.cacheRead ?? usage?.totals?.cacheRead ?? 0);
    const cacheWrite = Number(usage?.cacheWrite ?? usage?.totals?.cacheWrite ?? 0);
    const totalTokens = Number(
      usage?.totalTokens ??
        usage?.totals?.totalTokens ??
        tokensIn + tokensOut + cacheRead + cacheWrite,
    );
    const denom = tokensIn + cacheRead;
    const cacheHitRate =
      denom > 0 ? Math.round((cacheRead / denom) * 1000) / 1000 : null;

    const pricedCount = Number(usage?.pricedCount ?? usage?.cost?.pricedCount ?? 0);
    const unpricedCount = Number(usage?.unpricedCount ?? usage?.cost?.unpricedCount ?? 0);
    const rawCostUsd =
      usage?.totalCostUsd ??
      usage?.cost?.totalCostUsd ??
      (pricedCount > 0 ? usage?.knownCostUsd ?? usage?.cost?.knownCostUsd : null);

    const quotaList = Array.isArray(quotas)
      ? quotas
      : [
          ...(Array.isArray(quotas?.clients) ? quotas.clients : []),
          ...(Array.isArray(quotas?.providers) ? quotas.providers : []),
        ];
    const lowestRemainingPct = normalizeQuotaHint(quotaList);
    const rateLimitedCount = quotaList.filter(
      (q) => q?.status === "exhausted" || q?.remainingPct === 0,
    ).length;

    const reviewItems = sessions
      .filter((s) => s.phase === "waiting" || s.phase === "unknown")
      .slice(0, 8)
      .map((s) => ({
        sessionId: s.id,
        client: s.client,
        hostLabel: s.hostLabel,
        phase: s.phase,
        title: s.title,
        projectPath: s.projectPath,
        reason: s.unknown?.reason ?? (s.phase === "waiting" ? "needs-decision" : "verify"),
      }));

    let stamp = "ALL CLEAR";
    if (highRiskPending.length > 0) stamp = `${highRiskPending.length} HIGH RISK`;
    else if (pendingAsks.length > 0) stamp = `${pendingAsks.length} NEEDS REVIEW`;
    else if (rateLimitedCount > 0) stamp = `${rateLimitedCount} RATE LIMITED`;
    else if (cacheHitRate !== null && cacheHitRate >= 0.6)
      stamp = `CACHE MASTER ${Math.round(cacheHitRate * 100)}%`;
    else if (counts.running > 0) stamp = `${counts.running} ACTIVE`;

    const orderNo = `MD-${now.toString(36).toUpperCase().slice(-6)}-${String(receiptSeq++).padStart(2, "0")}`;

    const rawReceipt = {
      schema: "magpie-deck.handover-receipt.v2",
      orderNo,
      generatedAt: now,
      awaySince,
      durationMs: Math.max(0, now - awaySince),
      period,
      locale: currentLocale,
      privacyMode,
      stamp,
      sessions: {
        ...counts,
        reviewItems,
      },
      approvals: {
        pendingCount: pendingAsks.length,
        resolvedCount: resolvedAsks.length,
        highRiskPendingCount: highRiskPending.length,
        items: pendingAsks.slice(0, 8).map((a) => ({
          askId: a.askId,
          sessionId: a.sessionId,
          toolName: a.toolName,
          summary: a.summary,
          riskLevel: a.riskLevel,
          fenceToken: a.fenceToken,
        })),
      },
      usage: {
        tokensIn,
        tokensOut,
        cacheRead,
        cacheWrite,
        totalTokens,
        cacheHitRate,
        costUsd: rawCostUsd ?? null,
        costQuality:
          pricedCount > 0
            ? unpricedCount > 0
              ? "approximate"
              : "exact"
            : "unknown",
        pricedCount,
        unpricedCount,
        byProvider: usage?.byProvider ?? {},
        topModels: Array.isArray(usage?.topModels)
          ? usage.topModels
          : Object.values(usage?.byModel ?? {}).slice(0, 6),
      },
      quotas: {
        lowestRemainingPct,
        rateLimitedCount,
        items: quotaList,
      },
      headline: {
        en: `${counts.total} sessions · ${pendingAsks.length} pending approvals · ${totalTokens} tokens`,
        zh: `共 ${counts.total} 个会话 · ${pendingAsks.length} 项待审批 · 消耗 ${totalTokens} tokens`,
      },
    };

    latestHandoverReceipt = rawReceipt;
    onEvent?.("receipt.handover", rawReceipt);

    return privacyMode ? applyPrivacyMask(rawReceipt, true) : rawReceipt;
  }

  function getHudSnapshot({ privacyMode } = {}) {
    const snap = latestHudSnapshot ?? buildHudSnapshot();
    const shouldMask =
      typeof privacyMode === "boolean"
        ? privacyMode
        : Boolean(snap.privacyMode || currentSettings.privacyMode);
    return shouldMask ? applyPrivacyMask(snap, true) : snap;
  }

  function getStageState({ privacyMode, now } = {}) {
    const snap = stageEngine.getSnapshot(now);
    const shouldMask =
      typeof privacyMode === "boolean"
        ? privacyMode
        : Boolean(currentSettings.privacyMode);
    return shouldMask ? applyPrivacyMask(snap, true) : snap;
  }

  function getHandoverReceipt({ privacyMode } = {}) {
    const receipt = latestHandoverReceipt ?? buildAwayHandoverSummary();
    const shouldMask =
      typeof privacyMode === "boolean"
        ? privacyMode
        : Boolean(receipt.privacyMode || currentSettings.privacyMode);
    return shouldMask ? applyPrivacyMask(receipt, true) : receipt;
  }

  function onToolEvent(evt, now) {
    return stageEngine.onToolEvent(evt, now);
  }

  function onApprovalAsk(ask, now) {
    return stageEngine.onApprovalAsk(ask, now);
  }

  function onApprovalResolved(evt, now) {
    return stageEngine.onApprovalResolved(evt, now);
  }

  function patPet(petId, now) {
    return stageEngine.patPet(petId, now);
  }

  function tick(now) {
    return stageEngine.tick(now);
  }

  return Object.freeze({
    stageEngine,
    setLocale,
    buildHudSnapshot,
    handleMcpSendMessage,
    setFocusShield,
    buildAwayHandoverSummary,
    getHudSnapshot,
    getStageState,
    getHandoverReceipt,
    onToolEvent,
    onApprovalAsk,
    onApprovalResolved,
    patPet,
    tick,
  });
}

let activeController = null;

export default definePlugin(MANIFEST, {
  async activate(ctx) {
    activeController = createHudStageController({
      locale: ctx?.i18n?.locale ?? "en",
    });

    // Best-effort initial hydration from host RPC when handlers are wired
    try {
      const sessionsRes = await ctx.sessions.list({});
      const approvalsRes = await ctx.approvals.list({ status: "pending" });
      const sessions = Array.isArray(sessionsRes)
        ? sessionsRes
        : Array.isArray(sessionsRes?.sessions)
          ? sessionsRes.sessions
          : [];
      const asks = Array.isArray(approvalsRes)
        ? approvalsRes
        : Array.isArray(approvalsRes?.asks)
          ? approvalsRes.asks
          : [];
      const snapshot = activeController.buildHudSnapshot({ sessions, asks });
      await ctx.ui.postPanelSnapshot({
        pluginId: MANIFEST.id,
        hudMode: snapshot.hudMode,
        counts: snapshot.counts,
        stageIdleReady: snapshot.stage.idleReady,
      });
    } catch {
      // Host may not have live handlers attached yet during unit startup
    }

    return {
      buildHudSnapshot: (payload = {}) => activeController.buildHudSnapshot(payload),
      handleMcpSendMessage: (evt = {}) => activeController.handleMcpSendMessage(evt),
      setFocusShield: (payload = {}) => activeController.setFocusShield(payload),
      buildAwayHandoverSummary: (payload = {}) =>
        activeController.buildAwayHandoverSummary(payload),
      getHudSnapshot: (options = {}) => activeController.getHudSnapshot(options),
      getStageState: (options = {}) => activeController.getStageState(options),
      getHandoverReceipt: (options = {}) => activeController.getHandoverReceipt(options),
    };
  },

  async deactivate() {
    activeController = null;
  },
});
