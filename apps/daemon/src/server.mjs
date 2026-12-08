/**
 * @fileoverview Local HTTP + SSE control plane for @magpie-deck/daemon (magpie-deckd).
 * Zero external runtime dependencies; built on Node.js >= 22 `node:http` and `@magpie-deck/core`.
 */

import { randomBytes, timingSafeEqual } from "node:crypto";
import { readFileSync } from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { MCP_TOOL_NAMES } from "@magpie-deck/contracts";
import { normalizeLocale, t } from "@magpie-deck/i18n";
import {
  HonestyViolationError,
  MeshSessionAuth,
  createApprovalGate,
  createMeshNode,
  createPluginHost,
  createStorage,
  createTruthEngine,
  createUsageLedger,
} from "@magpie-deck/core";
import { createHudStageController } from "@magpie-deck/plugin-hud-stage";
import { createImBusService } from "@magpie-deck/plugin-im-bus";
import { createWorkbenchService } from "@magpie-deck/plugin-t3-workbench";
import { createWearableBridgeService } from "@magpie-deck/plugin-wearable-bridge";
import { resolveStaticAsset } from "@magpie-deck/web-cockpit";
import {
  DEFAULT_DAEMON_CAPABILITIES,
  acquireDaemonLock,
  releaseDaemonLock,
  resolveDeckHome,
  sha256Hex,
} from "./lock.mjs";
import { McpRouterError, createMcpRouter } from "./mcp-router.mjs";

export function isTailscaleIpv4(ip) {
  if (typeof ip !== "string") return false;
  const parts = ip.split(".");
  if (parts.length !== 4) return false;
  const nums = parts.map((p) => Number(p));
  if (nums.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) return false;
  // Carrier-Grade NAT / Tailscale 100.64.0.0/10
  return nums[0] === 100 && nums[1] >= 64 && nums[1] <= 127;
}

export function collectNetworkInfo({ host = "127.0.0.1", port, environmentId, hostName, token } = {}) {
  const ifaces = os.networkInterfaces();
  const addresses = [];
  const seenIps = new Set();

  for (const [iface, entries] of Object.entries(ifaces)) {
    if (!Array.isArray(entries)) continue;
    for (const entry of entries) {
      if (!entry || entry.internal) continue;
      if (entry.family !== "IPv4" && entry.family !== 4) continue;
      const ip = entry.address;
      if (!ip || ip.startsWith("127.") || ip.startsWith("169.254.") || seenIps.has(ip)) continue;
      seenIps.add(ip);
      addresses.push({
        iface,
        ip,
        kind: isTailscaleIpv4(ip) ? "tailscale" : "lan",
      });
    }
  }

  addresses.sort((a, b) => {
    if (a.kind === b.kind) return a.ip.localeCompare(b.ip);
    return a.kind === "tailscale" ? -1 : 1;
  });

  const mobileUrls = [];
  if (Number.isInteger(port) && port > 0) {
    const suffix = token ? `/#token=${token}` : "/";
    for (const addr of addresses) {
      const urlBase = `http://${addr.ip}:${port}`;
      mobileUrls.push({
        kind: addr.kind,
        iface: addr.iface,
        label: addr.kind === "tailscale" ? `Tailscale (${addr.ip})` : `LAN (${addr.iface}: ${addr.ip})`,
        baseUrl: urlBase,
        cockpitUrl: `${urlBase}${suffix}`,
      });
    }
    const adbBase = `http://127.0.0.1:${port}`;
    mobileUrls.push({
      kind: "adb",
      iface: "loopback",
      label: "ADB USB Reverse (127.0.0.1)",
      baseUrl: adbBase,
      cockpitUrl: `${adbBase}${suffix}`,
    });
  }

  return {
    ok: true,
    host,
    port,
    environmentId,
    hostName,
    addresses,
    mobileUrls,
  };
}

export const DAEMON_VERSION = "0.1.0";
export const BRIDGE_PROTOCOL_VERSION = 1;
const MAX_JSON_BODY_BYTES = 1024 * 1024; // 1 MiB

// Canonical WHATWG Fetch restricted ports that `fetch()` rejects with `Error: bad port`.
// Windows dynamic ephemeral range (e.g. 1024..15000) overlaps several of these.
export const WHATWG_BAD_PORTS = new Set([
  1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79,
  87, 95, 101, 102, 103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137,
  139, 143, 161, 179, 389, 427, 465, 512, 513, 514, 515, 526, 530, 531, 532,
  540, 548, 554, 556, 563, 587, 601, 636, 989, 990, 993, 995, 1719, 1720, 1723,
  2049, 3659, 4045, 5060, 5061, 6000, 6566, 6665, 6666, 6667, 6668, 6669, 6697,
  10080,
]);

export function isFetchSafePort(port) {
  return Number.isInteger(port) && port > 0 && port <= 65535 && !WHATWG_BAD_PORTS.has(port);
}

function listenOnce(server, port, host) {
  return new Promise((resolve, reject) => {
    const onErr = (err) => {
      server.removeListener("listening", onListen);
      reject(err);
    };
    const onListen = () => {
      server.removeListener("error", onErr);
      const addr = server.address();
      resolve(typeof addr === "object" && addr ? addr.port : port);
    };
    server.once("error", onErr);
    server.once("listening", onListen);
    server.listen(port, host);
  });
}

function closeServer(server) {
  return new Promise((resolve) => {
    server.closeAllConnections?.();
    server.close(() => resolve());
  });
}

