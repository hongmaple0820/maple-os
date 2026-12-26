import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  applyGlassPrefs,
  GLASS_PREFS_STORAGE_KEY,
  loadGlassPrefs,
} from "../components/GlassControlsPopover";
import { HudApprovalCard } from "../components/HudApprovalCard";
import { Receipt3D } from "../components/Receipt3D";
import type { HudMode, HudPosition } from "../contracts/types";
import type { ComputerUseStatus, HudSnapshotPayload, ScannedSessionItem } from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import { fmtClientLabel } from "../lib/format";
import { normalizeLang, t } from "../lib/i18n";
import {
  focusCockpitTarget,
  jumpToSessionWindow,
  onTauriStageEvent,
  resolveDaemonConnection,
  sendStageMsg,
  toggleWindow,
} from "../lib/tauriBridge";

const RECENT_IDLE_MS = 180_000;
const HUD_MODES: HudMode[] = ["bar", "notch", "orb", "dock", "simple"];

function isActiveOrRecentIdle(s: ScannedSessionItem, nowMs: number): boolean {
  if (s.phase === "running" || s.phase === "waiting") return true;
  if (s.phase === "idle" && s.mtimeMs > 0 && nowMs - s.mtimeMs < RECENT_IDLE_MS) {
    return true;
  }
  return false;
}

function clientInitials(client: string): string {
  const c = client.trim().toLowerCase();
  if (c === "antigravity") return "AG";
  if (c === "opencode") return "OC";
  if (c === "claude") return "CL";
  if (c === "codex") return "CX";
  if (c === "gemini") return "GM";
  if (c === "dsh") return "DS";
  return client.slice(0, 2).toUpperCase() || "AG";
}

function resolveHudWindowBox(
  mode: HudMode,
  position: HudPosition | undefined,
  expanded: boolean,
  hasFlight: boolean,
  hasPendingAsks = false
): { w: number; h: number; anchor: string } {
  const extraFlight = hasFlight && !expanded ? 28 : 0;
  const askBoost = expanded && hasPendingAsks ? 64 : 0;
  if (mode === "dock") {
    const anchor = position === "left" ? "left" : "right";
    return expanded
      ? { w: 396, h: 374 + askBoost, anchor }
      : { w: 74, h: 248, anchor };
  }
  if (mode === "orb") {
    const anchor =
      position && position !== "top-center" ? position : "top-right";
    return expanded
      ? { w: 410, h: 430 + askBoost, anchor }
      : { w: 96, h: 96 + extraFlight, anchor };
  }
  if (mode === "notch") {
    return expanded
      ? { w: 524, h: 416 + askBoost, anchor: "notch" }
      : { w: 524, h: 56 + extraFlight, anchor: "notch" };
  }
  if (mode === "simple") {
    const anchor = position ?? "top-center";
    return expanded
      ? { w: 430, h: 390 + askBoost, anchor }
      : { w: 316, h: 48 + extraFlight, anchor };
  }
  const anchor = position ?? "top-center";
  return expanded
    ? { w: 492, h: 420 + askBoost, anchor }
    : { w: 488, h: 60 + extraFlight, anchor };
}

