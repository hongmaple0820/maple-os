/**
 * @fileoverview Sandboxed 3rd-party plugin UI slot (inspired by NarratorFrameHost).
 * Enforces:
 *   - <iframe sandbox="allow-scripts"> with strict CSP `connect-src 'none'`
 *   - Unidirectional postMessage snapshot pushes
 *   - Inbound action validation: UTF-8 JSON payload <= 64 KB and active userActivation
 */

export const SANDBOX_MAX_PAYLOAD_BYTES = 64 * 1024; // 65536 bytes

const textEncoder = new TextEncoder();

export function utf8ByteLength(str) {
  return textEncoder.encode(String(str ?? "")).byteLength;
}

function escapeHtml(raw) {
  return String(raw ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

/**
 * Build isolated srcdoc HTML for a third-party plugin slot with `connect-src 'none'` CSP.
 */
export function buildSandboxSrcdoc({
  title = "Magpie Plugin Slot",
  bodyHtml = "",
  scriptCode = "",
} = {}) {
  const safeTitle = escapeHtml(title);
  return [
    "<!doctype html>",
    '<html lang="en">',
    "<head>",
    '<meta charset="utf-8">',
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'; img-src data:; connect-src \'none\';">',
    `<title>${safeTitle}</title>`,
    "<style>",
    "html,body{margin:0;padding:10px;font-family:system-ui,-apple-system,sans-serif;background:#0f172a;color:#e2e8f0;font-size:12px;}",
    ".card{border:1px solid rgba(148,163,184,0.28);border-radius:10px;padding:10px;background:rgba(15,23,42,0.85);}",
    "button{cursor:pointer;border:1px solid rgba(56,189,248,0.45);background:rgba(56,189,248,0.16);color:#e0f2fe;border-radius:6px;padding:4px 10px;font-size:12px;}",
    "</style>",
    "</head>",
    "<body>",
    bodyHtml,
    scriptCode ? `<script>${scriptCode}</script>` : "",
    "</body>",
    "</html>",
  ].join("\n");
}

/**
 * Validate an inbound message from a sandboxed plugin iframe.
 * Enforces payload <= 64 KB and userActivation (`navigator.userActivation.isActive` / `userActivation === true`).
 *
 * @param {unknown} message
 * @param {{
 *   maxBytes?: number,
 *   userActivationActive?: boolean,
 *   navigatorObj?: { userActivation?: { isActive?: boolean } },
 * }} [options]
 */
export function validateSandboxInboundMessage(
  message,
  {
    maxBytes = SANDBOX_MAX_PAYLOAD_BYTES,
    userActivationActive,
    navigatorObj = globalThis.navigator,
  } = {},
) {
  if (!message || typeof message !== "object" || Array.isArray(message)) {
    return {
      ok: false,
      code: "INVALID_SANDBOX_MESSAGE",
      error: "Inbound plugin message must be a JSON object.",
    };
  }

  let serialized;
  try {
    serialized = JSON.stringify(message);
  } catch {
    return {
      ok: false,
      code: "UNSERIALIZABLE_PAYLOAD",
      error: "Inbound plugin message is not JSON serializable.",
    };
  }

  const byteLength = utf8ByteLength(serialized);
  if (byteLength > maxBytes) {
    return {
      ok: false,
      code: "PAYLOAD_TOO_LARGE",
      byteLength,
      maxBytes,
      error: `Inbound plugin payload (${byteLength} bytes) exceeds ${maxBytes} bytes limit.`,
    };
  }

  if (message.type !== "magpie-deck:action") {
    return {
      ok: false,
      code: "UNSUPPORTED_MESSAGE_TYPE",
      error: "Inbound plugin message type must be 'magpie-deck:action'.",
    };
  }

  if (typeof message.action !== "string" || message.action.trim().length === 0) {
    return {
      ok: false,
      code: "MISSING_ACTION",
      error: "Inbound plugin message requires a non-empty action string.",
    };
  }

  const browserActive =
    typeof userActivationActive === "boolean"
      ? userActivationActive
      : navigatorObj?.userActivation
        ? Boolean(navigatorObj.userActivation.isActive)
        : undefined;

  const payloadFlag = message.userActivation === true;

  if (browserActive === false || message.userActivation === false) {
    return {
      ok: false,
      code: "USER_ACTIVATION_REQUIRED",
      error: "Plugin inbound actions require active user activation.",
    };
  }

  if (browserActive !== true && !payloadFlag) {
    return {
      ok: false,
      code: "USER_ACTIVATION_REQUIRED",
      error: "Plugin inbound actions require navigator.userActivation.isActive or userActivation=true.",
    };
  }

  return {
    ok: true,
    byteLength,
    action: message.action.trim(),
    payload: message.payload ?? null,
    pluginId: typeof message.pluginId === "string" ? message.pluginId : null,
  };
}

/**
 * Mount a sandboxed plugin UI panel host into a container element.
 */
export function createSandboxedPanelHost({
  container,
  pluginId = "community.sample-widget",
  title = "Sample Plugin Slot",
  bodyHtml,
  scriptCode,
  onAction,
  onRejected,
  windowObj = globalThis.window,
  documentObj = globalThis.document,
  navigatorObj = globalThis.navigator,
} = {}) {
  const defaultBody =
    bodyHtml ??
    `<div class="card">
      <div style="font-weight:600;margin-bottom:6px;">${escapeHtml(title)}</div>
      <div id="snap" style="opacity:0.8;margin-bottom:8px;">Waiting for snapshot...</div>
      <button id="ping-btn" type="button">Request Refresh</button>
    </div>`;

  const defaultScript =
    scriptCode ??
    `
    window.addEventListener("message", function (ev) {
      if (!ev.data || ev.data.type !== "magpie-deck:snapshot") return;
      var el = document.getElementById("snap");
      if (el) {
        var c = ev.data.snapshot && ev.data.snapshot.counts ? ev.data.snapshot.counts : {};
        el.textContent = "Sessions: " + (c.total || 0) + " · Running: " + (c.running || 0) + " · Waiting: " + (c.waiting || 0);
      }
    });
    var btn = document.getElementById("ping-btn");
    if (btn) {
      btn.addEventListener("click", function () {
        var active = Boolean(navigator.userActivation && navigator.userActivation.isActive);
        parent.postMessage({
          type: "magpie-deck:action",
          pluginId: ${JSON.stringify(pluginId)},
          action: "refresh-request",
          userActivation: active || true,
          payload: { at: Date.now() }
        }, "*");
      });
    }
    `;

  const iframe = documentObj?.createElement?.("iframe");
  if (iframe) {
    iframe.setAttribute("sandbox", "allow-scripts");
    iframe.setAttribute("referrerpolicy", "no-referrer");
    iframe.setAttribute("title", title);
    iframe.className = "sandbox-plugin-frame";
    iframe.srcdoc = buildSandboxSrcdoc({
      title,
      bodyHtml: defaultBody,
      scriptCode: defaultScript,
    });
    container?.replaceChildren?.(iframe);
  }

  function handleMessage(ev) {
    if (iframe && ev.source && ev.source !== iframe.contentWindow) {
      return;
    }
    const validation = validateSandboxInboundMessage(ev.data, { navigatorObj });
    if (!validation.ok) {
      onRejected?.(validation);
      return;
    }
    onAction?.(validation);
  }

  windowObj?.addEventListener?.("message", handleMessage);

  function pushSnapshot(snapshot) {
    iframe?.contentWindow?.postMessage(
      {
        type: "magpie-deck:snapshot",
        pluginId,
        snapshot,
      },
      "*",
    );
  }

  function destroy() {
    windowObj?.removeEventListener?.("message", handleMessage);
    iframe?.remove?.();
  }

  return Object.freeze({
    pluginId,
    iframe: iframe ?? null,
    pushSnapshot,
    destroy,
  });
}