/**
 * Listen on `host:port`, automatically closing & re-binding when `port === 0`
 * hits a WHATWG Fetch restricted port (`BAD_PORTS`).
 */
export async function listenAvoidingBadPorts(
  server,
  { host = "127.0.0.1", port = 0, maxAttempts = 32, isSafePort = isFetchSafePort } = {},
) {
  if (port !== 0) {
    return listenOnce(server, port, host);
  }
  for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
    const boundPort = await listenOnce(server, 0, host);
    if (isSafePort(boundPort)) {
      return boundPort;
    }
    if (attempt < maxAttempts) {
      await closeServer(server);
    }
  }
  const finalAddr = server.address();
  return typeof finalAddr === "object" && finalAddr ? finalAddr.port : 0;
}

function sendJson(res, statusCode, payload) {
  if (res.writableEnded || res.destroyed) return;
  const body = JSON.stringify(payload);
  res.writeHead(statusCode, {
    "Content-Type": "application/json; charset=utf-8",
    "Content-Length": Buffer.byteLength(body, "utf8"),
    "Cache-Control": "no-store",
  });
  res.end(body);
}

function readJsonBody(req, maxBytes = MAX_JSON_BODY_BYTES) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let total = 0;
    let settled = false;

    req.on("data", (chunk) => {
      if (settled) return;
      total += chunk.length;
      if (total > maxBytes) {
        settled = true;
        const err = new Error(`Request body exceeds ${maxBytes} bytes limit`);
        err.statusCode = 413;
        err.code = "PAYLOAD_TOO_LARGE";
        reject(err);
        return;
      }
      chunks.push(chunk);
    });

    req.on("end", () => {
      if (settled) return;
      settled = true;
      if (chunks.length === 0) {
        resolve({});
        return;
      }
      const raw = Buffer.concat(chunks).toString("utf8").trim();
      if (raw.length === 0) {
        resolve({});
        return;
      }
      try {
        const parsed = JSON.parse(raw);
        resolve(parsed);
      } catch {
        const err = new Error("Malformed JSON request body");
        err.statusCode = 400;
        err.code = "INVALID_JSON";
        reject(err);
      }
    });

    req.on("error", (err) => {
      if (settled) return;
      settled = true;
      reject(err);
    });
  });
}

function extractRequestToken(req) {
  const auth = req.headers.authorization;
  if (typeof auth === "string") {
    const match = /^Bearer\s+(.+)$/i.exec(auth.trim());
    if (match && match[1]) {
      return match[1].trim();
    }
  }
  const headerToken = req.headers["x-magpie-token"];
  if (typeof headerToken === "string" && headerToken.trim().length > 0) {
    return headerToken.trim();
  }
  return null;
}

function isTokenMatch(candidate, expectedDigestBuf) {
  if (typeof candidate !== "string" || candidate.length === 0) return false;
  const candidateDigestBuf = Buffer.from(sha256Hex(candidate), "hex");
  if (candidateDigestBuf.length !== expectedDigestBuf.length) return false;
  return timingSafeEqual(candidateDigestBuf, expectedDigestBuf);
}

/**
 * Start the Magpie Deck microkernel daemon with atomic lock, token auth,
 * periodic WAL checkpoints, SSE stream, and all control-plane endpoints.
 *
 * @param {{
 *   homeDir?: string,
 *   host?: string,
 *   port?: number,
 *   wsPort?: number,
 *   token?: string,
 *   locale?: string,
 *   walCheckpointIntervalMs?: number,
 *   priceBook?: object,
 *   quotaSourcesProvider?: () => Array<object>,
 *   intelProvider?: (section: "resets" | "briefing" | "deals", args: object) => Promise<object> | object,
 * }} [options]
 */
