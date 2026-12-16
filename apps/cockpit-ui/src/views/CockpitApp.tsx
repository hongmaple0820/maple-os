import React, { useEffect, useMemo, useState } from "react";
import { CommandPalette } from "../components/CommandPalette";
import type { HudSettings } from "../contracts/types";
import { normalizeLang, t } from "../lib/i18n";
import { toggleWindow } from "../lib/tauriBridge";
import { useCockpitData } from "../lib/useCockpitData";
import { AgentsPage } from "../pages/AgentsPage";
import { BotsPage } from "../pages/BotsPage";
import { CapabilitiesPage } from "../pages/CapabilitiesPage";
import { ControlRoomPage, type NavTabId } from "../pages/ControlRoomPage";
import { DevicesPage } from "../pages/DevicesPage";
import { ProjectsPage } from "../pages/ProjectsPage";
import { SessionsPage } from "../pages/SessionsPage";
import { SettingsPage } from "../pages/SettingsPage";
import { UsagePage } from "../pages/UsagePage";

const NavIcon: React.FC<{ id: NavTabId }> = ({ id }) => {
  switch (id) {
    case "overview":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="3" y="3" width="7" height="7" rx="1.5" />
          <rect x="14" y="3" width="7" height="7" rx="1.5" />
          <rect x="3" y="14" width="7" height="7" rx="1.5" />
          <rect x="14" y="14" width="7" height="7" rx="1.5" />
        </svg>
      );
    case "projects":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z" />
        </svg>
      );
    case "sessions":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <path d="M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H9l-5 4V6Z" />
        </svg>
      );
    case "agents":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <circle cx="6" cy="6" r="2.5" />
          <circle cx="18" cy="6" r="2.5" />
          <circle cx="12" cy="18" r="2.5" />
          <path d="M8.2 7.2 15.8 7.2M7.5 8.2 10.8 15.8M16.5 8.2 13.2 15.8" />
        </svg>
      );
    case "bots":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="4" y="7" width="16" height="12" rx="3" />
          <path d="M12 3v4M9 12h.01M15 12h.01M9 16h6" strokeLinecap="round" />
        </svg>
      );
    case "capabilities":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <path d="M12 3 14.6 8.5 20.5 9.3 16.2 13.4 17.3 19.3 12 16.4 6.7 19.3 7.8 13.4 3.5 9.3 9.4 8.5 12 3Z" />
        </svg>
      );
    case "devices":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="3" y="4" width="13" height="10" rx="2" />
          <rect x="15" y="10" width="6" height="10" rx="1.5" />
          <path d="M7 18h4" strokeLinecap="round" />
        </svg>
      );
    case "usage":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <path d="M4 19V9M10 19V5M16 19v-7M22 19v-4" strokeLinecap="round" />
        </svg>
      );
    default:
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <circle cx="12" cy="12" r="3" />
          <path d="M12 3v2.5M12 18.5V21M3 12h2.5M18.5 12H21M5.6 5.6l1.8 1.8M16.6 16.6l1.8 1.8M18.4 5.6l-1.8 1.8M7.4 16.6l-1.8 1.8" strokeLinecap="round" />
        </svg>
      );
  }
};

