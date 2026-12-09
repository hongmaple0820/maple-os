import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { HudMode } from "../contracts/types";
import type { HudSnapshotPayload } from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import {
  jumpToSessionWindow,
  resolveDaemonConnection,
  sendStageMsg,
  toggleWindow,
} from "../lib/tauriBridge";

export const HudView: React.FC = () => {
  const [client, setClient] = useState<DeckClient | null>(null);
  const [snapshot, setSnapshot] = useState<HudSnapshotPayload | null>(null);
  const [expanded, setExpanded] = useState(false);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const reportHitRects = useCallback(() => {
    const root = containerRef.current;
    if (!root) return;
    const rects = Array.from(root.querySelectorAll<HTMLElement>("[data-hit-id]")).map(
      (el) => {
        const r = el.getBoundingClientRect();
        return {
          id: el.dataset.hitId || "hud",
          x: Math.round(r.left),
          y: Math.round(r.top),
          w: Math.round(r.width),
          h: Math.round(r.height),
          interactive: true,
        };
      }
    );
    void sendStageMsg({
      cmd: "update_hit_rects",
      monitorId: "primary",
      windowRole: "hud",
      rects,
    });
  }, []);

  const refresh = useCallback(async (dc: DeckClient) => {
    try {
      const snap = await dc.getSnapshot("24h");
      setSnapshot(snap);
    } catch {
      // keep existing snapshot
    }
  }, []);

  useEffect(() => {
    void sendStageMsg({
      cmd: "stage_ready",
      monitorId: "primary",
      windowRole: "hud",
    });

    let stopSse: (() => void) | null = null;
    let alive = true;
    const boot = async () => {
      const conn = await resolveDaemonConnection();
      if (!alive || !conn) return;
      const dc = new DeckClient(conn.baseUrl, conn.token);
      setClient(dc);
      await refresh(dc);
      stopSse = dc.connectEvents({
        onEvent: () => {
          if (alive) void refresh(dc);
        },
      });
    };
    void boot();
    return () => {
      alive = false;
      stopSse?.();
    };
  }, [refresh]);

  useEffect(() => {
    const theme = snapshot?.settings.theme === "light" ? "light" : "dark";
    document.documentElement.dataset.theme = theme;
  }, [snapshot?.settings.theme]);

  useEffect(() => {
    reportHitRects();
    const ro = new ResizeObserver(() => reportHitRects());
    if (containerRef.current) ro.observe(containerRef.current);
    return () => ro.disconnect();
  }, [expanded, snapshot, reportHitRects]);

  const params = new URLSearchParams(window.location.search);
  const hashQuery = window.location.hash.includes("?")
    ? new URLSearchParams(window.location.hash.split("?")[1])
    : null;
  const modeOverride = (params.get("mode") ?? hashQuery?.get("mode")) as HudMode | null;
  const hudMode: HudMode = modeOverride ?? snapshot?.settings.hudMode ?? "bar";
  const running = snapshot?.state.running ?? 0;
  const total = snapshot?.state.total ?? 0;
  const asks = snapshot?.asks ?? [];
  const sessions = snapshot?.state.sessions ?? [];

  const maxQuotaPct = useMemo(() => {
    let highest = 0;
    for (const p of snapshot?.quotas.providers ?? []) {
      for (const w of p.windows) {
        if (w.percent !== null && w.percent > highest) highest = w.percent;
      }
    }
    return highest;
  }, [snapshot?.quotas.providers]);

  const auraClass = `md-hud-aura ${
    maxQuotaPct >= 90 ? "bad" : maxQuotaPct >= 70 ? "warn" : ""
  } ${running > 0 ? "fast" : ""}`;

  return (
    <div
      ref={containerRef}
      className="hud-root"
      onMouseEnter={() => setExpanded(true)}
      onMouseLeave={() => setExpanded(false)}
    >
      <div
        data-hit-id="hud-pill"
        className={`hud-pill mode-${hudMode}`}
        onClick={() => setExpanded((v) => !v)}
        role="button"
        tabIndex={0}
      >
        {hudMode !== "orb" && <div className={auraClass} />}
        {hudMode === "orb" ? (
          <svg width="56" height="56" viewBox="0 0 56 56">
            <circle cx="28" cy="28" r="23" fill="none" stroke="var(--track)" strokeWidth="4" />
            <circle
              cx="28"
              cy="28"
              r="23"
              fill="none"
              stroke="var(--ok)"
              strokeWidth="4"
              strokeDasharray={`${Math.max(12, Math.min(144, (144 * Math.max(15, 100 - maxQuotaPct)) / 100))} 144`}
              transform="rotate(-90 28 28)"
            />
            <text
              x="28"
              y="32"
              textAnchor="middle"
              fill="var(--fg)"
              fontSize="13"
              fontWeight="700"
              className="tabular"
            >
              {running}
            </text>
          </svg>
        ) : (
          <>
            <span className="eq" style={{ color: running > 0 ? "var(--ok)" : "var(--muted)" }}>
              <i /><i /><i />
            </span>
            <strong className="tabular">{running}/{total}</strong>
            {hudMode !== "dock" && (
              <>
                <span className="muted">Agents</span>
                {asks.length > 0 && (
                  <span className="md-pill warn tabular">{asks.length} Ask</span>
                )}
                <button
                  type="button"
                  className="md-btn sm"
                  onClick={(e) => {
                    e.stopPropagation();
                    void toggleWindow("cockpit");
                  }}
                >
                  Deck
                </button>
              </>
            )}
          </>
        )}
      </div>

      {expanded && (
        <div data-hit-id="hud-drawer" className="hud-drawer">
          <div className="hud-row">
            <strong>Magpie Deck · HUD ({hudMode})</strong>
            <button
              type="button"
              className="md-btn sm primary"
              onClick={() => void toggleWindow("cockpit")}
            >
              Cockpit
            </button>
          </div>
          {asks.slice(0, 2).map((ask) => (
            <div key={ask.askId} className="hud-row">
              <span className="mono" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                [{ask.riskLevel}] {ask.summary}
              </span>
              <div style={{ display: "flex", gap: 4 }}>
                <button
                  type="button"
                  className="md-btn sm ok"
                  onClick={() =>
                    client &&
                    void client
                      .decideAsk({
                        askId: ask.askId,
                        fenceToken: ask.fenceToken,
                        action: "allow-once",
                        channel: "desktop",
                      })
                      .then(() => refresh(client))
                  }
                >
                  OK
                </button>
                <button
                  type="button"
                  className="md-btn sm danger"
                  onClick={() =>
                    client &&
                    void client
                      .decideAsk({
                        askId: ask.askId,
                        fenceToken: ask.fenceToken,
                        action: "deny",
                        channel: "desktop",
                      })
                      .then(() => refresh(client))
                  }
                >
                  No
                </button>
              </div>
            </div>
          ))}
          {sessions.slice(0, 3).map((s) => (
            <div key={s.id} className="hud-row">
              <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                [{s.client}] {s.title || s.id}
              </span>
              <button
                type="button"
                className="md-btn sm"
                onClick={() => void jumpToSessionWindow(s.id, s.client, s.projectPath)}
              >
                Jump
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