export const HudView: React.FC = () => {
  const [client, setClient] = useState<DeckClient | null>(null);
  const [connected, setConnected] = useState(false);
  const [snapshot, setSnapshot] = useState<HudSnapshotPayload | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [focusShield, setFocusShield] = useState(false);
  const [draggingHud, setDraggingHud] = useState(false);
  const [answerDrafts, setAnswerDrafts] = useState<Record<string, string>>({});
  const [replyOpenId, setReplyOpenId] = useState<string | null>(null);
  const [replyDraft, setReplyDraft] = useState("");
  const [hudToast, setHudToast] = useState<string | null>(null);
  const [highlightedAskId, setHighlightedAskId] = useState<string | null>(null);
  const [cuStatus, setCuStatus] = useState<ComputerUseStatus | null>(null);
  const [showReceipt, setShowReceipt] = useState(false);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const shellRef = useRef<HTMLDivElement | null>(null);
  const closeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inputFocusedRef = useRef(false);
  const dragOriginRef = useRef<{ lastX: number; lastY: number; moved: boolean } | null>(null);
  const snapshotRef = useRef<HudSnapshotPayload | null>(null);
  snapshotRef.current = snapshot;
  const clientRef = useRef<DeckClient | null>(null);
  clientRef.current = client;

  const showToast = useCallback((msg: string) => {
    setHudToast(msg);
    setTimeout(() => {
      setHudToast((cur) => (cur === msg ? null : cur));
    }, 3600);
  }, []);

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
      const [snap, cuRes] = await Promise.all([
        dc.getSnapshot("24h"),
        dc.getComputerUseStatus().catch(() => null),
      ]);
      setSnapshot(snap);
      if (cuRes) setCuStatus(cuRes.computerUse);
      setConnected(true);
    } catch {
      setConnected(false);
    }
  }, []);

  useEffect(() => {
    let raf1 = 0;
    let raf2 = 0;
    raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => {
        void sendStageMsg({
          cmd: "stage_ready",
          monitorId: "primary",
          windowRole: "hud",
        });
      });
    });

    let stopSse: (() => void) | null = null;
    let unlistenStage: (() => void) | null = null;
    let debounceTimer: ReturnType<typeof setTimeout> | null = null;
    let alive = true;

    const boot = async () => {
      unlistenStage = await onTauriStageEvent((msg) => {
        if (!alive) return;
        if (msg.evt === "focus_shield_state") {
          setFocusShield(msg.active);
          if (msg.active) setExpanded(false);
        } else if (msg.evt === "hud_snapped") {
          const dc = clientRef.current;
          const curSettings = snapshotRef.current?.settings;
          if (dc && curSettings) {
            const patch: Record<string, unknown> = {
              position: msg.position,
              x: msg.x,
              y: msg.y,
            };
            if (msg.suggestedMode && curSettings.edgeAutoOrient !== false) {
              patch.hudMode = msg.suggestedMode;
            }
            void dc.updateSettings(patch).then((saved) => {
              if (alive) {
                setSnapshot((prev) => (prev ? { ...prev, settings: saved } : prev));
              }
            });
          }
        } else if (msg.evt === "hotkey_decision") {
          const curAsks = snapshotRef.current?.asks ?? [];
          const dc = clientRef.current;
          const target = curAsks[msg.slot - 1];
          if (!target || !dc) return;
          if (target.riskLevel === "high" || target.riskLevel === "critical") {
            setExpanded(true);
            setHighlightedAskId(target.askId);
            showToast(`#${target.fenceToken} 高危审批 (rk>=2) 请在抽屉内手动确认`);
            return;
          }
          void dc
            .decideAsk({
              askId: target.askId,
              fenceToken: target.fenceToken,
              action: msg.action,
              channel: "desktop",
            })
            .then(() => refresh(dc))
            .catch((err) => showToast(err instanceof Error ? err.message : String(err)));
        }
      });

      const conn = await resolveDaemonConnection();
      if (!alive || !conn) return;
      const dc = new DeckClient(conn.baseUrl, conn.token);
      setClient(dc);
      await refresh(dc);
      stopSse = dc.connectEvents({
        onStatusChange: (ok) => {
          if (alive) setConnected(ok);
        },
        onEvent: () => {
          if (!alive) return;
          if (debounceTimer) clearTimeout(debounceTimer);
          debounceTimer = setTimeout(() => {
            if (alive) void refresh(dc);
          }, 220);
        },
      });
    };
    void boot();
    return () => {
      alive = false;
      if (debounceTimer) clearTimeout(debounceTimer);
      if (closeTimerRef.current) clearTimeout(closeTimerRef.current);
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
      stopSse?.();
      unlistenStage?.();
    };
  }, [refresh, showToast]);

  useEffect(() => {
    applyGlassPrefs(loadGlassPrefs());
    const onStorage = (e: StorageEvent) => {
      if (e.key === GLASS_PREFS_STORAGE_KEY) {
        applyGlassPrefs(loadGlassPrefs());
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  useEffect(() => {
    const rawTheme = snapshot?.settings.theme ?? "light";
    const isLight =
      rawTheme === "light" ||
      (rawTheme === "auto" &&
        Boolean(window.matchMedia?.("(prefers-color-scheme: light)").matches));
    document.documentElement.dataset.theme = isLight ? "light" : "dark";
  }, [snapshot?.settings.theme]);

  const params = new URLSearchParams(window.location.search);
  const hashQuery = window.location.hash.includes("?")
    ? new URLSearchParams(window.location.hash.split("?")[1])
    : null;
  const modeOverride = (params.get("mode") ?? hashQuery?.get("mode")) as HudMode | null;
  const settings = snapshot?.settings;
  const hudMode: HudMode = modeOverride ?? settings?.hudMode ?? "bar";
  const lang = normalizeLang(settings?.language);
  const zh = lang === "zh";
  const showOnlyActive = settings?.hudShowOnlyActive ?? true;
  const maxEngines = Math.max(1, Math.min(12, settings?.hudMaxEngines ?? 6));
  const opacity = Math.max(0.45, Math.min(1, settings?.opacity ?? 0.94));
  const notchWidth = Math.max(120, Math.min(280, settings?.notchWidth ?? 180));
  const polarity = settings?.quotaPolarity ?? "remaining";

  const asks = snapshot?.asks ?? [];
  const allSessions = snapshot?.state.sessions ?? [];
  const activeFlights = snapshot?.pets?.activePlanes ?? [];
  const latestFlight = activeFlights[activeFlights.length - 1] ?? null;

  const activeSessions = useMemo(() => {
    const now = Date.now();
    return allSessions.filter((s) => isActiveOrRecentIdle(s, now));
  }, [allSessions]);

  const visibleSessions = useMemo(() => {
    if (showOnlyActive) return activeSessions;
    if (activeSessions.length > 0) return activeSessions;
    return allSessions.filter((s) => s.phase !== "ended").slice(0, maxEngines);
  }, [showOnlyActive, activeSessions, allSessions, maxEngines]);

  const engineChips = useMemo(
    () => visibleSessions.slice(0, maxEngines),
    [visibleSessions, maxEngines]
  );

  const liveCount = useMemo(
    () => activeSessions.filter((s) => s.phase === "running" || s.phase === "waiting").length,
    [activeSessions]
  );

  // Honest quota ring calculation: null when unknown (NEVER fabricated 100% or 15% floor)
  const quotaRings = useMemo(() => {
    let primaryUsed: number | null = null;
    let secondaryUsed: number | null = null;
    for (const p of snapshot?.quotas.providers ?? []) {
      for (const w of p.windows) {
        if (w.percent === null || w.percent === undefined) continue;
        const clamped = Math.max(0, Math.min(100, w.percent));
        const lbl = (w.name || "").toLowerCase();
        if (lbl.includes("week") || lbl.includes("7d") || lbl.includes("month")) {
          secondaryUsed = secondaryUsed === null ? clamped : Math.max(secondaryUsed, clamped);
        } else {
          primaryUsed = primaryUsed === null ? clamped : Math.max(primaryUsed, clamped);
        }
      }
    }
    const maxUsed = Math.max(primaryUsed ?? 0, secondaryUsed ?? 0);
    const toDisplay = (used: number | null): number | null => {
      if (used === null) return null;
      return polarity === "remaining" ? Math.max(0, 100 - used) : used;
    };
    return {
      primaryPct: toDisplay(primaryUsed),
      secondaryPct: toDisplay(secondaryUsed),
      maxUsed,
      hasData: primaryUsed !== null || secondaryUsed !== null,
    };
  }, [snapshot?.quotas.providers, polarity]);

  // Dynamically resize & anchor the native Tauri HUD window whenever mode/position/expanded changes
  useEffect(() => {
    if (draggingHud) return;
    const box = resolveHudWindowBox(
      hudMode,
      settings?.position,
      expanded,
      Boolean(latestFlight),
      asks.length > 0
    );
    void sendStageMsg({
      cmd: "resize_hud",
      monitorId: "primary",
      widthPx: box.w,
      heightPx: box.h,
      anchor: box.anchor,
      x: settings?.position === "custom" ? settings.x : undefined,
      y: settings?.position === "custom" ? settings.y : undefined,
    });
    const t1 = setTimeout(reportHitRects, 60);
    const t2 = setTimeout(reportHitRects, 220);
    return () => {
      clearTimeout(t1);
      clearTimeout(t2);
    };
  }, [
    hudMode,
    settings?.position,
    settings?.x,
    settings?.y,
    expanded,
    latestFlight,
    asks.length,
    draggingHud,
    reportHitRects,
  ]);

  // Apply persisted alwaysOnTop / hideFromCapture / clickThroughLocked once settings load
  useEffect(() => {
    if (!settings) return;
    void sendStageMsg({ cmd: "set_always_on_top", enabled: settings.alwaysOnTop ?? true });
    if (typeof settings.hideFromCapture === "boolean") {
      void sendStageMsg({ cmd: "set_hide_from_capture", hidden: settings.hideFromCapture });
    }
    if (typeof settings.clickThroughLocked === "boolean") {
      void sendStageMsg({ cmd: "set_click_through_lock", locked: settings.clickThroughLocked });
    }
  }, [settings?.alwaysOnTop, settings?.hideFromCapture, settings?.clickThroughLocked]);

  // Observe actual shell/pill/drawer size changes & transitions for pixel-exact hit rects
  useEffect(() => {
    reportHitRects();
    const ro = new ResizeObserver(() => reportHitRects());
    if (shellRef.current) ro.observe(shellRef.current);
    const onEnd = () => reportHitRects();
    const shell = shellRef.current;
    shell?.addEventListener("transitionend", onEnd);
    return () => {
      ro.disconnect();
      shell?.removeEventListener("transitionend", onEnd);
    };
  }, [expanded, snapshot, hudMode, latestFlight, reportHitRects]);

  const handleShellEnter = () => {
    if (closeTimerRef.current) {
      clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    if (!focusShield) setExpanded(true);
  };

  const handleShellLeave = () => {
    if (inputFocusedRef.current || draggingHud) return;
    if (closeTimerRef.current) clearTimeout(closeTimerRef.current);
    closeTimerRef.current = setTimeout(() => {
      if (!inputFocusedRef.current && !draggingHud) {
        setExpanded(false);
      }
    }, 200);
  };

  const startHudDrag = (e: React.PointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setDraggingHud(true);
    dragOriginRef.current = { lastX: e.screenX, lastY: e.screenY, moved: false };
  };

  const moveHudDrag = (e: React.PointerEvent<HTMLElement>) => {
    const orig = dragOriginRef.current;
    if (!orig) return;
    const dx = e.screenX - orig.lastX;
    const dy = e.screenY - orig.lastY;
    if (Math.abs(dx) + Math.abs(dy) >= 2) {
      orig.moved = true;
      orig.lastX = e.screenX;
      orig.lastY = e.screenY;
      void sendStageMsg({
        cmd: "move_hud",
        monitorId: "primary",
        deltaX: dx,
        deltaY: dy,
        snapEdge: false,
      });
    }
  };

  const endHudDrag = (e: React.PointerEvent<HTMLElement>) => {
    const orig = dragOriginRef.current;
    dragOriginRef.current = null;
    setDraggingHud(false);
    if (!orig) return;
    try {
      (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    } catch {
      // already released
    }
    if (orig.moved) {
      void sendStageMsg({
        cmd: "move_hud",
        monitorId: "primary",
        deltaX: 0,
        deltaY: 0,
        snapEdge: true,
        autoOrient: settings?.edgeAutoOrient ?? true,
      });
    } else {
      setExpanded((v) => !v);
    }
  };

  const isOffline = !connected || !snapshot;
  const isQuietReady =
    !isOffline &&
    activeSessions.length === 0 &&
    asks.length === 0 &&
    (showOnlyActive || visibleSessions.length === 0);

  const auraClass = `md-hud-aura ${
    isOffline
      ? "offline"
      : asks.length > 0 || quotaRings.maxUsed >= 90
      ? "bad"
      : quotaRings.maxUsed >= 70
      ? "warn"
      : ""
  } ${liveCount > 0 ? "fast" : ""}`;

  const decideAskSafe = async (
    askId: string,
    fenceToken: number,
    action: "allow-once" | "allow-always" | "deny" | "answer",
    answerText?: string
  ) => {
    if (!client) return;
    if (action === "answer" && !(answerText ?? "").trim()) {
      showToast(zh ? "请输入回答内容" : "Answer text cannot be empty");
      return;
    }
    try {
      await client.decideAsk({
        askId,
        fenceToken,
        action,
        channel: "desktop",
        answerText: answerText?.trim(),
      });
      if (action === "answer") {
        setAnswerDrafts((d) => ({ ...d, [askId]: "" }));
      }
      if (highlightedAskId === askId) setHighlightedAskId(null);
      await refresh(client);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err));
    }
  };

  const handleModeChange = (nextMode: HudMode) => {
    if (!client) return;
    void client
      .updateSettings({ hudMode: nextMode })
      .then((saved) => setSnapshot((prev) => (prev ? { ...prev, settings: saved } : prev)))
      .catch((err) => showToast(err instanceof Error ? err.message : String(err)));
  };

  const isDockRight = hudMode === "dock" && settings?.position !== "left";
  const outerC = 2 * Math.PI * 29;
  const innerC = 2 * Math.PI * 21;

  return (
    <div
      ref={containerRef}
      className={`hud-root ${hudMode === "notch" ? "mode-notch-root" : ""} ${
        hudMode === "dock" ? "mode-dock-root" : ""
      } ${isDockRight ? "mode-dock-right" : ""} ${focusShield ? "focus-shield-hidden" : ""}`}
      style={{ opacity }}
    >
      <div
        ref={shellRef}
        data-hit-id="hud-shell"
        className="hud-shell"
        onMouseEnter={handleShellEnter}
        onMouseLeave={handleShellLeave}
      >
        <div
          data-hit-id="hud-pill"
          className={`hud-pill mode-${hudMode} ${isQuietReady ? "is-ready" : ""} ${
            draggingHud ? "dragging" : ""
          }`}
        >
          {hudMode !== "orb" && <div className={auraClass} />}

          {/* MODE 1: Concentric Dual-Ring Orb + Floating Task Satellites */}
          {hudMode === "orb" ? (
            <div
              onPointerDown={startHudDrag}
              onPointerMove={moveHudDrag}
              onPointerUp={endHudDrag}
              onPointerCancel={endHudDrag}
              title={zh ? "拖拽停靠 · 点击展开" : "Drag to dock · Click to expand"}
            >
              <svg width="72" height="72" viewBox="0 0 72 72" className="hud-orb-svg">
                {/* Outer Ring: 5h / primary window */}
                <circle
                  cx="36"
                  cy="36"
                  r="29"
                  fill="none"
                  stroke="var(--track)"
                  strokeWidth="4"
                  strokeDasharray={quotaRings.primaryPct === null ? "4 4" : undefined}
                />
                {quotaRings.primaryPct !== null && (
                  <circle
                    cx="36"
                    cy="36"
                    r="29"
                    fill="none"
                    stroke={
                      asks.length > 0
                        ? "var(--warn)"
                        : quotaRings.maxUsed >= 90
                        ? "var(--bad)"
                        : "var(--ok)"
                    }
                    strokeWidth="4"
                    strokeLinecap="round"
                    strokeDasharray={`${(outerC * quotaRings.primaryPct) / 100} ${outerC}`}
                    transform="rotate(-90 36 36)"
                  />
                )}
                {/* Inner Ring: weekly / secondary window */}
                <circle
                  cx="36"
                  cy="36"
                  r="21"
                  fill="none"
                  stroke="var(--track)"
                  strokeWidth="3.2"
                  strokeDasharray={quotaRings.secondaryPct === null ? "3 4" : undefined}
                />
                {quotaRings.secondaryPct !== null && (
                  <circle
                    cx="36"
                    cy="36"
                    r="21"
                    fill="none"
                    stroke="var(--primary)"
                    strokeWidth="3.2"
                    strokeLinecap="round"
                    strokeDasharray={`${(innerC * quotaRings.secondaryPct) / 100} ${innerC}`}
                    transform="rotate(-90 36 36)"
                  />
                )}
                {/* Floating satellite task bubbles around rim */}
                {engineChips.slice(0, 5).map((s, idx) => {
                  const angle = (-Math.PI / 2) + ((idx + 1) * (Math.PI * 2)) / Math.max(5, engineChips.length + 1);
                  const sx = 36 + Math.cos(angle) * 34;
                  const sy = 36 + Math.sin(angle) * 34;
                  const fill =
                    s.phase === "waiting"
                      ? "#f59e0b"
                      : s.phase === "running"
                      ? "#3b82f6"
                      : "#34d399";
                  return (
                    <circle
                      key={s.id}
                      cx={sx}
                      cy={sy}
                      r="3.8"
                      fill={fill}
                      stroke="rgba(10,14,22,0.9)"
                      strokeWidth="1.2"
                    />
                  );
                })}
                <text
                  x="36"
                  y="39"
                  textAnchor="middle"
                  fill={isOffline ? "var(--warn)" : "var(--fg)"}
                  fontSize="12"
                  fontWeight="700"
                  className="tabular-nums"
                >
                  {isOffline
                    ? "OFF"
                    : asks.length > 0
                    ? `${asks.length}!`
                    : liveCount > 0
                    ? liveCount
                    : quotaRings.primaryPct !== null
                    ? `${Math.round(quotaRings.primaryPct)}%`
                    : "●"}
                </text>
              </svg>
            </div>
          ) : hudMode === "notch" ? (
            /* MODE 2: True Dual-Wing Notch (Left Wing | Cutout | Right Wing) */
            <>
              <div className="hud-notch-wing">
                {isOffline ? (
                  <span className="md-pill warn">{zh ? "离线" : "OFF"}</span>
                ) : asks.length > 0 ? (
                  <span className="md-pill warn tabular-nums">{asks.length} Ask</span>
                ) : (
                  <span className="eq" style={{ color: liveCount > 0 ? "var(--ok)" : "var(--muted)" }}>
                    <i /><i /><i />
                  </span>
                )}
                <div className="hud-engine-strip">
                  {engineChips.slice(0, 2).map((s) => (
                    <span key={s.id} className={`hud-engine-chip phase-${s.phase}`}>
                      <i className={`hud-chip-dot ${s.phase}`} />
                      <span>{fmtClientLabel(s.client)}</span>
                    </span>
                  ))}
                </div>
              </div>
              <div
                className="hud-notch-cutout"
                style={{ width: notchWidth }}
                onPointerDown={startHudDrag}
                onPointerMove={moveHudDrag}
                onPointerUp={endHudDrag}
                onPointerCancel={endHudDrag}
                title={zh ? "拖拽重定位 · 点击展开" : "Drag to move · Click to expand"}
              >
                <span className={`hud-ready-dot ${isOffline ? "offline" : ""}`} />
                <span className="hud-ready-label">
                  {isOffline
                    ? zh ? "重连中" : "Offline"
                    : liveCount > 0
                    ? `${liveCount} ${zh ? "运行" : "Live"}`
                    : t(lang, "hudReadyPill")}
                </span>
              </div>
              <div className="hud-notch-wing hud-notch-wing-right">
                <span className="md-pill mono tabular-nums">
                  {quotaRings.primaryPct !== null ? `${Math.round(quotaRings.primaryPct)}%` : "—"}
                </span>
                <button
                  type="button"
                  className="md-btn sm"
                  onClick={(e) => {
                    e.stopPropagation();
                    void focusCockpitTarget({ domain: "workspace" });
                  }}
                >
                  MapleOS
                </button>
              </div>
            </>
          ) : hudMode === "dock" ? (
            /* MODE 3: True Vertical Side-Edge Dock */
            <>
              <span
                className="hud-drag-grip"
                onPointerDown={startHudDrag}
                onPointerMove={moveHudDrag}
                onPointerUp={endHudDrag}
                onPointerCancel={endHudDrag}
                title={zh ? "拖拽停靠" : "Drag to dock"}
              >
                ⋮⋮
              </span>
              {isOffline ? (
                <span className="md-pill warn">OFF</span>
              ) : asks.length > 0 ? (
                <span className="md-pill warn tabular-nums">{asks.length}!</span>
              ) : (
                <span className={`hud-ready-dot ${isOffline ? "offline" : ""}`} />
              )}
              <div className="hud-dock-stack">
                {engineChips.length === 0 ? (
                  <span className="muted mono" style={{ fontSize: 10 }}>
                    0
                  </span>
                ) : (
                  engineChips.slice(0, 4).map((s) => (
                    <div
                      key={s.id}
                      className={`hud-dock-avatar phase-${s.phase}`}
                      title={`${fmtClientLabel(s.client)}: ${s.title || s.id}`}
                    >
                      {clientInitials(s.client)}
                    </div>
                  ))
                )}
              </div>
              <button
                type="button"
                className="md-btn sm"
                style={{ padding: "3px 6px", fontSize: 10 }}
                onClick={(e) => {
                  e.stopPropagation();
                  void focusCockpitTarget({ domain: "workspace" });
                }}
              >
                OS
              </button>
            </>
          ) : hudMode === "simple" ? (
            /* MODE 4: Ultra-Compact Simple Micro Pill */
            <>
              <span
                className="hud-drag-grip"
                onPointerDown={startHudDrag}
                onPointerMove={moveHudDrag}
                onPointerUp={endHudDrag}
                onPointerCancel={endHudDrag}
              >
                ⋮⋮
              </span>
              <span className={`hud-ready-dot ${isOffline ? "offline" : ""}`} />
              <span className="hud-ready-label tabular-nums">
                {isOffline
                  ? zh ? "离线" : "Offline"
                  : asks.length > 0
                  ? `${asks.length} ${zh ? "待批" : "Ask"}`
                  : liveCount > 0
                  ? `${liveCount} ${zh ? "活跃" : "Live"}`
                  : t(lang, "hudReadyPill")}
              </span>
              <button
                type="button"
                className="md-btn sm"
                onClick={(e) => {
                  e.stopPropagation();
                  void focusCockpitTarget({ domain: "workspace" });
                }}
              >
                MapleOS
              </button>
            </>
          ) : isOffline ? (
            /* MODE 5: Bar Mode (Offline state — strictly honest) */
            <div className="hud-ready-pill">
              <span
                className="hud-drag-grip"
                onPointerDown={startHudDrag}
                onPointerMove={moveHudDrag}
                onPointerUp={endHudDrag}
                onPointerCancel={endHudDrag}
              >
                ⋮⋮
              </span>
              <span className="hud-ready-dot offline" />
              <span className="hud-ready-label">
                {zh ? "守护进程重连中…" : "Daemon Offline…"}
              </span>
              <button
                type="button"
                className="md-btn sm"
                onClick={(e) => {
                  e.stopPropagation();
                  void focusCockpitTarget({ domain: "workspace" });
                }}
              >
                MapleOS
              </button>
            </div>
          ) : isQuietReady ? (
            <div className="hud-ready-pill">
              <span
                className="hud-drag-grip"
                onPointerDown={startHudDrag}
                onPointerMove={moveHudDrag}
                onPointerUp={endHudDrag}
                onPointerCancel={endHudDrag}
              >
                ⋮⋮
              </span>
              <span className="hud-ready-dot" />
              <span className="hud-ready-label">{t(lang, "hudReadyPill")}</span>
              {quotaRings.primaryPct !== null && (
                <span className="md-pill mono tabular-nums">
                  {Math.round(quotaRings.primaryPct)}%
                </span>
              )}
              <button
                type="button"
                className="md-btn sm"
                onClick={(e) => {
                  e.stopPropagation();
                  void focusCockpitTarget({ domain: "workspace" });
                }}
              >
                MapleOS
              </button>
            </div>
          ) : (
            <div className="hud-dock-ends">
              <div className="hud-end-left">
                <span
                  className="hud-drag-grip"
                  onPointerDown={startHudDrag}
                  onPointerMove={moveHudDrag}
                  onPointerUp={endHudDrag}
                  onPointerCancel={endHudDrag}
                >
                  ⋮⋮
                </span>
                {asks.length > 0 ? (
                  <span className="hud-ask-capsule md-pill warn tabular-nums">
                    {asks.length} Ask
                  </span>
                ) : (
                  <span className="eq" style={{ color: liveCount > 0 ? "var(--ok)" : "var(--muted)" }}>
                    <i /><i /><i />
                  </span>
                )}
              </div>

              <div className="hud-engine-strip">
                {engineChips.map((s) => (
                  <span
                    key={s.id}
                    className={`hud-engine-chip phase-${s.phase}`}
                    title={`${s.client}: ${s.title || s.id}`}
                  >
                    <i className={`hud-chip-dot ${s.phase}`} />
                    <span className="hud-chip-name">{fmtClientLabel(s.client)}</span>
                  </span>
                ))}
              </div>

              <div className="hud-end-right">
                <span className="hud-count-badge md-pill live tabular-nums">
                  {liveCount > 0 ? liveCount : visibleSessions.length}
                </span>
                <button
                  type="button"
                  className="md-btn sm"
                  onClick={(e) => {
                    e.stopPropagation();
                    void focusCockpitTarget({ domain: "workspace" });
                  }}
                >
                  MapleOS
                </button>
              </div>
            </div>
          )}
        </div>

        {/* FlightLayer Mini-Ribbon when a paper plane handoff is flying */}
        {latestFlight && !expanded && (
          <div className="hud-flight-ribbon">
            <span>✈</span>
            <span>
              {latestFlight.fromPet} → {latestFlight.toPet}: {latestFlight.summary}
            </span>
          </div>
        )}

        {/* Expanded Scrollable Drawer (zero click-through gap) */}
        {expanded && (
          <div className="hud-drawer-bridge">
            <div data-hit-id="hud-drawer" className="hud-drawer">
              <div className="hud-row">
                <strong>
                  {zh ? "MapleOS · 灵动 HUD" : "MapleOS · HUD"}
                </strong>
                <div className="hud-mode-strip">
                  {HUD_MODES.map((m) => (
                    <button
                      key={m}
                      type="button"
                      className={`hud-mode-pill ${hudMode === m ? "active" : ""}`}
                      onClick={() => handleModeChange(m)}
                    >
                      {m}
                    </button>
                  ))}
                </div>
              </div>

              {hudToast && <div className="hud-toast">{hudToast}</div>}

              {/* Stage 4: Live Safe Computer-Use Strip & Honest Quota Pulse inside HUD */}
              <div
                className="hud-row"
                data-testid="hud-stage4-strip"
                style={{ gap: 6, flexWrap: "wrap", padding: "4px 6px", borderRadius: 8, background: "var(--card-2)", border: "1px solid var(--line)" }}
              >
                <span className={`md-pill mono ${cuStatus?.emergencyStopActive ? "bad" : "ok"}`}>
                  CU:{cuStatus?.emergencyStopActive ? "STOPPED" : cuStatus?.mode ?? "dry-run"}
                </span>
                {snapshot?.quotas?.providers?.slice(0, 2).map((p) => {
                  const pct = p.windows?.[0]?.percent;
                  const rem = typeof pct === "number" && Number.isFinite(pct) ? Math.max(0, Math.round(100 - pct)) : null;
                  return (
                    <span
                      key={p.provider}
                      className={`md-pill mono tabular-nums ${rem !== null && rem <= 20 ? "bad" : ""}`}
                    >
                      {p.name || p.provider}: {rem !== null ? `${rem}%` : "—"}
                    </span>
                  );
                })}
                <div style={{ display: "flex", gap: 4, marginLeft: "auto" }}>
                  <button
                    type="button"
                    className={`md-btn sm ${showReceipt ? "primary" : ""}`}
                    data-testid="hud-receipt-toggle"
                    onClick={() => setShowReceipt((v) => !v)}
                  >
                    {zh ? "3D 小票" : "Receipt"}
                  </button>
                  {client && (
                    <button
                      type="button"
                      className={`md-btn sm ${cuStatus?.emergencyStopActive ? "primary" : "danger"}`}
                      data-testid="hud-cu-estop-btn"
                      onClick={() => {
                        if (cuStatus?.emergencyStopActive) {
                          void client
                            .resetComputerUseEmergencyStop()
                            .then((r) => {
                              setCuStatus(r.computerUse);
                              showToast(zh ? "已解除控机急停" : "Computer-use reset");
                            })
                            .catch(() => {});
                        } else {
                          void client
                            .triggerComputerUseEmergencyStop("HUD Emergency Stop")
                            .then((r) => {
                              setCuStatus(r.computerUse);
                              showToast(zh ? "■ 已触发控机急停" : "■ Emergency Stop active");
                            })
                            .catch(() => {});
                        }
                      }}
                    >
                      {cuStatus?.emergencyStopActive
                        ? zh
                          ? "恢复"
                          : "Reset"
                        : zh
                          ? "急停"
                          : "Stop"}
                    </button>
                  )}
                </div>
              </div>

              {showReceipt && snapshot && (
                <div data-testid="hud-receipt-drawer" style={{ margin: "4px 0" }}>
                  <Receipt3D
                    hostLabel={snapshot.state.hostLabel || "local"}
                    usage={snapshot.tokens}
                    quotas={snapshot.quotas?.providers ?? []}
                    sessionsTotal={snapshot.state.sessions.length}
                    sessionsRunning={liveCount}
                    theme={settings?.receiptTheme === "cyber" ? "cyber" : "thermal"}
                    currency={settings?.currency === "CNY" ? "CNY" : "USD"}
                    cnyRate={settings?.cnyRate ?? 7.25}
                    lang={lang}
                  />
                </div>
              )}

              {asks.length > 0 && (
                <div className="security-surface hud-security-box">
                  <div className="hud-row">
                    <span className="md-pill warn tabular-nums">
                      {asks.length} {zh ? "待批请求" : "Pending Asks"}
                    </span>
                    <span className="muted mono" style={{ fontSize: 10 }}>
                      {settings?.hotkeys?.chord ?? "Ctrl+Alt+Shift"}+1..9
                    </span>
                  </div>
                  {asks.map((ask, idx) => (
                    <HudApprovalCard
                      key={ask.askId}
                      ask={ask}
                      index={idx}
                      lang={lang}
                      compact
                      highlighted={highlightedAskId === ask.askId}
                      draftValue={answerDrafts[ask.askId] ?? ""}
                      onDraftChange={(val) =>
                        setAnswerDrafts((d) => ({ ...d, [ask.askId]: val }))
                      }
                      onInputFocus={() => {
                        inputFocusedRef.current = true;
                        void sendStageMsg({
                          cmd: "request_focus_for_input",
                          reason: "reply-box",
                        });
                      }}
                      onInputBlur={() => {
                        inputFocusedRef.current = false;
                        void sendStageMsg({ cmd: "restore_previous_foreground" });
                      }}
                      onDecide={decideAskSafe}
                    />
                  ))}
                </div>
              )}

              {visibleSessions.length === 0 ? (
                <div className="muted" style={{ fontSize: 11, textAlign: "center", padding: "4px 0" }}>
                  {isOffline
                    ? zh ? "守护进程离线，等待重连…" : "Daemon offline, reconnecting…"
                    : t(lang, "noActiveTasks")}
                </div>
              ) : (
                <div>
                  {visibleSessions.slice(0, maxEngines).map((s) => (
                    <div key={s.id} className="hud-session-row">
                      <div className="hud-row">
                        <span className="hud-session-label">
                          <i className={`hud-chip-dot ${s.phase}`} />
                          <span className="md-pill">{fmtClientLabel(s.client)}</span>
                          <span className="hud-session-title" title={s.title || s.id}>
                            {s.title || s.id}
                          </span>
                        </span>
                        <div style={{ display: "flex", gap: 4 }}>
                          <button
                            type="button"
                            className="md-btn sm"
                            onClick={() => {
                              setReplyOpenId((cur) => (cur === s.id ? null : s.id));
                              setReplyDraft("");
                            }}
                          >
                            {zh ? "指令" : "Send"}
                          </button>
                          <button
                            type="button"
                            className="md-btn sm"
                            onClick={() =>
                              void focusCockpitTarget({
                                domain: "workspace",
                                targetKind: "session",
                                targetId: s.id,
                              })
                            }
                          >
                            {zh ? "主控台" : "Open"}
                          </button>
                          <button
                            type="button"
                            className="md-btn sm"
                            onClick={() =>
                              void jumpToSessionWindow(s.id, s.client, s.projectPath).then((res) => {
                                if (res && !res.jumped) {
                                  void focusCockpitTarget({
                                    domain: "workspace",
                                    targetKind: "session",
                                    targetId: s.id,
                                  });
                                }
                              })
                            }
                          >
                            {zh ? "跳转" : "Jump"}
                          </button>
                        </div>
                      </div>
                      {replyOpenId === s.id && (
                        <div className="reply-row">
                          <input
                            className="md-input"
                            style={{ height: 26, fontSize: 11 }}
                            placeholder={t(lang, "replyPlaceholder")}
                            value={replyDraft}
                            onFocus={() => {
                              inputFocusedRef.current = true;
                              void sendStageMsg({
                                cmd: "request_focus_for_input",
                                reason: "reply-box",
                              });
                            }}
                            onBlur={() => {
                              inputFocusedRef.current = false;
                              void sendStageMsg({ cmd: "restore_previous_foreground" });
                            }}
                            onKeyDown={(e) => {
                              if (e.key === "Enter" && replyDraft.trim() && client) {
                                e.preventDefault();
                                void client
                                  .sendMessage(s.id, replyDraft.trim())
                                  .then(() => {
                                    setReplyDraft("");
                                    setReplyOpenId(null);
                                    showToast(zh ? "指令已下发" : "Prompt sent");
                                  })
                                  .catch((err) =>
                                    showToast(err instanceof Error ? err.message : String(err))
                                  );
                              }
                            }}
                            onChange={(e) => setReplyDraft(e.target.value)}
                          />
                          <button
                            type="button"
                            className="md-btn sm primary"
                            disabled={!replyDraft.trim()}
                            onClick={() => {
                              if (!client || !replyDraft.trim()) return;
                              void client
                                .sendMessage(s.id, replyDraft.trim())
                                .then(() => {
                                  setReplyDraft("");
                                  setReplyOpenId(null);
                                  showToast(zh ? "指令已下发" : "Prompt sent");
                                })
                                .catch((err) =>
                                  showToast(err instanceof Error ? err.message : String(err))
                                );
                            }}
                          >
                            {zh ? "发送" : "Go"}
                          </button>
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}

              <div className="hud-row" style={{ paddingTop: 4, borderTop: "1px solid var(--line)" }}>
                <button
                  type="button"
                  className="md-btn sm"
                  onClick={() => void toggleWindow("pet-strip")}
                >
                  {t(lang, "openPetStrip")}
                </button>
                <button
                  type="button"
                  className="md-btn sm primary"
                  onClick={() => void focusCockpitTarget({ domain: "workspace" })}
                >
                  {zh ? "打开 MapleOS" : "Open MapleOS"}
                </button>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