export async function startDaemon({
  homeDir,
  host = "127.0.0.1",
  port = 0,
  wsPort = 0,
  token,
  locale = "en",
  walCheckpointIntervalMs = 60_000,
  priceBook = {},
  quotaSourcesProvider,
  intelProvider,
} = {}) {
  const normLocale = normalizeLocale(locale);
  const resolvedHome = resolveDeckHome(homeDir);
  const hostName = os.hostname() || "localhost";
  const startedAt = Date.now();
  const startedPerf = performance.now();

  const dbPath = path.join(resolvedHome, "deck.sqlite");
  const storage = createStorage(dbPath);
  const truthEngine = createTruthEngine({ storage });
  const approvalGate = createApprovalGate({ storage });
  const usageLedger = createUsageLedger({ storage, priceBook });
  const meshNode = createMeshNode({ homeDir: resolvedHome, storage });
  const meshAuth = new MeshSessionAuth(meshNode);
  const pluginHost = createPluginHost({ locale: normLocale });

  const environmentId = meshNode.identity.environmentId;
  const effectiveToken =
    typeof token === "string" && token.trim().length > 0
      ? token.trim()
      : randomBytes(32).toString("hex");
  const expectedTokenDigest = Buffer.from(sha256Hex(effectiveToken), "hex");

  /** @type {Set<import("node:http").ServerResponse>} */
  const sseClients = new Set();
  /** @type {Map<string, { clientPlugin: string, connectedAt: number, lastSeenAt: number, toolCalls: number, lastTool?: string }>} */
  const bridgeClients = new Map();

  function listBridgeClients() {
    return [...bridgeClients.values()];
  }

  function broadcastEvent(eventName, data) {
    if (sseClients.size === 0) return;
    const frame = `event: ${eventName}\ndata: ${JSON.stringify(data)}\n\n`;
    for (const clientRes of [...sseClients]) {
      if (clientRes.destroyed || clientRes.writableEnded) {
        sseClients.delete(clientRes);
        continue;
      }
      try {
        clientRes.write(frame);
      } catch {
        sseClients.delete(clientRes);
      }
    }
  }

  let mcpRouter = null;

  const hudStage = createHudStageController({
    locale: normLocale,
    hostLabel: hostName,
  });

  // Strict lazy initialization: zero PTY/worktree allocation until `/api/workbench/*` is used
  let workbenchService = null;
  function getWorkbench() {
    if (!workbenchService) {
      workbenchService = createWorkbenchService();
    }
    return workbenchService;
  }

  let wearableBridge = null;
  function getWearableBridge() {
    if (!wearableBridge) {
      wearableBridge = createWearableBridgeService({
        truthEngine,
        approvalGate,
        collectQuotas,
        locale: normLocale,
      });
    }
    return wearableBridge;
  }

  let imBus = null;
  function getImBus() {
    if (!imBus) {
      imBus = createImBusService({
        storage,
        truthEngine,
        approvalGate,
        mcpRouter,
        broadcastEvent,
        onApprovalResolved: notifyApprovalResolved,
        locale: normLocale,
      });
    }
    return imBus;
  }

  async function notifyApprovalResolved(askBefore, result) {
    if (!result?.ok) return;
    broadcastEvent("ask.resolved", { ...result, environmentId });
    await syncHudStage({ broadcast: false });
    const parentSess = askBefore?.sessionId
      ? truthEngine.listSessions().find((s) => s.id === askBefore.sessionId)
      : null;
    hudStage.onApprovalResolved({
      askId: result.askId ?? askBefore?.askId,
      sessionId: askBefore?.sessionId,
      client: parentSess?.client,
      action: result.action,
    });
    broadcastStageAndHud();
  }

  async function collectQuotas() {
    if (!mcpRouter) return [];
    try {
      const q = await mcpRouter.invoke("list_quotas", {});
      return [...(q.clients ?? []), ...(q.providers ?? [])];
    } catch {
      return [];
    }
  }

  function broadcastStageAndHud() {
    const privacyMode = Boolean(mcpRouter?.loadSettings()?.privacyMode);
    const stageSnap = hudStage.getStageState({ privacyMode });
    const hudSnap = hudStage.getHudSnapshot({ privacyMode });
    broadcastEvent("stage.updated", stageSnap);
    broadcastEvent("hud.updated", { ...hudSnap, bridgeClients: listBridgeClients() });
  }

  async function syncHudStage({ broadcast = true } = {}) {
    const sessions = truthEngine.listSessions();
    const asks = approvalGate.listAsks();
    const usageSummary = usageLedger.summarizeUsage({ period: "24h" });
    const quotas = await collectQuotas();
    const settings = mcpRouter ? mcpRouter.loadSettings() : {};
    hudStage.buildHudSnapshot({
      sessions,
      asks,
      usageSummary,
      quotas,
      settings,
    });
    if (broadcast) {
      broadcastStageAndHud();
    }
  }

  mcpRouter = createMcpRouter({
    homeDir: resolvedHome,
    environmentId,
    hostLabel: hostName,
    truthEngine,
    usageLedger,
    quotaSourcesProvider,
    intelProvider,
    onEvent: (eventName, payload) => {
      broadcastEvent(eventName, payload);
      if (eventName === "message.sent" && payload) {
        const sessions = truthEngine.listSessions();
        const toSess = sessions.find((s) => s.id === payload.to);
        const fromSess = sessions.find(
          (s) => s.id !== payload.to && (s.phase === "running" || s.phase === "waiting"),
        );
        hudStage.handleMcpSendMessage({
          id: payload.id,
          fromSessionId: fromSess?.id,
          fromClient: fromSess?.client,
          fromHostLabel: fromSess?.hostLabel,
          toSessionId: payload.to,
          toClient: toSess?.client,
          toHostLabel: toSess?.hostLabel,
          now: payload.createdAt ?? Date.now(),
        });
        broadcastStageAndHud();
      } else if (eventName === "session.updated") {
        void syncHudStage({ broadcast: true });
      }
    },
  });

  await syncHudStage({ broadcast: false });

  const server = http.createServer(async (req, res) => {
    try {
      const method = (req.method ?? "GET").toUpperCase();
      const rawUrl = req.url ?? "/";
      const rawPathname = rawUrl.split("?")[0] || "/";
      const url = new URL(rawUrl, `http://${req.headers.host || `${host}:0`}`);
      const pathname = url.pathname;

      // Public liveness + Mesh handshake endpoints (mesh pairing exchange & challenge/verify are public)
      if (method === "GET" && pathname === "/health") {
        sendJson(res, 200, {
          ok: true,
          version: DAEMON_VERSION,
          pid: process.pid,
          environmentId,
          uptimeMs: Math.max(0, Math.round(performance.now() - startedPerf)),
        });
        return;
      }

      if ((method === "GET" || method === "HEAD") && pathname === "/favicon.ico") {
        res.writeHead(204, { "Cache-Control": "public, max-age=3600" });
        res.end();
        return;
      }

      const PUBLIC_MESH_AUTH_PATHS = new Set([
        "/api/mesh/pair/exchange",
        "/api/mesh/challenge",
        "/api/mesh/verify",
      ]);

      const MESH_TOKEN_ALLOWED_PATHS = new Set([
        "/api/mesh/snapshot",
        "/api/mesh/events",
        "/api/wearable/frame",
        "/api/wearable/decide",
      ]);

      // All /api/* endpoints require local IPC token (or valid Mesh token for peer endpoints)
      let meshSession = null;
      if (pathname.startsWith("/api/") && !PUBLIC_MESH_AUTH_PATHS.has(pathname)) {
        let candidate = extractRequestToken(req);
        if (!candidate && method === "GET" && (pathname === "/api/events" || pathname === "/api/mesh/events")) {
          const queryToken = url.searchParams.get("token");
          if (typeof queryToken === "string" && queryToken.trim().length > 0) {
            candidate = queryToken.trim();
          }
        }
        const ipcOk = isTokenMatch(candidate, expectedTokenDigest);
        const isMeshRoute =
          MESH_TOKEN_ALLOWED_PATHS.has(pathname) ||
          /^\/api\/mesh\/approvals\/[^/]+\/decide$/.test(pathname);
        if (!ipcOk && isMeshRoute && candidate) {
          meshSession = meshAuth.validateMeshToken(candidate);
        }
        if (!ipcOk && !meshSession) {
          sendJson(res, 401, {
            ok: false,
            code: "UNAUTHORIZED",
            error: t(normLocale, "daemon.ipcTokenRequired"),
          });
          return;
        }
      }

      // SSE event stream
      if (method === "GET" && pathname === "/api/events") {
        res.writeHead(200, {
          "Content-Type": "text/event-stream; charset=utf-8",
          "Cache-Control": "no-cache, no-transform",
          Connection: "keep-alive",
          "X-Accel-Buffering": "no",
        });
        sseClients.add(res);

        const cleanup = () => {
          sseClients.delete(res);
        };
        req.on("close", cleanup);
        res.on("close", cleanup);
        res.on("error", cleanup);

        res.write(
          `event: ready\ndata: ${JSON.stringify({
            ok: true,
            environmentId,
            version: DAEMON_VERSION,
            at: Date.now(),
          })}\n\n`,
        );
        return;
      }

      // Bridge handshake
      if (method === "POST" && pathname === "/api/bridge/handshake") {
        const body = await readJsonBody(req);
        if (
          body &&
          body.protocolVersion !== undefined &&
          body.protocolVersion !== BRIDGE_PROTOCOL_VERSION
        ) {
          sendJson(res, 400, {
            ok: false,
            code: "UNSUPPORTED_PROTOCOL_VERSION",
            error: `Unsupported bridge protocolVersion: ${String(body.protocolVersion)}`,
          });
          return;
        }
        const now = Date.now();
        const pluginName = String(body?.clientPlugin || "unknown-plugin").trim() || "unknown-plugin";
        const prev = bridgeClients.get(pluginName);
        bridgeClients.set(pluginName, {
          clientPlugin: pluginName,
          connectedAt: prev?.connectedAt ?? now,
          lastSeenAt: now,
          toolCalls: prev?.toolCalls ?? 0,
          ...(prev?.lastTool ? { lastTool: prev.lastTool } : {}),
        });
        broadcastEvent("bridge.updated", {
          bridgeClients: listBridgeClients(),
          at: now,
        });
        sendJson(res, 200, {
          ok: true,
          protocolVersion: BRIDGE_PROTOCOL_VERSION,
          daemonVersion: DAEMON_VERSION,
          environmentId,
          hostName,
          clientPlugin: body?.clientPlugin ?? null,
          capabilities: [...DEFAULT_DAEMON_CAPABILITIES],
          mcpTools: [...MCP_TOOL_NAMES],
          endpoints: {
            health: "/health",
            sse: "/api/events",
            mcpBase: "/api/mcp",
            approvals: "/api/approvals",
          },
        });
        return;
      }

      // 10 MCP tool proxy routes
      if (method === "POST" && pathname.startsWith("/api/mcp/")) {
        const rawTool = pathname.slice("/api/mcp/".length);
        let toolName = rawTool;
        try {
          toolName = decodeURIComponent(rawTool);
        } catch {
          sendJson(res, 400, { ok: false, code: "INVALID_TOOL_NAME", error: "Malformed tool path" });
          return;
        }

        if (!toolName || toolName.includes("/")) {
          sendJson(res, 404, {
            ok: false,
            code: "UNKNOWN_MCP_TOOL",
            error: `Unknown MCP tool: ${toolName}`,
          });
          return;
        }

        const args = await readJsonBody(req);
        const result = await mcpRouter.invoke(toolName, args);
        if (bridgeClients.size > 0) {
          const now = Date.now();
          for (const client of bridgeClients.values()) {
            client.toolCalls += 1;
            client.lastSeenAt = now;
            client.lastTool = toolName;
          }
          broadcastEvent("bridge.updated", {
            bridgeClients: listBridgeClients(),
            at: now,
          });
        }
        if (toolName === "update_hud_settings" && result?.updated) {
          await syncHudStage({ broadcast: true });
        }
        sendJson(res, 200, result);
        return;
      }

      if (method === "GET" && pathname === "/api/network-info") {
        sendJson(
          res,
          200,
          collectNetworkInfo({
            host,
            port: actualPort,
            environmentId,
            hostName,
            token: effectiveToken,
          }),
        );
        return;
      }

      // HUD / Stage / Handover Receipt endpoints
      if (method === "GET" && pathname === "/api/hud/snapshot") {
        const settings = mcpRouter.loadSettings();
        const privacyParam = url.searchParams.get("privacy");
        const privacyMode =
          privacyParam === "1" || privacyParam === "true"
            ? true
            : Boolean(settings.privacyMode);
        const snap = hudStage.getHudSnapshot({ privacyMode });
        sendJson(res, 200, { ok: true, ...snap, bridgeClients: listBridgeClients() });
        return;
      }

      if (method === "GET" && pathname === "/api/stage/state") {
        const settings = mcpRouter.loadSettings();
        const privacyParam = url.searchParams.get("privacy");
        const privacyMode =
          privacyParam === "1" || privacyParam === "true"
            ? true
            : Boolean(settings.privacyMode);
        const stage = hudStage.getStageState({ privacyMode });
        sendJson(res, 200, { ok: true, ...stage });
        return;
      }

      if (method === "POST" && pathname === "/api/stage/interact") {
        const body = await readJsonBody(req);
        const action = String(body?.action ?? "");
        if (body?.locale) {
          hudStage.setLocale(body.locale);
        }
        if (body?.settings && typeof body.settings === "object") {
          await mcpRouter.invoke("update_hud_settings", body.settings);
          await syncHudStage({ broadcast: false });
        }
        if (action === "pat") {
          hudStage.patPet(body?.petId || "pip");
        } else if (action === "focusShield") {
          hudStage.setFocusShield({
            active: Boolean(body?.active),
            reason: body?.reason || "manual",
          });
        } else if (action === "social") {
          hudStage.stageEngine.triggerSocialEncounter(body?.petAId, body?.petBId);
        }
        const privacyMode = Boolean(mcpRouter.loadSettings().privacyMode);
        broadcastStageAndHud();
        sendJson(res, 200, {
          ok: true,
          stage: hudStage.getStageState({ privacyMode }),
          hud: hudStage.getHudSnapshot({ privacyMode }),
        });
        return;
      }

      if (method === "GET" && pathname === "/api/receipt/handover") {
        const settings = mcpRouter.loadSettings();
        const privacyParam = url.searchParams.get("privacy");
        const privacyMode =
          privacyParam === "1" || privacyParam === "true"
            ? true
            : Boolean(settings.privacyMode);
        const period = url.searchParams.get("period") ?? "24h";
        const receipt = hudStage.buildAwayHandoverSummary({
          sessions: truthEngine.listSessions(),
          asks: approvalGate.listAsks(),
          usageSummary: usageLedger.summarizeUsage({ period }),
          quotas: await collectQuotas(),
          privacyMode,
        });
        sendJson(res, 200, { ok: true, ...receipt });
        return;
      }

      // Sessions
      if (method === "GET" && pathname === "/api/sessions") {
        const filters = {};
        const phase = url.searchParams.get("phase");
        const client = url.searchParams.get("client");
        const envFilter = url.searchParams.get("environmentId");
        if (phase) filters.phase = phase;
        if (client) filters.client = client;
        if (envFilter) filters.environmentId = envFilter;
        const sessions = truthEngine.listSessions(filters);
        sendJson(res, 200, { ok: true, environmentId, sessions });
        return;
      }

      if (method === "POST" && pathname === "/api/sessions") {
        const body = await readJsonBody(req);
        try {
          const upserted = truthEngine.upsertSession(body);
          broadcastEvent("session.updated", upserted.session);
          await syncHudStage({ broadcast: true });
          sendJson(res, 200, { ok: true, session: upserted.session });
        } catch (err) {
          if (err instanceof HonestyViolationError) {
            sendJson(res, 400, {
              ok: false,
              code: err.code,
              error: err.message,
              violations: err.violations,
            });
            return;
          }
          sendJson(res, 400, {
            ok: false,
            code: "INVALID_SESSION",
            error: err?.message || String(err),
          });
        }
        return;
      }

      // Approvals
      if (method === "GET" && pathname === "/api/approvals") {
        const status = url.searchParams.get("status") ?? undefined;
        const asks = approvalGate.listAsks({ status });
        sendJson(res, 200, { ok: true, asks });
        return;
      }

      if (method === "POST" && pathname === "/api/approvals") {
        const body = await readJsonBody(req);
        try {
          const ask = approvalGate.createAsk({
            ...body,
            environmentId: body?.environmentId ?? environmentId,
          });
          broadcastEvent("ask.created", ask);
          await syncHudStage({ broadcast: false });
          const parentSess = truthEngine.listSessions().find((s) => s.id === ask.sessionId);
          hudStage.onApprovalAsk({
            ...ask,
            client: parentSess?.client,
          });
          broadcastStageAndHud();
          sendJson(res, 201, { ok: true, ask });
        } catch (err) {
          sendJson(res, 400, {
            ok: false,
            code: "INVALID_APPROVAL_ASK",
            error: err?.message || String(err),
          });
        }
        return;
      }

      const decideMatch = /^\/api\/approvals\/([^/]+)\/decide$/.exec(pathname);
      if (method === "POST" && decideMatch) {
        let askId;
        try {
          askId = decodeURIComponent(decideMatch[1]);
        } catch {
          sendJson(res, 400, { ok: false, code: "INVALID_ASK_ID", error: "Malformed askId" });
          return;
        }
        const body = await readJsonBody(req);
        const askBefore = approvalGate.getAsk(askId);
        const result = approvalGate.decideAsk({
          askId,
          fenceToken: body?.fenceToken,
          action: body?.action,
          bySurface: body?.bySurface ?? "desktop-hud",
          actorId: body?.actorId ?? "user",
          now: body?.now,
        });
        if (result.ok) {
          broadcastEvent("ask.resolved", result);
          await syncHudStage({ broadcast: false });
          const parentSess = askBefore?.sessionId
            ? truthEngine.listSessions().find((s) => s.id === askBefore.sessionId)
            : null;
          hudStage.onApprovalResolved({
            askId,
            sessionId: askBefore?.sessionId,
            client: parentSess?.client,
            action: result.action,
          });
          broadcastStageAndHud();
        }
        sendJson(res, result.status, result);
        return;
      }

      // Usage ledger
      if (method === "GET" && pathname === "/api/usage") {
        const period = url.searchParams.get("period") ?? "24h";
        try {
          const summary = usageLedger.summarizeUsage({ period });
          sendJson(res, 200, { ok: true, summary });
        } catch (err) {
          sendJson(res, 400, {
            ok: false,
            code: "INVALID_PERIOD",
            error: err?.message || String(err),
          });
        }
        return;
      }

      if (method === "POST" && pathname === "/api/usage") {
        const body = await readJsonBody(req);
        try {
          const entry = usageLedger.recordUsage(body);
          broadcastEvent("usage.recorded", entry);
          await syncHudStage({ broadcast: true });
          sendJson(res, 201, { ok: true, entry });
        } catch (err) {
          sendJson(res, 400, {
            ok: false,
            code: "INVALID_USAGE_ENTRY",
            error: err?.message || String(err),
          });
        }
        return;
      }

      // Mesh peers, P2P pairing, Ed25519 auth & multi-node sync routes
      if (method === "GET" && pathname === "/api/mesh") {
        const peers = meshNode.listMeshPeers();
        sendJson(res, 200, {
          ok: true,
          identity: {
            environmentId: meshNode.identity.environmentId,
            publicKeyHex: meshNode.identity.publicKeyHex,
            createdAt: meshNode.identity.createdAt,
          },
          peers,
        });
        return;
      }

      if (method === "POST" && pathname === "/api/mesh/pair") {
        const body = await readJsonBody(req);
        try {
          const created = meshAuth.createPairingCode({
            baseUrl: body?.baseUrl ?? `${baseUrl}`,
            ttlMs: body?.ttlMs,
            allowLoopback: Boolean(body?.allowLoopback),
          });
          sendJson(res, 201, { ok: true, ...created });
        } catch (err) {
          sendJson(res, 400, {
            ok: false,
            code: err?.code ?? "PAIRING_ERROR",
            error: err?.message || String(err),
          });
        }
        return;
      }

      if (method === "POST" && pathname === "/api/mesh/pair/exchange") {
        const body = await readJsonBody(req);
        try {
          const out = meshAuth.exchangePairingCode({
            code: body?.code,
            peerEnvironmentId: body?.peerEnvironmentId,
            peerHostLabel: body?.peerHostLabel,
            peerPublicKeyHex: body?.peerPublicKeyHex,
            peerRoutes: body?.peerRoutes ?? [],
            allowLoopback: Boolean(body?.allowLoopback),
          });
          sendJson(res, out.status, out);
        } catch (err) {
          sendJson(res, 400, {
            ok: false,
            code: err?.code ?? "PAIR_EXCHANGE_FAILED",
            error: err?.message || String(err),
          });
        }
        return;
      }

      if (method === "POST" && pathname === "/api/mesh/challenge") {
        const body = await readJsonBody(req);
        const out = meshAuth.issueChallenge({ peerEnvironmentId: body?.peerEnvironmentId });
        sendJson(res, out.status, out);
        return;
      }

      if (method === "POST" && pathname === "/api/mesh/verify") {
        const body = await readJsonBody(req);
        const out = meshAuth.verifyChallengeAndIssueToken({
          nonce: body?.nonce,
          signatureHex: body?.signatureHex,
        });
        sendJson(res, out.status, out);
        return;
      }

      if (method === "GET" && pathname === "/api/mesh/snapshot") {
        const sessions = truthEngine.listSessions();
        const asks = approvalGate.listAsks({ status: "pending" });
        const usageSummary = usageLedger.summarizeUsage({ period: "24h" });
        const quotas = await collectQuotas();
        sendJson(res, 200, {
          ok: true,
          environmentId,
          hostLabel: hostName,
          at: Date.now(),
          sessions,
          asks,
          usageSummary,
          quotas,
        });
        return;
      }

      if (method === "GET" && pathname === "/api/mesh/events") {
        res.writeHead(200, {
          "Content-Type": "text/event-stream; charset=utf-8",
          "Cache-Control": "no-cache, no-transform",
          Connection: "keep-alive",
          "X-Accel-Buffering": "no",
        });
        sseClients.add(res);
        const cleanup = () => sseClients.delete(res);
        req.on("close", cleanup);
        res.on("close", cleanup);
        res.on("error", cleanup);
        res.write(
          `event: ready\ndata: ${JSON.stringify({
            ok: true,
            environmentId,
            hostLabel: hostName,
            at: Date.now(),
          })}\n\n`,
        );
        return;
      }

      const meshDecideMatch = /^\/api\/mesh\/approvals\/([^/]+)\/decide$/.exec(pathname);
      if (method === "POST" && meshDecideMatch) {
        const askId = decodeURIComponent(meshDecideMatch[1]);
        const body = await readJsonBody(req);
        const askBefore = approvalGate.getAsk(askId);
        const result = approvalGate.decideAsk({
          askId,
          fenceToken: body?.fenceToken,
          action: body?.action,
          bySurface: body?.bySurface ?? "mobile-rn",
          actorId: meshSession?.peerEnvironmentId ?? body?.actorId ?? "mesh-peer",
          now: body?.now,
        });
        if (result.ok) {
          await notifyApprovalResolved(askBefore, result);
        }
        sendJson(res, result.status, result);
        return;
      }

      // Wearable compact frame & guarded wrist decision routes
      if (method === "GET" && pathname === "/api/wearable/frame") {
        const vendor = url.searchParams.get("vendor") ?? "default";
        const reqLocale = url.searchParams.get("locale") ?? normLocale;
        const blindAvrcpEnabled = url.searchParams.get("avrcp") === "1";
        const snap = await getWearableBridge().getCompactSnapshot({
          vendor,
          locale: reqLocale,
          blindAvrcpEnabled,
        });
        sendJson(res, 200, { ok: true, ...snap });
        return;
      }

      if (method === "POST" && pathname === "/api/wearable/decide") {
        const body = await readJsonBody(req);
        const askBefore = body?.askId ? approvalGate.getAsk(body.askId) : null;
        const result = getWearableBridge().decideFromWrist({
          askId: body?.askId,
          fenceToken: body?.fenceToken,
          action: body?.action,
          surface: body?.surface ?? "wear-notify",
          actorId: meshSession?.peerEnvironmentId ?? body?.actorId ?? "wrist",
          locale: body?.locale ?? normLocale,
        });
        if (result.ok) {
          await notifyApprovalResolved(askBefore, result);
        }
        sendJson(res, result.status, result);
        return;
      }

      // IM Bot Bus bind/whitelist/inbound routes
      if (method === "POST" && pathname === "/api/im/bind-code") {
        const body = await readJsonBody(req);
        try {
          const issued = getImBus().issueBindCode({
            channel: body?.channel ?? null,
            canDecide: body?.canDecide ?? true,
            ttlMs: body?.ttlMs,
          });
          sendJson(res, 201, { ok: true, ...issued });
        } catch (err) {
          sendJson(res, 400, { ok: false, code: "IM_BIND_CODE_ERROR", error: err?.message || String(err) });
        }
        return;
      }

      if (method === "GET" && pathname === "/api/im/bindings") {
        sendJson(res, 200, { ok: true, bindings: getImBus().listBindings() });
        return;
      }

      const imDeleteMatch = /^\/api\/im\/bindings\/([^/]+)$/.exec(pathname);
      if (method === "DELETE" && imDeleteMatch) {
        const bindingId = decodeURIComponent(imDeleteMatch[1]);
        const removed = getImBus().removeBinding(bindingId);
        sendJson(res, removed.ok ? 200 : 404, removed);
        return;
      }

      const imInboundMatch = /^\/api\/im\/inbound\/([^/]+)$/.exec(pathname);
      if (method === "POST" && imInboundMatch) {
        const channel = decodeURIComponent(imInboundMatch[1]);
        const body = await readJsonBody(req);
        const result = await getImBus().handleInbound(channel, body, {
          locale: body?.locale ?? normLocale,
          riskDisclaimerAccepted: Boolean(body?.riskDisclaimerAccepted),
        });
        sendJson(res, result.status ?? (result.ok ? 200 : 400), result);
        return;
      }
      if (method === "GET" && pathname === "/api/workbench/status") {
        sendJson(res, 200, {
          ok: true,
          activated: workbenchService !== null,
          activePtys: workbenchService ? workbenchService.ptyList().length : 0,
        });
        return;
      }

      if (method === "POST" && pathname === "/api/workbench/tree") {
        const body = await readJsonBody(req);
        const result = getWorkbench().listTree(body);
        sendJson(res, 200, { ok: true, ...result });
        return;
      }

      if (method === "POST" && pathname === "/api/workbench/file") {
        const body = await readJsonBody(req);
        const result = getWorkbench().readFile(body);
        sendJson(res, 200, { ok: true, ...result });
        return;
      }

      if (method === "POST" && pathname === "/api/workbench/diff") {
        const body = await readJsonBody(req);
        const result = getWorkbench().diff(body);
        sendJson(res, 200, { ok: true, ...result });
        return;
      }

      if (method === "GET" && pathname === "/api/workbench/checkpoints") {
        const repoDir = url.searchParams.get("repoDir");
        const sessionId = url.searchParams.get("sessionId");
        const checkpoints = getWorkbench().listCheckpoints({ repoDir, sessionId });
        sendJson(res, 200, { ok: true, checkpoints });
        return;
      }

      if (method === "POST" && pathname === "/api/workbench/checkpoints") {
        const body = await readJsonBody(req);
        const checkpoint = getWorkbench().createCheckpoint(body);
        sendJson(res, 201, { ok: true, checkpoint });
        return;
      }

      if (method === "POST" && pathname === "/api/workbench/checkpoints/rollback") {
        const body = await readJsonBody(req);
        const session = body?.sessionId ? truthEngine.getSession?.(body.sessionId) : null;
        const result = getWorkbench().rollbackCheckpoint({
          ...body,
          sessionPhase: body?.sessionPhase ?? session?.phase ?? "idle",
        });
        sendJson(res, result.status ?? (result.ok ? 200 : 409), result);
        return;
      }

      if (method === "GET" && pathname === "/api/workbench/worktrees") {
        const repoDir = url.searchParams.get("repoDir");
        const worktrees = getWorkbench().listWorktrees({ repoDir });
        sendJson(res, 200, { ok: true, worktrees });
        return;
      }

      if (method === "POST" && pathname === "/api/workbench/worktrees") {
        const body = await readJsonBody(req);
        const worktree = getWorkbench().createWorktree(body);
        sendJson(res, 201, worktree);
        return;
      }

      if (method === "DELETE" && pathname === "/api/workbench/worktrees") {
        const body = await readJsonBody(req);
        const removed = getWorkbench().removeWorktree(body);
        sendJson(res, 200, removed);
        return;
      }

      if (method === "POST" && pathname === "/api/workbench/pty") {
        const body = await readJsonBody(req);
        const pty = getWorkbench().ptySpawn(body);
        sendJson(res, 201, { ok: true, pty });
        return;
      }

      const ptyInputMatch = /^\/api\/workbench\/pty\/([^/]+)\/input$/.exec(pathname);
      if (method === "POST" && ptyInputMatch) {
        const body = await readJsonBody(req);
        const ptyId = decodeURIComponent(ptyInputMatch[1]);
        const result = body?.interrupt
          ? getWorkbench().ptyInterrupt(ptyId)
          : getWorkbench().ptyWrite(ptyId, body?.input ?? "");
        sendJson(res, 200, result);
        return;
      }

      const ptyOutputMatch = /^\/api\/workbench\/pty\/([^/]+)\/output$/.exec(pathname);
      if (method === "GET" && ptyOutputMatch) {
        const ptyId = decodeURIComponent(ptyOutputMatch[1]);
        const sinceOffset = Number(url.searchParams.get("sinceOffset") ?? 0);
        const result = getWorkbench().ptyRead(ptyId, sinceOffset);
        sendJson(res, 200, { ok: true, ...result });
        return;
      }

      const ptyDeleteMatch = /^\/api\/workbench\/pty\/([^/]+)$/.exec(pathname);
      if (method === "DELETE" && ptyDeleteMatch) {
        const ptyId = decodeURIComponent(ptyDeleteMatch[1]);
        const result = await getWorkbench().ptyClose(ptyId);
        sendJson(res, 200, result);
        return;
      }

      // Whitelisted static web-cockpit assets (supports /stage/* aliases; rejects traversal)
      if ((method === "GET" || method === "HEAD") && !pathname.startsWith("/api/")) {
        const asset = resolveStaticAsset(rawPathname);
        if (asset) {
          const content = readFileSync(asset.filePath);
          res.writeHead(200, {
            "Content-Type": asset.contentType,
            "Content-Length": content.byteLength,
            "Cache-Control": "no-store",
            "X-Content-Type-Options": "nosniff",
          });
          if (method === "HEAD") {
            res.end();
          } else {
            res.end(content);
          }
          return;
        }
      }

      sendJson(res, 404, {
        ok: false,
        code: "NOT_FOUND",
        error: `Route not found: ${method} ${pathname}`,
      });
    } catch (err) {
      if (err instanceof McpRouterError) {
        sendJson(res, err.statusCode, {
          ok: false,
          code: err.code,
          error: err.message,
          ...(err.details?.length ? { details: err.details } : {}),
        });
        return;
      }
      if (err && typeof err.statusCode === "number") {
        sendJson(res, err.statusCode, {
          ok: false,
          code: err.code ?? "REQUEST_ERROR",
          error: err.message,
        });
        return;
      }
      sendJson(res, 500, {
        ok: false,
        code: "INTERNAL_ERROR",
        error: err?.message || "Internal server error",
      });
    }
  });

  // Start HTTP server first to obtain fetch-safe bound port before writing daemon.lock
  const actualPort = await listenAvoidingBadPorts(server, { host, port });
  const baseUrl = `http://${host}:${actualPort}`;

  let lockInfo;
  try {
    lockInfo = acquireDaemonLock({
      homeDir: resolvedHome,
      lockData: {
        pid: process.pid,
        environmentId,
        hostName,
        httpPort: actualPort,
        wsPort,
        startedAt,
      },
      token: effectiveToken,
    });
  } catch (err) {
    await new Promise((resolve) => {
      server.closeAllConnections?.();
      server.close(() => resolve());
    });
    await pluginHost.shutdown();
    storage.close();
    throw err;
  }

  let walTimer = null;
  if (Number.isFinite(walCheckpointIntervalMs) && walCheckpointIntervalMs > 0) {
    walTimer = setInterval(() => {
      try {
        storage.walCheckpointTruncate();
      } catch {
        /* best-effort periodic checkpoint */
      }
    }, walCheckpointIntervalMs);
    walTimer.unref();
  }

  let stopPromise = null;

  async function stop() {
    if (stopPromise) return stopPromise;
    stopPromise = (async () => {
      if (walTimer) {
        clearInterval(walTimer);
        walTimer = null;
      }

      for (const clientRes of [...sseClients]) {
        try {
          clientRes.end();
        } catch {
          /* ignore */
        }
        sseClients.delete(clientRes);
      }

      await new Promise((resolve) => {
        server.closeAllConnections?.();
        server.close(() => resolve());
      });

      if (workbenchService) {
        await workbenchService.close();
        workbenchService = null;
      }
      await pluginHost.shutdown();
      try {
        storage.walCheckpointTruncate();
      } catch {
        /* ignore if already closed */
      }
      storage.close();
      releaseDaemonLock(resolvedHome, process.pid);
    })();
    return stopPromise;
  }

  return Object.freeze({
    version: DAEMON_VERSION,
    homeDir: resolvedHome,
    host,
    port: actualPort,
    baseUrl,
    token: effectiveToken,
    lock: lockInfo.lock,
    lockPath: lockInfo.lockPath,
    tokenPath: lockInfo.tokenPath,
    environmentId,
    storage,
    truthEngine,
    approvalGate,
    usageLedger,
    meshNode,
    meshAuth,
    pluginHost,
    mcpRouter,
    hudStage,
    isWorkbenchInitialized: () => workbenchService !== null,
    sseClients,
    broadcastEvent,
    stop,
  });
}
