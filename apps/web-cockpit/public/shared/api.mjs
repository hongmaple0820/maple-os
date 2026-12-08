/**
 * @fileoverview Token-authenticated API & SSE client for @magpie-deck/web-cockpit.
 * Token resolution priority:
 *   1. `window.__MAGPIE_TOKEN__`
 *   2. URL fragment `#token=<value>` (persisted into `sessionStorage` and scrubbed from hash)
 *   3. `sessionStorage.getItem("magpie_deck_token")`
 *
 * Security rule:
 *   - `fetch('/api/...')` always uses `Authorization: Bearer <token>` header.
 *   - Only `EventSource('/api/events?token=...')` passes `?token=` in query string.
 */

const TOKEN_STORAGE_KEY = "magpie_deck_token";

function parseHashToken(hash) {
  if (typeof hash !== "string" || hash.length < 2) return null;
  const raw = hash.startsWith("#") ? hash.slice(1) : hash;
  const params = new URLSearchParams(raw);
  const tok = params.get("token");
  return typeof tok === "string" && tok.trim().length > 0 ? tok.trim() : null;
}

export function setAuthToken(token, storage = globalThis.sessionStorage) {
  const clean = typeof token === "string" ? token.trim() : "";
  if (!clean) return null;
  try {
    storage?.setItem(TOKEN_STORAGE_KEY, clean);
  } catch {
    /* ignore storage errors in restricted frames */
  }
  return clean;
}

export function getAuthToken({
  win = globalThis.window,
  storage = globalThis.sessionStorage,
} = {}) {
  const injected = win?.__MAGPIE_TOKEN__;
  if (typeof injected === "string" && injected.trim().length > 0) {
    const clean = injected.trim();
    setAuthToken(clean, storage);
    return clean;
  }

  const hashToken = parseHashToken(win?.location?.hash);
  if (hashToken) {
    setAuthToken(hashToken, storage);
    try {
      if (win?.history?.replaceState && win?.location?.pathname !== undefined) {
        const cleanUrl = `${win.location.pathname}${win.location.search ?? ""}`;
        win.history.replaceState(null, "", cleanUrl);
      }
    } catch {
      /* ignore history scrub error */
    }
    return hashToken;
  }

  try {
    const saved = storage?.getItem(TOKEN_STORAGE_KEY);
    if (typeof saved === "string" && saved.trim().length > 0) {
      return saved.trim();
    }
  } catch {
    /* ignore storage read error */
  }
  return null;
}

export async function apiFetch(routePath, options = {}) {
  const token = options.token ?? getAuthToken();
  const headers = new Headers(options.headers ?? {});
  if (token) {
    headers.set("Authorization", `Bearer ${token}`);
  }
  let body = options.body;
  if (body !== undefined && typeof body !== "string" && !(body instanceof FormData)) {
    headers.set("Content-Type", "application/json");
    body = JSON.stringify(body);
  }
  const response = await fetch(routePath, {
    method: options.method ?? "GET",
    headers,
    body,
    signal: options.signal,
  });
  const text = await response.text();
  let data = null;
  if (text.length > 0) {
    try {
      data = JSON.parse(text);
    } catch {
      data = { ok: false, raw: text };
    }
  }
  if (!response.ok) {
    const err = new Error(data?.error || `HTTP ${response.status}`);
    err.status = response.status;
    err.code = data?.code ?? "HTTP_ERROR";
    err.payload = data;
    throw err;
  }
  return data;
}

export function buildEventsUrl(token = getAuthToken()) {
  if (!token) return "/api/events";
  return `/api/events?token=${encodeURIComponent(token)}`;
}

export function openEventStream(handlers = {}, { token = getAuthToken(), EventSourceCtor = globalThis.EventSource } = {}) {
  if (typeof EventSourceCtor !== "function") {
    return { close() {} };
  }
  const url = buildEventsUrl(token);
  const es = new EventSourceCtor(url);

  const eventNames = [
    "ready",
    "session.updated",
    "ask.created",
    "ask.resolved",
    "message.sent",
    "usage.recorded",
    "stage.updated",
    "hud.updated",
    "receipt.handover",
    "bridge.updated",
  ];

  for (const name of eventNames) {
    es.addEventListener(name, (ev) => {
      let payload = null;
      try {
        payload = ev.data ? JSON.parse(ev.data) : null;
      } catch {
        payload = ev.data;
      }
      handlers[name]?.(payload, ev);
      handlers.onEvent?.(name, payload, ev);
    });
  }

  es.onopen = () => handlers.onOpen?.();
  es.onerror = (err) => handlers.onError?.(err);

  return es;
}

export function fetchHudSnapshot({ privacy = false } = {}) {
  const qs = privacy ? "?privacy=1" : "";
  return apiFetch(`/api/hud/snapshot${qs}`);
}

export function fetchStageState({ privacy = false } = {}) {
  const qs = privacy ? "?privacy=1" : "";
  return apiFetch(`/api/stage/state${qs}`);
}

export function fetchHandoverReceipt({ privacy = false } = {}) {
  const qs = privacy ? "?privacy=1" : "";
  return apiFetch(`/api/receipt/handover${qs}`);
}

export function interactStage(payload = {}) {
  return apiFetch("/api/stage/interact", {
    method: "POST",
    body: payload,
  });
}

export function decideApproval(askId, payload = {}) {
  return apiFetch(`/api/approvals/${encodeURIComponent(askId)}/decide`, {
    method: "POST",
    body: payload,
  });
}

export function invokeMcpTool(toolName, args = {}) {
  return apiFetch(`/api/mcp/${encodeURIComponent(toolName)}`, {
    method: "POST",
    body: args,
  });
}

export function fetchWorkbenchStatus() {
  return apiFetch("/api/workbench/status");
}

export function fetchWorkbenchTree(payload = {}) {
  return apiFetch("/api/workbench/tree", { method: "POST", body: payload });
}

export function fetchWorkbenchDiff(payload = {}) {
  return apiFetch("/api/workbench/diff", { method: "POST", body: payload });
}

export function fetchWorkbenchCheckpoints(repoDir, sessionId) {
  return apiFetch(
    `/api/workbench/checkpoints?repoDir=${encodeURIComponent(repoDir)}&sessionId=${encodeURIComponent(sessionId)}`,
  );
}

export function rollbackWorkbenchCheckpoint(payload = {}) {
  return apiFetch("/api/workbench/checkpoints/rollback", { method: "POST", body: payload });
}

export function fetchNetworkInfo() {
  return apiFetch("/api/network-info");
}

export function createTestApproval(payload = {}) {
  return apiFetch("/api/approvals", { method: "POST", body: payload });
}
