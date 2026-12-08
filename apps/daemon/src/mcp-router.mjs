/**
 * @fileoverview Backward-compatible 10-tool MCP router for @magpie-deck/daemon.
 * Strictly isolated inside MAGPIE_DECK_HOME (zero external agent/provider config interference).
 */

import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { MCP_TOOL_NAMES, validateMcpToolCall } from "@magpie-deck/contracts";

const SUPPORTED_START_CLIENTS = new Set([
  "claude",
  "claude-code",
  "codex",
  "opencode",
  "mimocode",
  "gemini",
  "qwen",
]);

const MAX_PERSISTED_MESSAGES = 500;

export const DEFAULT_HUD_SETTINGS = Object.freeze({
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
  intel: {
    enabled: true,
  },
});

/**
 * Structured error thrown by MCP router for HTTP status mapping (400 / 404).
 */
export class McpRouterError extends Error {
  /**
   * @param {string} message
   * @param {{ statusCode?: number, code?: string, details?: string[] }} [options]
   */
  constructor(message, { statusCode = 400, code = "MCP_ERROR", details = [] } = {}) {
    super(message);
    this.name = "McpRouterError";
    this.statusCode = statusCode;
    this.code = code;
    this.details = details;
  }
}

function atomicWriteJson(filePath, data) {
  const dir = path.dirname(filePath);
  mkdirSync(dir, { recursive: true });
  const tmpPath = `${filePath}.tmp-${process.pid}-${Math.random().toString(16).slice(2, 10)}`;
  writeFileSync(tmpPath, `${JSON.stringify(data, null, 2)}\n`, "utf8");
  renameSync(tmpPath, filePath);
}

function readJsonSafe(filePath, fallback) {
  if (!existsSync(filePath)) return fallback;
  try {
    return JSON.parse(readFileSync(filePath, "utf8"));
  } catch {
    return fallback;
  }
}

function cloneDefaultSettings() {
  return {
    ...DEFAULT_HUD_SETTINGS,
    intel: { ...DEFAULT_HUD_SETTINGS.intel },
  };
}

/**
 * Create the MCP tool router bound to daemon core subsystems and isolated homeDir.
 *
 * @param {{
 *   homeDir: string,
 *   environmentId: string,
 *   hostLabel?: string,
 *   truthEngine: import("@magpie-deck/core").TruthEngine,
 *   usageLedger: import("@magpie-deck/core").UsageLedger,
 *   quotaSourcesProvider?: () => Array<object>,
 *   intelProvider?: (section: "resets" | "briefing" | "deals", args: object) => Promise<object> | object,
 *   onEvent?: (eventName: string, payload: unknown) => void,
 * }} options
 */
