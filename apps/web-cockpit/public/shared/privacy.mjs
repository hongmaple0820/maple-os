/**
 * @fileoverview Deterministic client/shared privacy masking utilities for Magpie Deck.
 * Masks `projectPath`, `accountEmail`, `costUsd`, and raw arguments cleanly.
 */

export function maskPath(rawPath, kind = "proj") {
  if (typeof rawPath !== "string" || rawPath.trim().length === 0) {
    return `~/${kind}/***`;
  }
  return `~/${kind}/***`;
}

export function maskEmail(rawEmail) {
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

export function maskCost(_value) {
  return "$**.**";
}

export function maskPrivacyValue(field, value) {
  const key = String(field ?? "").toLowerCase();
  if (key.includes("email") || key === "accountid") {
    return typeof value === "string" && value.includes("@")
      ? maskEmail(value)
      : key.includes("email")
        ? maskEmail(value)
        : value;
  }
  if (key.includes("worktree")) {
    return maskPath(value, "worktree");
  }
  if (key.includes("path") || key === "folder" || key === "cwd") {
    return maskPath(value, "proj");
  }
  if (key.includes("cost") || key === "usd") {
    return maskCost(value);
  }
  if (key === "rawarguments" || key === "rawargs") {
    return "***";
  }
  return "***";
}

function cloneValue(data) {
  if (typeof structuredClone === "function") {
    return structuredClone(data);
  }
  return JSON.parse(JSON.stringify(data));
}

function maskSession(session) {
  if (!session || typeof session !== "object") return session;
  const masked = {
    ...session,
    projectPath: maskPath(session.projectPath, "proj"),
  };
  if (session.folder !== undefined) {
    masked.folder = maskPath(session.folder, "proj");
  }
  if (session.worktreePath !== undefined && session.worktreePath !== null) {
    masked.worktreePath = maskPath(session.worktreePath, "worktree");
  }
  if (session.accountEmail !== undefined) {
    masked.accountEmail = maskEmail(session.accountEmail);
  }
  if (session.tokens24h && typeof session.tokens24h === "object") {
    masked.tokens24h = {
      ...session.tokens24h,
      costUsd: maskCost(session.tokens24h.costUsd),
    };
  }
  return masked;
}

function maskAsk(ask) {
  if (!ask || typeof ask !== "object") return ask;
  return {
    ...ask,
    ...(ask.projectPath !== undefined
      ? { projectPath: maskPath(ask.projectPath, "proj") }
      : {}),
    ...(ask.rawArguments !== undefined ? { rawArguments: "***" } : {}),
  };
}

function maskQuotaEntry(entry) {
  if (!entry || typeof entry !== "object") return entry;
  const next = { ...entry };
  if (next.accountEmail !== undefined) {
    next.accountEmail = maskEmail(next.accountEmail);
  }
  if (typeof next.accountId === "string" && next.accountId.includes("@")) {
    next.accountId = maskEmail(next.accountId);
  }
  return next;
}

function maskUsageSummary(usage) {
  if (!usage || typeof usage !== "object") return usage;
  const next = { ...usage };
  if ("knownCostUsd" in next) next.knownCostUsd = maskCost(next.knownCostUsd);
  if ("totalCostUsd" in next) next.totalCostUsd = maskCost(next.totalCostUsd);
  if ("costUsd" in next) next.costUsd = maskCost(next.costUsd);
  if ("cacheSavedUsd" in next) next.cacheSavedUsd = maskCost(next.cacheSavedUsd);
  if (next.cost && typeof next.cost === "object") {
    next.cost = {
      ...next.cost,
      ...("knownCostUsd" in next.cost
        ? { knownCostUsd: maskCost(next.cost.knownCostUsd) }
        : {}),
      ...("totalCostUsd" in next.cost
        ? { totalCostUsd: maskCost(next.cost.totalCostUsd) }
        : {}),
      ...("usd" in next.cost ? { usd: maskCost(next.cost.usd) } : {}),
      ...("cacheSavedUsd" in next.cost
        ? { cacheSavedUsd: maskCost(next.cost.cacheSavedUsd) }
        : {}),
    };
  }
  if (next.byProvider && typeof next.byProvider === "object") {
    const maskedProviders = {};
    for (const [k, v] of Object.entries(next.byProvider)) {
      maskedProviders[k] = {
        ...v,
        ...("knownCostUsd" in v ? { knownCostUsd: maskCost(v.knownCostUsd) } : {}),
        ...("costUsd" in v ? { costUsd: maskCost(v.costUsd) } : {}),
      };
    }
    next.byProvider = maskedProviders;
  }
  return next;
}

/**
 * Deterministically mask sensitive fields (`projectPath`, `accountEmail`, `costUsd`, `rawArguments`)
 * when `privacyMode` is enabled.
 *
 * @template T
 * @param {T} data
 * @param {boolean} [privacyMode=true]
 * @returns {T}
 */
export function applyPrivacyMask(data, privacyMode = true) {
  if (!privacyMode || !data || typeof data !== "object") return data;
  const copy = cloneValue(data);
  copy.privacyMode = true;

  if (copy.accountEmail !== undefined) {
    copy.accountEmail = maskEmail(copy.accountEmail);
  }
  if (copy.projectPath !== undefined) {
    copy.projectPath = maskPath(copy.projectPath, "proj");
  }
  if (copy.costUsd !== undefined) {
    copy.costUsd = maskCost(copy.costUsd);
  }

  if (Array.isArray(copy.sessions)) {
    copy.sessions = copy.sessions.map(maskSession);
  } else if (copy.sessions && typeof copy.sessions === "object") {
    if (Array.isArray(copy.sessions.reviewItems)) {
      copy.sessions.reviewItems = copy.sessions.reviewItems.map((item) => ({
        ...item,
        ...(item.projectPath !== undefined
          ? { projectPath: maskPath(item.projectPath, "proj") }
          : {}),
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
      ...(p.projectPath !== undefined
        ? { projectPath: maskPath(p.projectPath, "proj") }
        : {}),
    }));
  }

  return copy;
}
