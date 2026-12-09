import React, { Suspense, useCallback, useEffect, useMemo, useState } from "react";
import type { DecisionAction, HudMode, HudSettings } from "../contracts/types";
import type {
  HudSnapshotPayload,
  InstalledPetPack,
  IntelBriefingPayload,
  IntelDealsPayload,
  IntelResetsPayload,
  MeshPairQrPayload,
  MeshStatusPayload,
  PluginHealth,
  WearableFramePayload,
} from "../lib/apiTypes";
import { DeckClient } from "../lib/client";
import { normalizeLang, t } from "../lib/i18n";
import {
  checkForUpdates,
  getAutostart,
  jumpToSessionWindow,
  resolveDaemonConnection,
  sendStageMsg,
  setAutostart,
  toggleWindow,
  type UpdateCheckResult,
} from "../lib/tauriBridge";
import { Receipt3D } from "../components/Receipt3D";
import { ImBotPanel } from "../components/ImBotPanel";
import { PetSvg } from "../stage/PetSvg";

const WorkbenchPanel = React.lazy(() =>
  import("../components/WorkbenchPanel").then((m) => ({ default: m.WorkbenchPanel }))
);

type TabId = "overview" | "sessions" | "usage" | "pets" | "mesh" | "im" | "plugins" | "settings";

const SLOT_CSP_META =
  `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'" />`;

function injectStrictSlotCsp(html: string): string {
  if (/<head[^>]*>/i.test(html)) {
    return html.replace(/<head[^>]*>/i, (m) => `${m}\n${SLOT_CSP_META}`);
  }
  return `${SLOT_CSP_META}\n${html}`;
}

function fmtTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

function fmtUsd(usd: number | null): string {
  if (usd === null || !Number.isFinite(usd)) return "—";
  return `$${usd.toFixed(4)}`;
}

function phaseBadgeClass(phase: string): string {
  if (phase === "running") return "md-pill live";
  if (phase === "waiting") return "md-pill warn";
  if (phase === "idle") return "md-pill ok";
  return "md-pill";
}

function riskBadgeClass(risk: string): string {
  if (risk === "high" || risk === "critical") return "md-pill bad";
  if (risk === "medium") return "md-pill warn";
  return "md-pill ok";
}

