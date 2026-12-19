import React, { useEffect, useMemo, useRef } from "react";
import type { DeckClient } from "../lib/client";
import { injectStrictSlotCsp } from "../lib/format";

interface McpAppSandboxProps {
  client: DeckClient | null;
  uri: string;
  title: string;
  html: string;
  onNotice?: (msg: string) => void;
}

/**
 * SEP-1865 MCP Apps (`ui://`) Sandboxed Renderer:
 * - Renders external `ui://` HTML inside `<iframe sandbox="allow-scripts">` with strict CSP.
 * - Bridges JSON-RPC `postMessage` (`ui/initialize`, `ui/open-link`, `tools/call`) cleanly back
 *   to MapleOS's federated MCP backend without ever exposing the Host Bearer token to iframe code.
 */
export const McpAppSandbox: React.FC<McpAppSandboxProps> = ({
  client,
  uri,
  title,
  html,
  onNotice,
}) => {
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const safeHtml = useMemo(() => injectStrictSlotCsp(html), [html]);

  useEffect(() => {
    const onMessage = async (ev: MessageEvent) => {
      const win = iframeRef.current?.contentWindow;
      if (!win || ev.source !== win) return;
      const msg = ev.data;
      if (!msg || typeof msg !== "object" || msg.jsonrpc !== "2.0") return;

      const reply = (result?: unknown, error?: { code: number; message: string }) => {
        if (msg.id === undefined) return;
        win.postMessage(
          error
            ? { jsonrpc: "2.0", id: msg.id, error }
            : { jsonrpc: "2.0", id: msg.id, result },
          "*"
        );
      };

      try {
        switch (msg.method) {
          case "ui/initialize":
            reply({
              protocolVersion: "2025-03-26",
              hostInfo: { name: "MapleOS", version: "4.0.0" },
              hostContext: { uri, theme: document.documentElement.dataset.theme || "light" },
            });
            break;
          case "ui/open-link": {
            const url = String(msg.params?.url || "");
            if (url.startsWith("https://") || url.startsWith("http://127.0.0.1")) {
              window.open(url, "_blank", "noopener,noreferrer");
              reply({ ok: true });
            } else {
              reply(undefined, { code: -32602, message: "Blocked unsafe link scheme" });
            }
            break;
          }
          case "tools/call": {
            if (!client) {
              reply(undefined, { code: -32000, message: "Daemon client unavailable" });
              return;
            }
            const name = String(msg.params?.name || "");
            const args = (msg.params?.arguments ?? {}) as Record<string, unknown>;
            const res = await client.callFederatedTool(name, args);
            reply(res.result);
            break;
          }
          default:
            reply(undefined, { code: -32601, message: `Unsupported MCP App method: ${msg.method}` });
        }
      } catch (err) {
        const errMsg = err instanceof Error ? err.message : String(err);
        onNotice?.(errMsg);
        reply(undefined, { code: -32000, message: errMsg });
      }
    };

    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [client, uri, onNotice]);

  return (
    <div style={{ display: "grid", gap: 8 }} data-testid="mcp-app-sandbox">
      <div className="session-meta mono">
        <span className="md-pill ok">SEP-1865</span>
        <span>{uri}</span>
        <span>· sandbox="allow-scripts"</span>
      </div>
      <iframe
        ref={iframeRef}
        title={title}
        sandbox="allow-scripts"
        srcDoc={safeHtml}
        style={{
          width: "100%",
          minHeight: 420,
          border: "1px solid var(--line)",
          borderRadius: 10,
          background: "#ffffff",
        }}
      />
    </div>
  );
};