export const CockpitApp: React.FC = () => {
  const [tab, setTab] = useState<NavTabId>("overview");
  const [focusProjectId, setFocusProjectId] = useState<string | null>(null);
  const [focusSessionId, setFocusSessionId] = useState<string | null>(null);
  const [focusRunId, setFocusRunId] = useState<string | null>(null);
  const [focusBotId, setFocusBotId] = useState<string | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [period, setPeriod] = useState<"24h" | "7d" | "30d">("24h");
  const [selectedEnv, setSelectedEnv] = useState<string>("all");
  const [systemLight, setSystemLight] = useState<boolean>(() =>
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-color-scheme: light)").matches
  );

  const data = useCockpitData(period);
  const settings: HudSettings | undefined = data.snapshot?.settings;
  const lang = normalizeLang(settings?.language);
  const theme: "dark" | "light" =
    settings?.theme === "light"
      ? "light"
      : settings?.theme === "auto"
      ? systemLight
        ? "light"
        : "dark"
      : "dark";

  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-color-scheme: light)");
    if (!mq) return;
    const onChange = (e: MediaQueryListEvent) => setSystemLight(e.matches);
    mq.addEventListener?.("change", onChange);
    return () => mq.removeEventListener?.("change", onChange);
  }, []);

  useEffect(() => {
    if (!data.statusBanner) return;
    const timer = setTimeout(() => data.setStatusBanner(null), 6500);
    return () => clearTimeout(timer);
  }, [data.statusBanner, data.setStatusBanner]);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.classList.toggle("privacy", Boolean(settings?.privacyMode));
  }, [theme, settings?.privacyMode]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const rawSessions = data.snapshot?.state.sessions ?? [];
  const rawAsks = data.snapshot?.asks ?? [];
  const meshPeers = data.snapshot?.meshPeers ?? data.meshStatus?.peers ?? [];

  const nodeOptions = useMemo(() => {
    const out: { id: string; label: string; online: boolean; isLocal?: boolean }[] = [];
    if (data.snapshot?.state.environmentId) {
      out.push({
        id: data.snapshot.state.environmentId,
        label: data.snapshot.state.hostLabel || "local",
        online: true,
        isLocal: true,
      });
    }
    for (const p of meshPeers) {
      if (!out.some((n) => n.id === p.peer.environmentId)) {
        out.push({
          id: p.peer.environmentId,
          label: p.peer.hostLabel,
          online: p.connected,
          isLocal: false,
        });
      }
    }
    return out;
  }, [data.snapshot?.state.environmentId, data.snapshot?.state.hostLabel, meshPeers]);

  const sessions = useMemo(
    () => (selectedEnv === "all" ? rawSessions : rawSessions.filter((s) => s.environmentId === selectedEnv)),
    [rawSessions, selectedEnv]
  );
  const asks = useMemo(
    () => (selectedEnv === "all" ? rawAsks : rawAsks.filter((a) => a.environmentId === selectedEnv)),
    [rawAsks, selectedEnv]
  );
  const activeCount = useMemo(
    () => sessions.filter((s) => s.phase === "running" || s.phase === "waiting").length,
    [sessions]
  );
  const runningInstancesCount = useMemo(
    () => data.agentInstances.filter((i) => i.status === "running" || i.status === "starting").length,
    [data.agentInstances]
  );

  const primaryNav: { id: NavTabId; label: string; badge?: number }[] = [
    { id: "overview", label: t(lang, "navOverview"), badge: asks.length || undefined },
    { id: "projects", label: t(lang, "navProjects"), badge: data.projects.length || undefined },
    { id: "sessions", label: t(lang, "navSessions"), badge: activeCount || undefined },
    { id: "agents", label: t(lang, "navAgents"), badge: runningInstancesCount || undefined },
    { id: "bots", label: t(lang, "navBots"), badge: data.bots.length + data.botGroups.length || undefined },
    { id: "capabilities", label: t(lang, "navCapabilities"), badge: data.plugins.length || undefined },
    { id: "devices", label: t(lang, "navDevices"), badge: meshPeers.length || undefined },
  ];
  const utilityNav: { id: NavTabId; label: string }[] = [
    { id: "usage", label: t(lang, "navUsage") },
    { id: "settings", label: t(lang, "navSettings") },
  ];
  const allNav = [...primaryNav, ...utilityNav];
  const refresh = async () => {
    if (data.client) await data.refreshAll(data.client);
  };

  return (
    <div className="cockpit-shell">
      <aside className="cockpit-sidebar">
        <div className="brand-box">
          <div className="brand-mark" aria-hidden="true">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none">
              <path d="M12 3C7 4 4 8 4 13c0 4 3 7 8 8 5-1 8-4 8-8 0-5-3-9-8-10Z" stroke="currentColor" strokeWidth="2" />
              <circle cx="12" cy="11" r="2.5" fill="currentColor" />
            </svg>
          </div>
          <div style={{ minWidth: 0 }}>
            <div className="brand-title">{t(lang, "brandTitle")}</div>
            <div className="brand-sub">{t(lang, "brandSub")}</div>
          </div>
        </div>

        <nav className="nav-list" aria-label="Primary">
          {primaryNav.map((item) => (
            <button key={item.id} type="button" className={`nav-item ${tab === item.id ? "active" : ""}`} onClick={() => setTab(item.id)}>
              <span className="nav-item-label">
                <NavIcon id={item.id} />
                <span>{item.label}</span>
              </span>
              {item.badge !== undefined && <span className="md-pill tabular-nums">{item.badge}</span>}
            </button>
          ))}
          <div className="nav-divider">{t(lang, "utilityLabel")}</div>
          {utilityNav.map((item) => (
            <button key={item.id} type="button" className={`nav-item ${tab === item.id ? "active" : ""}`} onClick={() => setTab(item.id)}>
              <span className="nav-item-label">
                <NavIcon id={item.id} />
                <span>{item.label}</span>
              </span>
            </button>
          ))}
        </nav>

        <div className="sidebar-foot">
          <div className="host-capsule">
            <div className="host-row">
              <span className="muted">{t(lang, "hostLabel")}</span>
              <span className="host-name tabular-nums mono" title={data.snapshot?.state.hostLabel || "local"}>
                {data.snapshot?.state.hostLabel || "local"}
              </span>
            </div>
            <div className="host-row">
              <span style={{ display: "inline-flex", alignItems: "center", gap: 6, minWidth: 0 }}>
                <i className={`conn-dot ${data.connected ? "" : "off"}`} />
                <span className="host-name">{data.connected ? t(lang, "connected") : t(lang, "offline")}</span>
              </span>
            </div>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
            <button type="button" className="md-btn sm" onClick={() => void toggleWindow("hud")}>{t(lang, "openHud")}</button>
            <button type="button" className="md-btn sm" onClick={() => void toggleWindow("pet-strip")}>{t(lang, "openPetStrip")}</button>
          </div>
        </div>
      </aside>

      <main className="cockpit-main">
        <header className="cockpit-header">
          <h1 className="header-title">{allNav.find((n) => n.id === tab)?.label}</h1>
          <div className="header-actions">
            {!data.connected && (
              <span className="md-pill bad">
                {lang === "zh" ? "SSE 离线重连中…" : "SSE Reconnecting…"}
              </span>
            )}
            {data.statusBanner && (
              <button
                type="button"
                className="md-pill warn"
                style={{ cursor: "pointer", border: "none" }}
                title={data.statusBanner}
                onClick={() => data.setStatusBanner(null)}
              >
                {data.statusBanner.slice(0, 64)} ×
              </button>
            )}
            <button
              type="button"
              className="md-btn sm"
              onClick={() => setPaletteOpen(true)}
              title="Ctrl+K / Cmd+K"
            >
              <span>{t(lang, "commandPaletteTrigger")}</span>
              <span className="md-pill mono">Ctrl+K</span>
            </button>
            <button type="button" className="md-btn sm" onClick={() => void data.updateSettings({ theme: theme === "dark" ? "light" : "dark" })}>
              {theme === "dark" ? t(lang, "themeDark") : t(lang, "themeLight")}
            </button>
            <button type="button" className="md-btn sm" onClick={() => void data.updateSettings({ language: lang === "zh" ? "en" : "zh" })}>
              {lang === "zh" ? "中文 / EN" : "EN / 中文"}
            </button>
            <button type="button" className="md-btn sm primary" onClick={() => void refresh()}>
              {t(lang, "refresh")}
            </button>
          </div>
        </header>

        <div className="cockpit-body">
          {tab === "overview" && (
            <ControlRoomPage
              client={data.client}
              lang={lang}
              snapshot={data.snapshot}
              gatewayStatus={data.gatewayStatus}
              rawSessionsCount={rawSessions.length}
              sessions={sessions}
              asks={asks}
              instances={data.agentInstances}
              collabRuns={data.collabRuns}
              selectedEnv={selectedEnv}
              onSelectEnv={setSelectedEnv}
              nodeOptions={nodeOptions}
              onDecideAsk={data.handleDecideAsk}
              onNavigate={(nextTab, targetId) => {
                if (nextTab === "sessions" && targetId) setFocusSessionId(targetId);
                if (nextTab === "agents" && targetId) setFocusRunId(targetId);
                if (nextTab === "projects" && targetId) setFocusProjectId(targetId);
                setTab(nextTab);
              }}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}
          {tab === "projects" && (
            <ProjectsPage
              client={data.client}
              lang={lang}
              projects={data.projects}
              sessions={sessions}
              startFolders={data.snapshot?.state.startFolders ?? {}}
              initialProjectId={focusProjectId}
              onRefreshProjects={refresh}
              onNotice={data.setStatusBanner}
            />
          )}
          {tab === "sessions" && (
            <SessionsPage
              client={data.client}
              lang={lang}
              snapshot={data.snapshot}
              projects={data.projects}
              modelCatalog={data.modelCatalog}
              installedRuntimes={data.installedRuntimes}
              llmProviders={data.llmProviders}
              subscribeSessionStream={data.subscribeSessionStream}
              onDecideAsk={data.handleDecideAsk}
              initialSessionId={focusSessionId}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}
          {tab === "agents" && (
            <AgentsPage
              client={data.client}
              lang={lang}
              snapshot={data.snapshot}
              projects={data.projects}
              instances={data.agentInstances}
              definitions={data.agentDefinitions}
              collabRuns={data.collabRuns}
              installedRuntimes={data.installedRuntimes}
              modelCatalog={data.modelCatalog}
              llmProviders={data.llmProviders}
              initialRunId={focusRunId}
              onRefreshAgents={refresh}
              onNotice={data.setStatusBanner}
            />
          )}
          {tab === "bots" && (
            <BotsPage
              client={data.client}
              lang={lang}
              projects={data.projects}
              bots={data.bots}
              botGroups={data.botGroups}
              llmProviders={data.llmProviders}
              modelCatalog={data.modelCatalog}
              asks={asks}
              subscribeBotStream={data.subscribeBotStream}
              initialBotId={focusBotId}
              onNavigateTab={(nextTab, targetId) => {
                if (nextTab === "sessions" && targetId) setFocusSessionId(targetId);
                if (nextTab === "agents" && targetId) setFocusRunId(targetId);
                setTab(nextTab);
              }}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}
          {tab === "capabilities" && (
            <CapabilitiesPage
              client={data.client}
              lang={lang}
              plugins={data.plugins}
              petPacks={data.petPacks}
              petsState={data.snapshot?.pets}
              settings={settings}
              onUpdateSettings={data.updateSettings}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}
          {tab === "devices" && (
            <DevicesPage
              client={data.client}
              lang={lang}
              environmentId={data.snapshot?.state.environmentId}
              hostLabel={data.snapshot?.state.hostLabel}
              meshStatus={data.meshStatus}
              meshPeers={meshPeers}
              wearableFrame={data.wearableFrame}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}
          {tab === "usage" && (
            <UsagePage
              client={data.client}
              lang={lang}
              period={period}
              onChangePeriod={setPeriod}
              snapshot={data.snapshot}
              settings={settings}
              intelResets={data.intelResets}
              intelBriefing={data.intelBriefing}
              intelDeals={data.intelDeals}
              onUpdateSettings={data.updateSettings}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}
          {tab === "settings" && (
            <SettingsPage
              client={data.client}
              lang={lang}
              theme={theme}
              settings={settings}
              llmProviders={data.llmProviders}
              autostartOn={data.autostartOn}
              onAutostartChange={data.setAutostartOn}
              onUpdateSettings={data.updateSettings}
              onRefreshLlm={async () => {
                if (data.client) await data.refreshLlmAndModels(data.client);
              }}
              onNotice={data.setStatusBanner}
            />
          )}
        </div>
      </main>

      <CommandPalette
        open={paletteOpen}
        lang={lang}
        navItems={allNav}
        projects={data.projects}
        sessions={rawSessions}
        collabRuns={data.collabRuns}
        bots={data.bots}
        onClose={() => setPaletteOpen(false)}
        onSelect={(target) => {
          if (target.projectId) setFocusProjectId(target.projectId);
          if (target.sessionId) setFocusSessionId(target.sessionId);
          if (target.runId) setFocusRunId(target.runId);
          if (target.botId) setFocusBotId(target.botId);
          setTab(target.tab);
        }}
      />
    </div>
  );
};