export const CockpitApp: React.FC = () => {
  const [tab, setTab] = useState<TabId>("overview");
  const [client, setClient] = useState<DeckClient | null>(null);
  const [connected, setConnected] = useState(false);
  const [snapshot, setSnapshot] = useState<HudSnapshotPayload | null>(null);
  const [plugins, setPlugins] = useState<PluginHealth[]>([]);
  const [period, setPeriod] = useState<"24h" | "7d" | "30d">("24h");
  const [replyDrafts, setReplyDrafts] = useState<Record<string, string>>({});
  const [answerDrafts, setAnswerDrafts] = useState<Record<string, string>>({});
  const [statusBanner, setStatusBanner] = useState<string | null>(null);
  const [autostartOn, setAutostartOn] = useState(false);
  const [clickThroughLocked, setClickThroughLocked] = useState(false);
  const [hideFromCapture, setHideFromCapture] = useState(false);
  const [mirrorUrl, setMirrorUrl] = useState("");
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckResult | null>(null);
  const [intelResets, setIntelResets] = useState<IntelResetsPayload | null>(null);
  const [intelBriefing, setIntelBriefing] = useState<IntelBriefingPayload | null>(null);
  const [intelDeals, setIntelDeals] = useState<IntelDealsPayload | null>(null);
  const [petPacks, setPetPacks] = useState<InstalledPetPack[]>([]);
  const [packDirInput, setPackDirInput] = useState("");
  const [pluginDirInput, setPluginDirInput] = useState("");
  const [uiSlotHtml, setUiSlotHtml] = useState<{ id: string; title: string; html: string } | null>(null);
  const [selectedEnv, setSelectedEnv] = useState<string>("all");
  const [meshStatus, setMeshStatus] = useState<MeshStatusPayload | null>(null);
  const [meshQr, setMeshQr] = useState<MeshPairQrPayload | null>(null);
  const [pairUriInput, setPairUriInput] = useState("");
  const [wearableFrame, setWearableFrame] = useState<WearableFramePayload | null>(null);

  const settings: HudSettings | undefined = snapshot?.settings;
  const lang = normalizeLang(settings?.language);
  const theme = settings?.theme === "light" ? "light" : "dark";

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.classList.toggle("privacy", Boolean(settings?.privacyMode));
  }, [theme, settings?.privacyMode]);

  const refreshAll = useCallback(
    async (activeClient: DeckClient, curPeriod = period) => {
      try {
        const [snap, plugRes, packRes, resetsRes, briefRes, dealsRes, meshRes, wearRes] =
          await Promise.all([
            activeClient.getSnapshot(curPeriod),
            activeClient.listPlugins(),
            activeClient.listPetPacks(),
            activeClient.getIntelResets(false),
            activeClient.getIntelBriefing(false),
            activeClient.getIntelDeals(false),
            activeClient.getMeshStatus(),
            activeClient.getWearableFrame(),
          ]);
        setSnapshot(snap);
        setPlugins(plugRes.plugins);
        setPetPacks(packRes.packs);
        setIntelResets(resetsRes);
        setIntelBriefing(briefRes);
        setIntelDeals(dealsRes);
        setMeshStatus(meshRes);
        setWearableFrame(wearRes);
        setConnected(true);
      } catch (err) {
        setConnected(false);
        setStatusBanner(err instanceof Error ? err.message : String(err));
      }
    },
    [period]
  );

  useEffect(() => {
    const onMsg = (ev: MessageEvent) => {
      if (typeof ev.data === "object" && ev.data && ev.data.source) {
        const serialized = JSON.stringify(ev.data);
        if (serialized.length <= 65536) {
          setStatusBanner(`Plugin Slot [${ev.data.source}]: ${ev.data.action ?? "event"}`);
        }
      }
    };
    window.addEventListener("message", onMsg);
    return () => window.removeEventListener("message", onMsg);
  }, []);

  useEffect(() => {
    let stopSse: (() => void) | null = null;
    let alive = true;

    const boot = async () => {
      const conn = await resolveDaemonConnection();
      if (!alive || !conn) return;
      const dc = new DeckClient(conn.baseUrl, conn.token);
      setClient(dc);
      await refreshAll(dc, period);
      const auto = await getAutostart();
      if (alive) setAutostartOn(auto);

      stopSse = dc.connectEvents({
        onStatusChange: (ok) => {
          if (alive) setConnected(ok);
        },
        onEvent: (evt) => {
          if (!alive) return;
          if (["settings", "asks", "channel", "plugins", "pets", "intel", "mesh", "im"].includes(evt)) {
            void refreshAll(dc, period);
          }
        },
      });
    };

    void boot();
    return () => {
      alive = false;
      stopSse?.();
    };
  }, [period, refreshAll]);

  const updateSettings = async (patch: Partial<HudSettings>) => {
    if (!client) return;
    try {
      const saved = await client.updateSettings(patch);
      setSnapshot((prev) => (prev ? { ...prev, settings: saved } : prev));
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDecideAsk = async (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => {
    if (!client) return;
    try {
      await client.decideAsk({
        askId,
        fenceToken,
        action,
        channel: "desktop",
        answerText,
      });
      await refreshAll(client);
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSendSessionReply = async (sessionId: string) => {
    if (!client) return;
    const text = (replyDrafts[sessionId] ?? "").trim();
    if (!text) return;
    try {
      const res = await client.sendMessage(sessionId, text);
      setReplyDrafts((d) => ({ ...d, [sessionId]: "" }));
      setStatusBanner(`${res.state}: ${res.id}`);
      await refreshAll(client);
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleTogglePlugin = async (id: string, enabled: boolean) => {
    if (!client) return;
    try {
      await client.togglePlugin(id, enabled);
      await refreshAll(client);
    } catch (err) {
      setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const rawSessions = snapshot?.state.sessions ?? [];
  const rawAsks = snapshot?.asks ?? [];
  const meshPeers = snapshot?.meshPeers ?? meshStatus?.peers ?? [];
  const nodeOptions = useMemo(() => {
    const out: { id: string; label: string; online: boolean }[] = [];
    if (snapshot?.state.environmentId) {
      out.push({
        id: snapshot.state.environmentId,
        label: snapshot.state.hostLabel || "local",
        online: true,
      });
    }
    for (const p of meshPeers) {
      if (!out.some((n) => n.id === p.peer.environmentId)) {
        out.push({
          id: p.peer.environmentId,
          label: p.peer.hostLabel,
          online: p.connected,
        });
      }
    }
    return out;
  }, [snapshot?.state.environmentId, snapshot?.state.hostLabel, meshPeers]);

  const sessions = useMemo(
    () =>
      selectedEnv === "all"
        ? rawSessions
        : rawSessions.filter((s) => s.environmentId === selectedEnv),
    [rawSessions, selectedEnv]
  );
  const asks = useMemo(
    () =>
      selectedEnv === "all"
        ? rawAsks
        : rawAsks.filter((a) => a.environmentId === selectedEnv),
    [rawAsks, selectedEnv]
  );
  const quotas = snapshot?.quotas.providers ?? [];
  const agents = snapshot?.agents.agents ?? [];
  const petsState = snapshot?.pets;
  const usage = snapshot?.tokens ?? {
    period,
    source: "none",
    totals: { requests: 0, input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 },
    cost: { usd: null, cacheSavedUsd: 0, priced: 0, unpriced: 0, unpricedModels: [] },
    health: { avgLatencyMs: null, avgTtftMs: null, errorCount: 0, errorRate: null },
    byProvider: {},
    byModel: [],
  };

  const installedCount = useMemo(() => agents.filter((a) => a.installed).length, [agents]);

  const navItems: { id: TabId; label: string; badge?: number }[] = [
    { id: "overview", label: t(lang, "navOverview"), badge: asks.length || undefined },
    { id: "sessions", label: t(lang, "navSessions"), badge: sessions.length || undefined },
    { id: "usage", label: t(lang, "navUsage") },
    { id: "pets", label: t(lang, "navPets"), badge: petsState?.pets.length },
    { id: "mesh", label: t(lang, "navMesh"), badge: meshPeers.length || undefined },
    { id: "im", label: t(lang, "navIm") },
    { id: "plugins", label: t(lang, "navPlugins"), badge: plugins.length || undefined },
    { id: "settings", label: t(lang, "navSettings") },
  ];

  return (
    <div className="cockpit-shell">
      <aside className="cockpit-sidebar">
        <div className="brand-box">
          <div className="brand-mark" aria-hidden="true">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none">
              <path
                d="M12 3C7 4 4 8 4 13c0 4 3 7 8 8 5-1 8-4 8-8 0-5-3-9-8-10Z"
                stroke="currentColor"
                strokeWidth="2"
              />
              <circle cx="12" cy="11" r="2.5" fill="currentColor" />
            </svg>
          </div>
          <div>
            <div className="brand-title">{t(lang, "brandTitle")}</div>
            <div className="brand-sub">{t(lang, "brandSub")}</div>
          </div>
        </div>

        <nav className="nav-list" aria-label="Primary">
          {navItems.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${tab === item.id ? "active" : ""}`}
              onClick={() => setTab(item.id)}
            >
              <span>{item.label}</span>
              {item.badge !== undefined && (
                <span className="md-pill tabular">{item.badge}</span>
              )}
            </button>
          ))}
        </nav>

        <div className="sidebar-foot">
          <div className="host-capsule">
            <div className="host-row">
              <span className="muted">{t(lang, "hostLabel")}</span>
              <span className="tabular mono">{snapshot?.state.hostLabel || "local"}</span>
            </div>
            <div className="host-row">
              <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                <i className={`conn-dot ${connected ? "" : "off"}`} />
                {connected ? t(lang, "connected") : t(lang, "offline")}
              </span>
            </div>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
            <button type="button" className="md-btn sm" onClick={() => void toggleWindow("hud")}>
              {t(lang, "openHud")}
            </button>
            <button
              type="button"
              className="md-btn sm"
              onClick={() => void toggleWindow("pet-strip")}
            >
              {t(lang, "openPetStrip")}
            </button>
          </div>
        </div>
      </aside>

      <main className="cockpit-main">
        <header className="cockpit-header">
          <h1 className="header-title">
            {navItems.find((n) => n.id === tab)?.label}
          </h1>
          <div className="header-actions">
            {statusBanner && (
              <span className="md-pill warn" title={statusBanner}>
                {statusBanner.slice(0, 64)}
              </span>
            )}
            <button
              type="button"
              className="md-btn sm"
              onClick={() =>
                void updateSettings({ theme: theme === "dark" ? "light" : "dark" })
              }
            >
              {theme === "dark" ? t(lang, "themeDark") : t(lang, "themeLight")}
            </button>
            <button
              type="button"
              className="md-btn sm"
              onClick={() =>
                void updateSettings({ language: lang === "zh" ? "en" : "zh" })
              }
            >
              {lang === "zh" ? "中文 / EN" : "EN / 中文"}
            </button>
            <button
              type="button"
              className="md-btn sm primary"
              onClick={() => client && void refreshAll(client)}
            >
              {t(lang, "refresh")}
            </button>
          </div>
        </header>

        <div className="cockpit-body">
          {tab === "overview" && (
            <>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 10 }}>
                <button
                  type="button"
                  className={`md-btn sm ${selectedEnv === "all" ? "primary" : ""}`}
                  onClick={() => setSelectedEnv("all")}
                >
                  {t(lang, "allNodes")} ({rawSessions.length})
                </button>
                {nodeOptions.map((n) => (
                  <button
                    key={n.id}
                    type="button"
                    className={`md-btn sm ${selectedEnv === n.id ? "primary" : ""}`}
                    onClick={() => setSelectedEnv(n.id)}
                  >
                    {n.label} · {n.online ? "WSS" : "Offline"}
                  </button>
                ))}
              </div>
              <div className="kpi-grid">
                <div className="card">
                  <span className="kpi-sub">{t(lang, "activeSessions")}</span>
                  <div className="kpi-val tabular">
                    {sessions.filter((s) => s.phase === "running" || s.phase === "waiting").length} /{" "}
                    {sessions.length}
                  </div>
                  <span className="kpi-sub">
                    {t(lang, "flagshipAgents")}: {installedCount}/{agents.length || 108}
                  </span>
                </div>
                <div className="card">
                  <span className="kpi-sub">{t(lang, "pendingApprovals")}</span>
                  <div className="kpi-val tabular" style={{ color: asks.length ? "var(--warn)" : "var(--ok)" }}>
                    {asks.length}
                  </div>
                  <span className="kpi-sub">{t(lang, "fenceLabel")} Monotonic Guard</span>
                </div>
                <div className="card">
                  <span className="kpi-sub">Tokens ({usage.period})</span>
                  <div className="kpi-val tabular">{fmtTokens(usage.totals.total)}</div>
                  <span className="kpi-sub">
                    Cost: {fmtUsd(usage.cost.usd)}
                    {usage.cost.unpriced > 0 ? ` (+${usage.cost.unpriced} unpriced)` : ""}
                  </span>
                </div>
                <div className="card">
                  <span className="kpi-sub">{t(lang, "quotasTitle")}</span>
                  <div className="kpi-val tabular">{quotas.length}</div>
                  <span className="kpi-sub">
                    429 Alerts: {snapshot?.quotas.limitNotices.length ?? 0}
                  </span>
                </div>
              </div>

              <div className="two-col">
                <div className="card">
                  <div className="card-head">
                    <h2 className="card-title">{t(lang, "pendingApprovals")}</h2>
                    <span className="md-pill tabular">{asks.length}</span>
                  </div>
                  {asks.length === 0 ? (
                    <div className="empty-box">{t(lang, "noPendingAsks")}</div>
                  ) : (
                    <div className="ask-list">
                      {asks.map((ask) => (
                        <div key={ask.askId} className={`ask-card risk-${ask.riskLevel}`}>
                          <div className="session-top">
                            <span className="mono" style={{ fontSize: 12, fontWeight: 600 }}>
                              {ask.toolName || ask.kind}
                            </span>
                            <div style={{ display: "flex", gap: 6 }}>
                              <span className={riskBadgeClass(ask.riskLevel)}>
                                {ask.riskLevel}
                              </span>
                              <span className="md-pill tabular mono">
                                #{ask.fenceToken}
                              </span>
                            </div>
                          </div>
                          <div style={{ fontSize: 12.5 }}>{ask.summary}</div>
                          {ask.rawArgs && <pre className="ask-pre">{ask.rawArgs}</pre>}
                          {ask.kind === "question" ? (
                            <div className="reply-row">
                              <input
                                className="md-input"
                                value={answerDrafts[ask.askId] ?? ""}
                                onChange={(e) =>
                                  setAnswerDrafts((d) => ({ ...d, [ask.askId]: e.target.value }))
                                }
                                placeholder={t(lang, "answer")}
                              />
                              <button
                                type="button"
                                className="md-btn sm primary"
                                onClick={() =>
                                  void handleDecideAsk(
                                    ask.askId,
                                    ask.fenceToken,
                                    "answer",
                                    answerDrafts[ask.askId] ?? ""
                                  )
                                }
                              >
                                {t(lang, "answer")}
                              </button>
                            </div>
                          ) : (
                            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                              <button
                                type="button"
                                className="md-btn sm ok"
                                onClick={() =>
                                  void handleDecideAsk(ask.askId, ask.fenceToken, "allow-once")
                                }
                              >
                                {t(lang, "allowOnce")}
                              </button>
                              <button
                                type="button"
                                className="md-btn sm"
                                onClick={() =>
                                  void handleDecideAsk(ask.askId, ask.fenceToken, "allow-always")
                                }
                              >
                                {t(lang, "allowAlways")}
                              </button>
                              <button
                                type="button"
                                className="md-btn sm danger"
                                onClick={() =>
                                  void handleDecideAsk(ask.askId, ask.fenceToken, "deny")
                                }
                              >
                                {t(lang, "deny")}
                              </button>
                            </div>
                          )}
                        </div>
                      ))}
                    </div>
                  )}
                </div>

                <div className="card">
                  <div className="card-head">
                    <h2 className="card-title">{t(lang, "flagshipAgents")}</h2>
                    <span className="md-pill ok tabular">{installedCount}/{agents.length || 108}</span>
                  </div>
                  <div className="quota-grid" style={{ maxHeight: 320, overflowY: "auto" }}>
                    {agents.slice(0, 24).map((ag) => (
                      <div key={ag.id} className="switch-row">
                        <div>
                          <div style={{ fontWeight: 600 }}>{ag.name}</div>
                          <div className="muted mono" style={{ fontSize: 10.5 }}>
                            {ag.wslDistro ? `WSL: ${ag.wslDistro}` : ag.dataDir || ag.executable || ag.id}
                          </div>
                        </div>
                        <span className={ag.installed ? "md-pill ok" : "md-pill"}>
                          {ag.installed ? "Installed" : "Not Found"}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              </div>
            </>
          )}

          {tab === "sessions" && (
            <>
              <div className="card">
                <div className="card-head">
                  <h2 className="card-title">{t(lang, "activeSessions")}</h2>
                  <span className="md-pill tabular">{sessions.length}</span>
                </div>
                {sessions.length === 0 ? (
                  <div className="empty-box">{t(lang, "noSessions")}</div>
                ) : (
                  <div className="session-list">
                    {sessions.map((s) => (
                      <div key={s.id} className="session-card">
                        <div className="session-top">
                          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            {s.phase === "running" && (
                              <span className="eq" style={{ color: "var(--primary)" }}>
                                <i /><i /><i />
                              </span>
                            )}
                            <span className="session-title privacy-blur">{s.title || s.id}</span>
                          </div>
                          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                            <span className={phaseBadgeClass(s.phase)}>{s.phase}</span>
                            <span className="md-pill mono">source: {s.source.kind}</span>
                            {s.phase === "unknown" && s.unknown?.reason && (
                              <span className="md-pill warn mono">{s.unknown.reason}</span>
                            )}
                            <button
                              type="button"
                              className="md-btn sm"
                              onClick={() =>
                                void jumpToSessionWindow(s.id, s.client, s.projectPath)
                              }
                            >
                              {t(lang, "jumpWindow")}
                            </button>
                          </div>
                        </div>
                        <div className="session-meta privacy-blur">
                          <span className="md-pill">{s.client}</span>
                          <span className="mono">{s.projectPath || s.reason}</span>
                        </div>
                        <div className="reply-row">
                          <input
                            className="md-input"
                            placeholder={t(lang, "replyPlaceholder")}
                            value={replyDrafts[s.id] ?? ""}
                            onChange={(e) =>
                              setReplyDrafts((d) => ({ ...d, [s.id]: e.target.value }))
                            }
                            onKeyDown={(e) => {
                              if (e.key === "Enter") void handleSendSessionReply(s.id);
                            }}
                          />
                          <button
                            type="button"
                            className="md-btn sm primary"
                            onClick={() => void handleSendSessionReply(s.id)}
                          >
                            {t(lang, "sendReply")}
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
              <Suspense fallback={<div className="card">Loading T3 Workbench…</div>}>
                <WorkbenchPanel
                  client={client}
                  defaultRepo={sessions.find((s) => s.projectPath)?.projectPath ?? ""}
                  onNotice={(msg) => setStatusBanner(msg)}
                />
              </Suspense>
            </>
          )}

          {tab === "usage" && (
            <div className="two-col">
              <div className="card">
                <div className="card-head">
                  <h2 className="card-title">{t(lang, "quotasTitle")}</h2>
                  <div style={{ display: "flex", gap: 6 }}>
                    {(["24h", "7d", "30d"] as const).map((p) => (
                      <button
                        key={p}
                        type="button"
                        className={`md-btn sm ${period === p ? "primary" : ""}`}
                        onClick={() => setPeriod(p)}
                      >
                        {p}
                      </button>
                    ))}
                  </div>
                </div>
                {usage.totals.requests === 0 ? (
                  <div className="empty-box">{t(lang, "noUsage")}</div>
                ) : (
                  <div className="quota-grid">
                    {usage.byModel.map((m) => (
                      <div key={m.model} className="switch-row tabular">
                        <span className="mono">{m.model}</span>
                        <span>
                          {fmtTokens(m.totalTokens)} · {fmtUsd(m.costUsd)}
                        </span>
                      </div>
                    ))}
                  </div>
                )}

                {quotas.length === 0 ? (
                  <div className="empty-box">{t(lang, "noQuotas")}</div>
                ) : (
                  <div className="quota-grid">
                    {quotas.map((q) => (
                      <div key={q.id} className="session-card">
                        <div className="session-top">
                          <strong>{q.name}</strong>
                          <span className="md-pill">{q.provider}</span>
                        </div>
                        {q.windows.map((w) => {
                          const pct = w.percent;
                          const cls =
                            pct === null
                              ? "off"
                              : pct >= 90
                              ? "bad"
                              : pct >= 70
                              ? "warn"
                              : "ok";
                          return (
                            <div key={w.name} style={{ display: "grid", gap: 4 }}>
                              <div className="host-row tabular" style={{ fontSize: 11.5 }}>
                                <span>{w.name}</span>
                                <span>
                                  {pct === null ? t(lang, "missingPct") : `${pct.toFixed(1)}%`}
                                </span>
                              </div>
                              <div className="md-meter">
                                <i className={cls} style={{ width: `${pct ?? 0}%` }} />
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <Receipt3D
                hostLabel={snapshot?.state.hostLabel || "local"}
                usage={usage}
                quotas={quotas}
                sessionsTotal={sessions.length}
                sessionsRunning={snapshot?.state.running ?? 0}
                theme={settings?.receiptTheme === "cyber" ? "cyber" : "thermal"}
                lang={lang}
              />

              <div className="card" style={{ gridColumn: "1 / -1" }}>
                <div className="card-head">
                  <h2 className="card-title">Intel Radar (Reset Consensus, Briefing & Free Deals)</h2>
                  <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                    {intelResets?.offline && <span className="md-pill warn">Offline Mode</span>}
                    <span className="md-pill tabular">
                      Agreed: {intelResets?.agreedCount ?? 0} · Free: {intelDeals?.freeCount ?? 0}
                    </span>
                    <button
                      type="button"
                      className="md-btn sm"
                      onClick={async () => {
                        if (!client) return;
                        await client.refreshIntel();
                        await refreshAll(client);
                      }}
                    >
                      {t(lang, "refresh")}
                    </button>
                  </div>
                </div>
                <div className="settings-grid">
                  {(intelResets?.providers ?? []).map((pr) => (
                    <div key={pr.provider} className="switch-row">
                      <div>
                        <div style={{ fontWeight: 600 }}>{pr.label}</div>
                        <div className="muted" style={{ fontSize: 11 }}>
                          {pr.latest?.title || pr.comparison?.note || pr.provider}
                        </div>
                      </div>
                      <span className="md-pill">{pr.comparison?.consensus ?? "none"}</span>
                    </div>
                  ))}
                </div>
                {((intelBriefing?.hn.length ?? 0) > 0 || (intelDeals?.freeModels.length ?? 0) > 0) && (
                  <div className="quota-grid">
                    {(intelDeals?.freeModels ?? []).slice(0, 4).map((fm) => (
                      <div key={fm.id} className="switch-row">
                        <span className="mono">{fm.id}</span>
                        <span className="md-pill ok">:free</span>
                      </div>
                    ))}
                    {(intelBriefing?.hn ?? []).slice(0, 3).map((item) => (
                      <div key={item.id} className="switch-row">
                        <span>{item.title}</span>
                        <span className="md-pill tabular">{item.points ?? 0} pts</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}

          {tab === "pets" && (
            <div className="two-col">
              <div className="card">
                <div className="card-head">
                  <h2 className="card-title">{t(lang, "skinLabel")}</h2>
                  <button
                    type="button"
                    className={`md-btn sm ${petsState?.focusShield ? "warn" : ""}`}
                    onClick={() =>
                      client && void client.setFocusShield(!petsState?.focusShield)
                    }
                  >
                    {t(lang, "focusShieldLabel")}:{" "}
                    {petsState?.focusShield ? "ON" : "OFF"}
                  </button>
                </div>
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                  {(["cyber", "ink", "spirit", "pixel"] as const).map((sk) => (
                    <button
                      key={sk}
                      type="button"
                      className={`md-btn ${(settings?.pet.skin ?? "cyber") === sk ? "primary" : ""}`}
                      onClick={() =>
                        void updateSettings({
                          pet: { ...(settings?.pet ?? { enabled: true, skin: sk, size: "md", x: -1, y: -1, autoBubble: true, showRing: true, interactive: true }), skin: sk },
                        })
                      }
                    >
                      {sk.toUpperCase()}
                    </button>
                  ))}
                </div>
                <div style={{ display: "grid", placeItems: "center", padding: 18 }}>
                  <PetSvg
                    skin={settings?.pet.skin ?? "cyber"}
                    mood={petsState?.pets[0]?.mood ?? "idle"}
                    size={128}
                  />
                </div>
              </div>

              <div className="card">
                <div className="card-head">
                  <h2 className="card-title">Stage Companions</h2>
                  <span className="md-pill tabular">{petsState?.pets.length ?? 0} / 6</span>
                </div>
                <div className="quota-grid">
                  {(petsState?.pets ?? []).map((p) => (
                    <div key={p.petId} className="switch-row">
                      <span>{p.displayName}</span>
                      <span className="md-pill">{p.mood}</span>
                    </div>
                  ))}
                </div>

                <div className="card-head" style={{ marginTop: 8 }}>
                  <h3 className="card-title">PetPack v1 (Transparent WebM / SVG Packs)</h3>
                  <span className="md-pill tabular">{petPacks.length}</span>
                </div>
                <div className="reply-row">
                  <input
                    className="md-input"
                    placeholder="Local PetPack v1 folder path…"
                    value={packDirInput}
                    onChange={(e) => setPackDirInput(e.target.value)}
                  />
                  <button
                    type="button"
                    className="md-btn sm primary"
                    onClick={async () => {
                      if (!client || !packDirInput.trim()) return;
                      try {
                        await client.importPetPack(packDirInput.trim());
                        setPackDirInput("");
                        await refreshAll(client);
                      } catch (err) {
                        setStatusBanner(err instanceof Error ? err.message : String(err));
                      }
                    }}
                  >
                    Import Pack
                  </button>
                </div>
                <div className="quota-grid">
                  {petPacks.map((pk) => {
                    const skinVal = `pack:${pk.manifest.id}`;
                    const active = settings?.pet.skin === skinVal;
                    return (
                      <div key={pk.manifest.id} className="switch-row">
                        <div>
                          <div style={{ fontWeight: 600 }}>
                            {lang === "zh" ? pk.manifest.name.zh : pk.manifest.name.en}
                          </div>
                          <div className="muted mono" style={{ fontSize: 10.5 }}>
                            {pk.manifest.id} · {pk.manifest.renderer}
                            {pk.primaryWebm ? ` · ${pk.primaryWebm}` : ""}
                          </div>
                        </div>
                        <div style={{ display: "flex", gap: 6 }}>
                          <button
                            type="button"
                            className={`md-btn sm ${active ? "primary" : ""}`}
                            onClick={() =>
                              void updateSettings({
                                pet: { ...(settings?.pet ?? { enabled: true, skin: skinVal, size: "md", x: -1, y: -1, autoBubble: true, showRing: true, interactive: true }), skin: skinVal },
                              })
                            }
                          >
                            {active ? "Active" : "Use"}
                          </button>
                          <button
                            type="button"
                            className="md-btn sm danger"
                            onClick={async () => {
                              if (!client) return;
                              try {
                                await client.deletePetPack(pk.manifest.id);
                                await refreshAll(client);
                              } catch (err) {
                                setStatusBanner(err instanceof Error ? err.message : String(err));
                              }
                            }}
                          >
                            Del
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          )}

          {tab === "mesh" && (
            <div className="two-col">
              <div className="card">
                <div className="card-head">
                  <h2 className="card-title">{t(lang, "navMesh")}</h2>
                  <span className="md-pill tabular">
                    {meshStatus?.discovery.tailscaleOnline ? "Tailscale Online" : "LAN / Self-Signed TLS"}
                  </span>
                </div>
                <div className="switch-row">
                  <span>Environment ID</span>
                  <span className="mono">{meshStatus?.environmentId ?? snapshot?.state.environmentId ?? "—"}</span>
                </div>
                <div className="switch-row">
                  <span>Pinned TLS SHA-256</span>
                  <span className="mono" style={{ fontSize: 10.5 }}>
                    {meshStatus?.tlsPinSha256 ? `${meshStatus.tlsPinSha256.slice(0, 16)}…${meshStatus.tlsPinSha256.slice(-8)}` : "—"}
                  </span>
                </div>
                <div className="switch-row">
                  <span>WSS Mesh Port</span>
                  <span className="mono tabular">{meshStatus?.meshPort ?? "—"}</span>
                </div>
                <div style={{ display: "flex", gap: 8, marginTop: 8, marginBottom: 8 }}>
                  <button
                    type="button"
                    className="md-btn sm primary"
                    onClick={async () => {
                      if (!client) return;
                      try {
                        const qr = await client.createMeshPairQr(300);
                        setMeshQr(qr);
                      } catch (err) {
                        setStatusBanner(err instanceof Error ? err.message : String(err));
                      }
                    }}
                  >
                    Generate #pair QR
                  </button>
                </div>
                {meshQr && (
                  <div className="card" style={{ marginBottom: 10 }}>
                    <img
                      alt="Mesh Pairing QR"
                      src={`data:image/svg+xml;utf8,${encodeURIComponent(meshQr.qrSvg)}`}
                      style={{ width: 164, height: 164, borderRadius: 8, background: "#fff", padding: 6 }}
                    />
                    <div className="mono muted" style={{ fontSize: 10.5, marginTop: 6, wordBreak: "break-all" }}>
                      {meshQr.uri}
                    </div>
                  </div>
                )}
                <div className="reply-row">
                  <input
                    className="md-input"
                    placeholder="Paste peer magpie-deck://pair#pair=... URI…"
                    value={pairUriInput}
                    onChange={(e) => setPairUriInput(e.target.value)}
                  />
                  <button
                    type="button"
                    className="md-btn sm primary"
                    style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                    onClick={async () => {
                      if (!client || !pairUriInput.trim()) return;
                      try {
                        await client.pairMeshUri(pairUriInput.trim());
                        setPairUriInput("");
                        await refreshAll(client);
                      } catch (err) {
                        setStatusBanner(err instanceof Error ? err.message : String(err));
                      }
                    }}
                  >
                    Pair Node
                  </button>
                </div>
                <div className="quota-grid" style={{ marginTop: 8 }}>
                  {meshPeers.map((item) => (
                    <div key={item.peer.environmentId} className="switch-row">
                      <div>
                        <div style={{ fontWeight: 600 }}>{item.peer.hostLabel}</div>
                        <div className="muted mono" style={{ fontSize: 10.5 }}>
                          {item.peer.environmentId} · {item.connected ? "WSS Connected" : "Reconnecting"}
                          {item.latencyMs != null ? ` · ${item.latencyMs}ms` : ""}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="md-btn sm danger"
                        onClick={async () => {
                          if (!client) return;
                          try {
                            await client.deleteMeshPeer(item.peer.environmentId);
                            await refreshAll(client);
                          } catch (err) {
                            setStatusBanner(err instanceof Error ? err.message : String(err));
                          }
                        }}
                      >
                        Unpair
                      </button>
                    </div>
                  ))}
                </div>
              </div>

              <div className="card">
                <div className="card-head">
                  <h2 className="card-title">Wearable Bridge (&lt; 512B Frame &amp; Tier-1)</h2>
                  <span className="md-pill tabular">
                    {wearableFrame ? `${wearableFrame.bytes} / 512 B` : "—"}
                  </span>
                </div>
                <div className="switch-row">
                  <span>Lowest Remaining Quota</span>
                  <span className="mono tabular">
                    {wearableFrame?.qMinKnown != null ? `${wearableFrame.qMinKnown}%` : "— (unknown)"}
                  </span>
                </div>
                <div className="switch-row">
                  <span>High-Risk Circuit Breaker (rk &gt;= 2)</span>
                  <span className="md-pill ok">403 Enforced (Deny-Only on Wrist)</span>
                </div>
                {wearableFrame && (
                  <pre className="ask-pre" style={{ marginTop: 8, whiteSpace: "pre-wrap", wordBreak: "break-all" }}>
                    {wearableFrame.frameJson}
                  </pre>
                )}
              </div>
            </div>
          )}

          {tab === "im" && client && (
            <ImBotPanel
              client={client}
              lang={lang}
              onStatusMessage={(msg) => setStatusBanner(msg)}
            />
          )}

          {tab === "plugins" && (
            <div className="card">
              <div className="card-head">
                <h2 className="card-title">{t(lang, "navPlugins")}</h2>
                <span className="md-pill tabular">{plugins.length}</span>
              </div>
              <div className="reply-row">
                <input
                  className="md-input"
                  placeholder="Install external stdio-jsonrpc plugin folder (e.g. examples/external-echo-plugin)…"
                  value={pluginDirInput}
                  onChange={(e) => setPluginDirInput(e.target.value)}
                />
                <button
                  type="button"
                  className="md-btn sm primary"
                  style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                  onClick={async () => {
                    if (!client || !pluginDirInput.trim()) return;
                    try {
                      await client.installExternalPlugin(pluginDirInput.trim());
                      setPluginDirInput("");
                      await refreshAll(client);
                    } catch (err) {
                      setStatusBanner(err instanceof Error ? err.message : String(err));
                    }
                  }}
                >
                  Install RPC Plugin
                </button>
              </div>
              <div className="plugin-grid">
                {plugins.map((plug) => {
                  const isActive = plug.state === "active";
                  return (
                    <div key={plug.id} className="switch-row">
                      <div>
                        <div style={{ fontWeight: 600 }}>
                          {lang === "zh" ? plug.manifest.name.zh : plug.manifest.name.en}
                        </div>
                        <div className="muted mono" style={{ fontSize: 11 }}>
                          {plug.id} · {plug.manifest.tier} · v{plug.manifest.version} ·{" "}
                          {(plug.memoryBytesEstimate / 1_000_000).toFixed(1)} MB
                        </div>
                      </div>
                      <div style={{ display: "flex", gap: 6 }}>
                        {plug.manifest.uiSlot && isActive && (
                          <button
                            type="button"
                            className="md-btn sm"
                            onClick={async () => {
                              if (!client) return;
                              try {
                                const html = await client.getPluginUiSlotHtml(plug.id);
                                setUiSlotHtml({
                                  id: plug.id,
                                  title:
                                    lang === "zh"
                                      ? plug.manifest.uiSlot!.title.zh
                                      : plug.manifest.uiSlot!.title.en,
                                  html,
                                });
                              } catch (err) {
                                setStatusBanner(err instanceof Error ? err.message : String(err));
                              }
                            }}
                          >
                            Open Panel
                          </button>
                        )}
                        <button
                          type="button"
                          className={`md-btn sm ${isActive ? "ok" : ""}`}
                          onClick={() => void handleTogglePlugin(plug.id, !isActive)}
                        >
                          {isActive ? "ACTIVE" : typeof plug.state === "string" ? plug.state.toUpperCase() : "FAILED"}
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
              {uiSlotHtml && (
                <div className="card" style={{ marginTop: 10 }}>
                  <div className="card-head">
                    <h3 className="card-title">
                      Sandboxed UI Slot: {uiSlotHtml.title} ({uiSlotHtml.id})
                    </h3>
                    <button
                      type="button"
                      className="md-btn sm"
                      onClick={() => setUiSlotHtml(null)}
                    >
                      Close
                    </button>
                  </div>
                  <iframe
                    title={uiSlotHtml.id}
                    sandbox="allow-scripts"
                    srcDoc={injectStrictSlotCsp(uiSlotHtml.html)}
                    style={{
                      width: "100%",
                      height: 160,
                      border: "1px solid var(--line)",
                      borderRadius: "var(--r-sm)",
                      background: "var(--bg)",
                    }}
                  />
                </div>
              )}
            </div>
          )}

          {tab === "settings" && (
            <div className="card">
              <div className="card-head">
                <h2 className="card-title">{t(lang, "navSettings")}</h2>
              </div>
              <div className="settings-grid">
                <div className="field-row">
                  <span>{t(lang, "hudModeLabel")}</span>
                  <select
                    className="md-select"
                    value={settings?.hudMode ?? "bar"}
                    onChange={(e) =>
                      void updateSettings({ hudMode: e.target.value as HudMode })
                    }
                  >
                    <option value="bar">Bar (Top Pill)</option>
                    <option value="notch">Notch (Dual Wing)</option>
                    <option value="orb">Orb (Concentric Rings)</option>
                    <option value="dock">Dock (Side Strip)</option>
                  </select>
                </div>

                <div className="field-row">
                  <span>{t(lang, "themeLabel")}</span>
                  <select
                    className="md-select"
                    value={theme}
                    onChange={(e) =>
                      void updateSettings({
                        theme: e.target.value as "dark" | "light",
                      })
                    }
                  >
                    <option value="dark">{t(lang, "themeDark")}</option>
                    <option value="light">{t(lang, "themeLight")}</option>
                  </select>
                </div>

                <div className="field-row">
                  <span>{t(lang, "langLabel")}</span>
                  <select
                    className="md-select"
                    value={lang}
                    onChange={(e) =>
                      void updateSettings({ language: e.target.value })
                    }
                  >
                    <option value="zh">简体中文</option>
                    <option value="en">English</option>
                  </select>
                </div>

                <div className="switch-row">
                  <span>{t(lang, "privacyLabel")}</span>
                  <button
                    type="button"
                    className={`md-btn sm ${settings?.privacyMode ? "warn" : ""}`}
                    onClick={() =>
                      void updateSettings({ privacyMode: !settings?.privacyMode })
                    }
                  >
                    {settings?.privacyMode ? "ON" : "OFF"}
                  </button>
                </div>

                <div className="switch-row">
                  <span>{t(lang, "autostartLabel")}</span>
                  <button
                    type="button"
                    className={`md-btn sm ${autostartOn ? "ok" : ""}`}
                    onClick={async () => {
                      const next = await setAutostart(!autostartOn);
                      setAutostartOn(next);
                    }}
                  >
                    {autostartOn ? "ON" : "OFF"}
                  </button>
                </div>

                <div className="field-row">
                  <span>
                    HUD Opacity ({Math.round((settings?.opacity ?? 0.92) * 100)}%)
                  </span>
                  <input
                    type="range"
                    min={0.55}
                    max={1}
                    step={0.05}
                    value={settings?.opacity ?? 0.92}
                    onChange={(e) =>
                      void updateSettings({ opacity: Number(e.target.value) })
                    }
                  />
                </div>

                <div className="switch-row">
                  <span>OBS / Screen Capture Hide</span>
                  <button
                    type="button"
                    className={`md-btn sm ${hideFromCapture ? "warn" : ""}`}
                    onClick={() => {
                      const next = !hideFromCapture;
                      setHideFromCapture(next);
                      void sendStageMsg({ cmd: "set_hide_from_capture", hidden: next });
                    }}
                  >
                    {hideFromCapture ? "HIDDEN" : "VISIBLE"}
                  </button>
                </div>

                <div className="switch-row">
                  <span>Interactive Click-Through Lock</span>
                  <button
                    type="button"
                    className={`md-btn sm ${clickThroughLocked ? "primary" : ""}`}
                    onClick={() => {
                      const next = !clickThroughLocked;
                      setClickThroughLocked(next);
                      void sendStageMsg({ cmd: "set_click_through_lock", locked: next });
                    }}
                  >
                    {clickThroughLocked ? "LOCKED" : "PASS-THROUGH"}
                  </button>
                </div>

                <div className="field-row">
                  <span>Low-Conflict Hotkey Chord (non-Alt+1..9)</span>
                  <div className="reply-row">
                    <select
                      className="md-select"
                      value={settings?.hotkeys?.chord ?? "Ctrl+Alt+Shift"}
                      onChange={(e) =>
                        void updateSettings({
                          hotkeys: {
                            enabled: settings?.hotkeys?.enabled ?? true,
                            chord: e.target.value,
                            leader: settings?.hotkeys?.leader ?? "Alt+Shift+M",
                            onlyWhenPending: settings?.hotkeys?.onlyWhenPending ?? true,
                          },
                        })
                      }
                    >
                      <option value="Ctrl+Alt+Shift">Ctrl+Alt+Shift+1..9</option>
                      <option value="Ctrl+Shift">Ctrl+Shift+1..9</option>
                    </select>
                    <button
                      type="button"
                      className={`md-btn sm ${settings?.hotkeys?.enabled !== false ? "ok" : ""}`}
                      onClick={() =>
                        void updateSettings({
                          hotkeys: {
                            enabled: !(settings?.hotkeys?.enabled ?? true),
                            chord: settings?.hotkeys?.chord ?? "Ctrl+Alt+Shift",
                            leader: settings?.hotkeys?.leader ?? "Alt+Shift+M",
                            onlyWhenPending: settings?.hotkeys?.onlyWhenPending ?? true,
                          },
                        })
                      }
                    >
                      {settings?.hotkeys?.enabled !== false ? "ON" : "OFF"}
                    </button>
                  </div>
                </div>

                <div className="field-row">
                  <span>{t(lang, "mirrorLabel")}</span>
                  <div className="reply-row">
                    <input
                      className="md-input"
                      placeholder="https://github.com/hongmaple0820/magpie-deck/releases/latest/download/latest.json"
                      value={mirrorUrl}
                      onChange={(e) => setMirrorUrl(e.target.value)}
                    />
                    <button
                      type="button"
                      className="md-btn sm primary"
                      onClick={async () => {
                        const res = await checkForUpdates(mirrorUrl);
                        setUpdateInfo(res);
                      }}
                    >
                      {t(lang, "checkUpdate")}
                    </button>
                  </div>
                  {updateInfo && (
                    <span className="muted" style={{ fontSize: 11 }}>
                      {updateInfo.status}
                      {updateInfo.version ? ` · v${updateInfo.version}` : ""}
                      {updateInfo.message ? ` · ${updateInfo.message}` : ""}
                    </span>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>
      </main>
    </div>
  );
};