export function createMcpRouter({
  homeDir,
  environmentId,
  hostLabel = os.hostname() || "localhost",
  truthEngine,
  usageLedger,
  quotaSourcesProvider,
  intelProvider,
  onEvent,
}) {
  if (!homeDir || !environmentId || !truthEngine || !usageLedger) {
    throw new TypeError("createMcpRouter requires homeDir, environmentId, truthEngine, and usageLedger");
  }

  const settingsPath = path.join(homeDir, "hud-settings.json");
  const messagesPath = path.join(homeDir, "mcp-messages.json");

  function loadSettings() {
    const saved = readJsonSafe(settingsPath, null);
    if (!saved || typeof saved !== "object" || Array.isArray(saved)) {
      return cloneDefaultSettings();
    }
    return {
      ...cloneDefaultSettings(),
      ...saved,
      intel: {
        ...DEFAULT_HUD_SETTINGS.intel,
        ...(saved.intel && typeof saved.intel === "object" ? saved.intel : {}),
      },
    };
  }

  function saveSettings(patch) {
    const current = loadSettings();
    const next = {
      ...current,
      ...patch,
      intel: {
        ...current.intel,
        ...(patch.intel && typeof patch.intel === "object" ? patch.intel : {}),
      },
    };
    atomicWriteJson(settingsPath, next);
    return next;
  }

  function loadMessagesMap() {
    const arr = readJsonSafe(messagesPath, []);
    const map = new Map();
    if (Array.isArray(arr)) {
      for (const item of arr) {
        if (item && typeof item.id === "string") {
          map.set(item.id, item);
        }
      }
    }
    return map;
  }

  function persistMessage(msg) {
    const map = loadMessagesMap();
    map.set(msg.id, msg);
    const items = [...map.values()];
    const bounded = items.length > MAX_PERSISTED_MESSAGES
      ? items.slice(items.length - MAX_PERSISTED_MESSAGES)
      : items;
    atomicWriteJson(messagesPath, bounded);
    return msg;
  }

  function getMessageById(id) {
    return loadMessagesMap().get(id) ?? null;
  }

  function readLocalQuotaSources() {
    if (typeof quotaSourcesProvider === "function") {
      return quotaSourcesProvider();
    }
    const localQuotasFile = path.join(homeDir, "quotas.json");
    const parsed = readJsonSafe(localQuotasFile, null);
    if (Array.isArray(parsed)) return parsed;
    if (parsed && Array.isArray(parsed.sources)) return parsed.sources;
    return [];
  }

  async function resolveIntel(section, args) {
    const settings = loadSettings();
    const enabled = settings.intel?.enabled !== false;
    const now = Date.now();
    if (typeof intelProvider === "function") {
      const custom = await intelProvider(section, args);
      if (custom && typeof custom === "object") {
        return { at: now, enabled, ...custom };
      }
    }
    return {
      at: now,
      enabled,
      offline: true,
      providersHealth: [],
    };
  }

  /**
   * Invoke a validated MCP tool and return its backward-compatible JSON payload.
   * @param {string} toolName
   * @param {Record<string, unknown>} [rawArgs={}]
   */
  async function invoke(toolName, rawArgs = {}) {
    if (typeof toolName !== "string" || !MCP_TOOL_NAMES.includes(toolName)) {
      throw new McpRouterError(`Unknown MCP tool: ${String(toolName)}`, {
        statusCode: 404,
        code: "UNKNOWN_MCP_TOOL",
      });
    }

    const validation = validateMcpToolCall(toolName, rawArgs);
    if (!validation.ok) {
      throw new McpRouterError(validation.errors.join("; "), {
        statusCode: 400,
        code: "INVALID_MCP_ARGS",
        details: validation.errors,
      });
    }

    const args = validation.value.args;
    const now = Date.now();

    switch (toolName) {
      case "list_sessions": {
        const sessions = truthEngine.listSessions().map((s) => ({
          ...s,
          folder: s.projectPath,
          reachable: s.originMode === "managed-deck" || s.phase === "running" || s.phase === "waiting",
        }));
        const startFolders = [];
        const seenFolders = new Set();
        for (const s of sessions) {
          if (s.projectPath && !seenFolders.has(s.projectPath)) {
            seenFolders.add(s.projectPath);
            startFolders.push(s.projectPath);
          }
        }
        return {
          sessions,
          startFolders,
          environmentId,
        };
      }

      case "send_message": {
        const id = `msg_${randomUUID()}`;
        let recipient = typeof args.to === "string" && args.to.trim().length > 0
          ? args.to.trim()
          : null;

        if (!recipient && typeof args.reply_to === "string" && args.reply_to.trim().length > 0) {
          const prev = getMessageById(args.reply_to.trim());
          if (prev) {
            recipient = prev.from || prev.to || prev.sessionId || null;
          }
        }

        if (!recipient) {
          const refused = persistMessage({
            id,
            state: "refused",
            reason: "Missing recipient session id (`to` or valid `reply_to`)",
            to: null,
            replyTo: args.reply_to ?? null,
            text: args.text,
            answer: null,
            createdAt: now,
            updatedAt: now,
          });
          return {
            id: refused.id,
            state: refused.state,
            reason: refused.reason,
            to: refused.to,
            createdAt: refused.createdAt,
          };
        }

        const record = persistMessage({
          id,
          state: "queued",
          to: recipient,
          replyTo: args.reply_to ?? null,
          text: args.text,
          answer: null,
          createdAt: now,
          updatedAt: now,
        });
        onEvent?.("message.sent", {
          id: record.id,
          state: record.state,
          to: record.to,
          createdAt: record.createdAt,
        });
        return {
          id: record.id,
          state: record.state,
          to: record.to,
          createdAt: record.createdAt,
        };
      }

      case "start_session": {
        const clientRaw = String(args.client).trim().toLowerCase();
        const msgId = `msg_${randomUUID()}`;

        if (!SUPPORTED_START_CLIENTS.has(clientRaw)) {
          const refused = {
            id: msgId,
            state: "refused",
            reason: `Unsupported client "${args.client}"`,
            client: clientRaw,
            folder: null,
            createdAt: now,
          };
          persistMessage({
            ...refused,
            answer: null,
            updatedAt: now,
          });
          return refused;
        }

        const sessionId = `sess_${randomUUID().replace(/-/g, "").slice(0, 16)}`;
        const folder =
          !args.withoutFolder && typeof args.folder === "string" && args.folder.trim().length > 0
            ? args.folder.trim()
            : path.join(homeDir, "tasks", sessionId);

        const title =
          typeof args.text === "string" && args.text.trim().length > 0
            ? args.text.trim().slice(0, 80)
            : `${clientRaw} session`;

        const upserted = truthEngine.upsertSession({
          id: sessionId,
          environmentId,
          hostLabel,
          client: clientRaw,
          originMode: "managed-deck",
          title,
          projectPath: folder,
          phase: "running",
          presence: "online",
          source: {
            kind: "registry",
            verified: true,
            seq: 1,
            observedAt: now,
          },
        });

        persistMessage({
          id: msgId,
          sessionId,
          state: "started",
          client: clientRaw,
          folder,
          text: args.text ?? null,
          answer: null,
          createdAt: now,
          updatedAt: now,
        });

        onEvent?.("session.updated", upserted.session);

        return {
          id: msgId,
          sessionId,
          state: "started",
          client: clientRaw,
          folder,
          createdAt: now,
        };
      }

      case "get_message": {
        const msg = getMessageById(args.id);
        if (!msg) {
          return {
            id: args.id,
            state: "unknown",
            answer: null,
          };
        }
        return {
          id: msg.id,
          state: msg.state,
          answer: msg.answer ?? null,
          ...(msg.to !== undefined ? { to: msg.to } : {}),
          ...(msg.sessionId !== undefined ? { sessionId: msg.sessionId } : {}),
          ...(msg.client !== undefined ? { client: msg.client } : {}),
          ...(msg.folder !== undefined ? { folder: msg.folder } : {}),
          ...(msg.reason !== undefined ? { reason: msg.reason } : {}),
          createdAt: msg.createdAt,
          updatedAt: msg.updatedAt,
        };
      }

      case "list_quotas": {
        const rawSources = readLocalQuotaSources();
        const arbitrated = usageLedger.arbitrateQuotas(rawSources);
        const clients = [];
        const providers = [];
        let knownCount = 0;
        let unknownCount = 0;

        for (const item of arbitrated) {
          if (item.status === "unknown" || item.remainingPct === null) {
            unknownCount += 1;
          } else {
            knownCount += 1;
          }
          if (item.provider === "claude" || item.provider === "codex") {
            clients.push({
              client: item.provider,
              accountId: item.accountId,
              sourceKind: item.sourceKind,
              observedAt: item.observedAt,
              remainingPct: item.remainingPct,
              usedPct: item.usedPct,
              status: item.status,
              resetAt: item.resetAt,
            });
          } else {
            providers.push(item);
          }
        }

        return {
          clients,
          providers,
          providerTotals: {
            total: providers.length,
            knownCount,
            unknownCount,
          },
        };
      }

      case "get_usage_summary": {
        const period = args.period ?? "24h";
        const summary = usageLedger.summarizeUsage({ period });
        const topModels = Object.values(summary.byModel)
          .sort((a, b) => b.tokensIn + b.tokensOut - (a.tokensIn + a.tokensOut))
          .slice(0, 6);

        return {
          period: summary.period,
          source: "magpie-deck-ledger",
          totals: {
            tokensIn: summary.tokensIn,
            tokensOut: summary.tokensOut,
            cacheRead: summary.cacheRead,
            cacheWrite: summary.cacheWrite,
            totalTokens: summary.totalTokens,
            entryCount: summary.entryCount,
          },
          cost: {
            knownCostUsd: summary.knownCostUsd,
            totalCostUsd: summary.totalCostUsd,
            pricedCount: summary.pricedCount,
            unpricedCount: summary.unpricedCount,
          },
          health: {
            status: "ok",
            pricedCount: summary.pricedCount,
            unpricedCount: summary.unpricedCount,
          },
          byProvider: summary.byProvider,
          topModels,
          recommendations: [],
        };
      }

      case "update_hud_settings": {
        const hasPatch = Object.keys(args).length > 0;
        const settings = hasPatch ? saveSettings(args) : loadSettings();
        return {
          updated: hasPatch,
          settings,
        };
      }

      case "get_reset_radar": {
        const snap = await resolveIntel("resets", args);
        const filterProvider = args.provider && args.provider !== "all" ? args.provider : null;
        const allProviders = Array.isArray(snap.providers) ? snap.providers : [];
        const providers = filterProvider
          ? allProviders.filter((p) => p?.provider === filterProvider)
          : allProviders;
        const health = Array.isArray(snap.providersHealth)
          ? snap.providersHealth.filter((h) => ["aihot", "si-reset", "vendor-status"].includes(h?.id))
          : [];

        return {
          at: snap.at,
          enabled: snap.enabled,
          offline: Boolean(snap.offline),
          pendingCount: Number(snap.pendingCount ?? 0),
          agreedCount: Number(snap.agreedCount ?? 0),
          providers,
          providersHealth: health,
        };
      }

      case "get_ai_briefing": {
        const snap = await resolveIntel("briefing", args);
        const sec = args.section ?? "all";
        const q = typeof args.query === "string" ? args.query.trim().toLowerCase() : "";
        const match = (item) =>
          !q ||
          `${item?.title ?? ""} ${item?.summary ?? ""} ${item?.sources ?? ""}`
            .toLowerCase()
            .includes(q);

        const hotTopics = Array.isArray(snap.hotTopics) ? snap.hotTopics.filter(match) : [];
        const hn = Array.isArray(snap.hn) ? snap.hn.filter(match) : [];
        const hf = Array.isArray(snap.hf) ? snap.hf.filter(match) : [];
        const health = Array.isArray(snap.providersHealth)
          ? snap.providersHealth.filter((h) => ["aihot", "hn", "hf"].includes(h?.id))
          : [];

        return {
          at: snap.at,
          enabled: snap.enabled,
          fallbackActive: Boolean(snap.fallbackActive),
          hotTopics: sec === "all" || sec === "hot" ? hotTopics : undefined,
          daily: sec === "all" || sec === "daily" ? (snap.daily ?? null) : undefined,
          hn: sec === "all" || sec === "hn" ? hn : undefined,
          hf: sec === "all" || sec === "hf" ? hf : undefined,
          providersHealth: health,
        };
      }

      case "get_free_token_deals": {
        const snap = await resolveIntel("deals", args);
        const freeModels = Array.isArray(snap.freeModels) ? snap.freeModels : [];
        const communityDeals = Array.isArray(snap.communityDeals) ? snap.communityDeals : [];
        const localChannels = Array.isArray(snap.localChannels) ? snap.localChannels : [];
        const health = Array.isArray(snap.providersHealth)
          ? snap.providersHealth.filter((h) => ["openrouter", "aihot"].includes(h?.id))
          : [];

        return {
          at: snap.at,
          enabled: snap.enabled,
          freeCount: Number(snap.freeCount ?? freeModels.length),
          freeModels,
          communityDeals,
          localChannels,
          providersHealth: health,
        };
      }

      default:
        throw new McpRouterError(`Unknown MCP tool: ${toolName}`, {
          statusCode: 404,
          code: "UNKNOWN_MCP_TOOL",
        });
    }
  }

  return Object.freeze({
    invoke,
    loadSettings,
    getMessageById,
    supportedTools: MCP_TOOL_NAMES,
  });
}
