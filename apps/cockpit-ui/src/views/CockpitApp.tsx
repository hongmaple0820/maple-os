import React, { useEffect, useMemo, useState } from "react";
import { CommandPalette } from "../components/CommandPalette";
import { GatewayPolicyCard } from "../components/GatewayPolicyCard";
import {
  applyGlassPrefs,
  GLASS_PREFS_STORAGE_KEY,
  GlassControlsPopover,
  loadGlassPrefs,
  saveGlassPrefs,
  type GlassThemeMode,
  type GlassVisualPrefs,
} from "../components/GlassControlsPopover";
import type { HudSettings } from "../contracts/types";
import { normalizeLang, t } from "../lib/i18n";
import { onTauriStageEvent, toggleWindow } from "../lib/tauriBridge";
import { useCockpitData } from "../lib/useCockpitData";
import { AgentsPage } from "../pages/AgentsPage";
import { BotsPage } from "../pages/BotsPage";
import { CapabilitiesPage } from "../pages/CapabilitiesPage";
import { ControlRoomPage, type NavTabId } from "../pages/ControlRoomPage";
import { DevicesPage } from "../pages/DevicesPage";
import { PetVoiceCenterPage, type VoiceWakeSignal } from "../pages/PetVoiceCenterPage";
import { ProjectsPage } from "../pages/ProjectsPage";
import { SessionsPage } from "../pages/SessionsPage";
import { SettingsPage } from "../pages/SettingsPage";
import { UsagePage } from "../pages/UsagePage";

type PrimaryWorkspaceId = "workspace" | "agents" | "devices" | "ecosystem";
type ShellSectionId = PrimaryWorkspaceId | "usage" | "settings";
type WorkspaceSubTab = "pulse" | "sessions" | "projects" | "pets";
type DevicesSubTab = "mesh" | "gateway";
type EcosystemSubTab = "bots" | "extensions";

const WorkspaceIcon: React.FC<{ id: ShellSectionId }> = ({ id }) => {
  switch (id) {
    case "workspace":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="3" y="3" width="18" height="18" rx="2.5" />
          <path d="M9 3v18M9 12h12" />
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
    case "devices":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="3" y="4" width="13" height="10" rx="2" />
          <rect x="15" y="10" width="6" height="10" rx="1.5" />
          <path d="M7 18h4" strokeLinecap="round" />
        </svg>
      );
    case "ecosystem":
      return (
        <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="4" y="7" width="16" height="12" rx="3" />
          <path d="M12 3v4M9 12h.01M15 12h.01M9 16h6" strokeLinecap="round" />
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
  const [section, setSection] = useState<ShellSectionId>("workspace");
  const [workspaceSub, setWorkspaceSub] = useState<WorkspaceSubTab>("pulse");
  const [devicesSub, setDevicesSub] = useState<DevicesSubTab>("mesh");
  const [ecosystemSub, setEcosystemSub] = useState<EcosystemSubTab>("bots");

  const [focusProjectId, setFocusProjectId] = useState<string | null>(null);
  const [focusSessionId, setFocusSessionId] = useState<string | null>(null);
  const [focusRunId, setFocusRunId] = useState<string | null>(null);
  const [focusBotId, setFocusBotId] = useState<string | null>(null);
  const [voiceWakeSignal, setVoiceWakeSignal] = useState<VoiceWakeSignal | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [period, setPeriod] = useState<"24h" | "7d" | "30d">("24h");
  const [selectedEnv, setSelectedEnv] = useState<string>("all");
  const [systemLight, setSystemLight] = useState<boolean>(() =>
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-color-scheme: light)").matches
  );

  const data = useCockpitData(period);
  const settings: HudSettings | undefined = data.snapshot?.settings;
  const lang = normalizeLang(data.settingsOverride?.language ?? settings?.language);
  const zh = lang === "zh";
  const themeMode: GlassThemeMode = data.settingsOverride?.theme ?? settings?.theme ?? "light";
  const theme: "dark" | "light" =
    themeMode === "dark"
      ? "dark"
      : themeMode === "auto"
      ? systemLight
        ? "light"
        : "dark"
      : "light";
  const [glassPrefs, setGlassPrefs] = useState<GlassVisualPrefs>(() => loadGlassPrefs());

  useEffect(() => {
    applyGlassPrefs(glassPrefs);
  }, [glassPrefs]);

  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === GLASS_PREFS_STORAGE_KEY) {
        setGlassPrefs(loadGlassPrefs());
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  const handleUpdateGlassPrefs = (next: GlassVisualPrefs) => {
    setGlassPrefs(next);
    saveGlassPrefs(next);
  };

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
    const triggerLocalVoiceWake = (petId?: string | null, chord = "Ctrl+Alt+V", source = "hotkey") => {
      setSection("workspace");
      setWorkspaceSub("pets");
      setVoiceWakeSignal((prev) => ({
        nonce: (prev?.nonce ?? 0) + 1,
        petId,
        chord,
        source,
      }));
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      } else if (e.ctrlKey && e.altKey && !e.shiftKey && e.key.toLowerCase() === "v") {
        e.preventDefault();
        triggerLocalVoiceWake(null, "Ctrl+Alt+V", "in-app-hotkey");
      }
    };
    window.addEventListener("keydown", onKeyDown);

    let unlistenTauri: (() => void) | null = null;
    void onTauriStageEvent((msg) => {
      if (msg.evt === "voice_wake_triggered") {
        triggerLocalVoiceWake(msg.petId, msg.chord, "global-hotkey");
      }
    }).then((fn) => {
      unlistenTauri = fn;
    });

    const unsubSseWake = data.subscribeVoiceWake((ev) => {
      triggerLocalVoiceWake(ev.petId, ev.chord, ev.source);
    });

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      unlistenTauri?.();
      unsubSseWake();
    };
  }, [data.subscribeVoiceWake]);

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

  // Maps legacy NavTabId jumps (from ControlRoom, BotsPage, CommandPalette) into the 4-workspace architecture
  const navigateByTab = (nextTab: NavTabId, targetId?: string) => {
    switch (nextTab) {
      case "overview":
        setSection("workspace");
        setWorkspaceSub("pulse");
        break;
      case "sessions":
        if (targetId) setFocusSessionId(targetId);
        setSection("workspace");
        setWorkspaceSub("sessions");
        break;
      case "projects":
        if (targetId) setFocusProjectId(targetId);
        setSection("workspace");
        setWorkspaceSub("projects");
        break;
      case "pets":
        setSection("workspace");
        setWorkspaceSub("pets");
        break;
      case "agents":
        if (targetId) setFocusRunId(targetId);
        setSection("agents");
        break;
      case "devices":
        setSection("devices");
        setDevicesSub("mesh");
        break;
      case "gateway":
        setSection("devices");
        setDevicesSub("gateway");
        break;
      case "bots":
        if (targetId) setFocusBotId(targetId);
        setSection("ecosystem");
        setEcosystemSub("bots");
        break;
      case "capabilities":
        setSection("ecosystem");
        setEcosystemSub("extensions");
        break;
      case "usage":
        setSection("usage");
        break;
      case "settings":
        setSection("settings");
        break;
    }
  };

  // 4 Core Workspaces (consolidated from 9 flat admin tabs)
  const primaryWorkspaces: {
    id: PrimaryWorkspaceId;
    label: string;
    subtitle: string;
    badge?: number;
    badgeTone?: "warn" | "live";
  }[] = [
    {
      id: "workspace",
      label: zh ? "工作台" : "Workspace",
      subtitle: zh ? "总览 · 会话 · 项目 · 桌宠语音" : "Pulse · Sessions · Projects · Pets",
      badge: asks.length || activeCount || undefined,
      badgeTone: asks.length > 0 ? "warn" : "live",
    },
    {
      id: "agents",
      label: zh ? "Agent 与工作流" : "Agents & Workflows",
      subtitle: zh ? "编排 · 实例 · 模板" : "Collab · Instances · Templates",
      badge: runningInstancesCount || data.collabRuns.length || undefined,
      badgeTone: "live",
    },
    {
      id: "devices",
      label: zh ? "设备与网关" : "Devices & Gateway",
      subtitle: zh ? "Mesh · 手机 · MCP 权限" : "Mesh · Mobile · MCP Policy",
      badge: meshPeers.length || data.gatewayStatus?.exposedToolCount || undefined,
    },
    {
      id: "ecosystem",
      label: zh ? "Bot 与扩展" : "Bots & Extensions",
      subtitle: zh ? "渠道 · Skills · 插件" : "Channels · Skills · Plugins",
      badge: data.bots.length + data.botGroups.length || undefined,
    },
  ];

  const utilityNav: { id: "usage" | "settings"; label: string }[] = [
    { id: "usage", label: t(lang, "navUsage") },
    { id: "settings", label: t(lang, "navSettings") },
  ];

  const paletteNavItems: { id: NavTabId; label: string; badge?: number }[] = [
    { id: "overview", label: zh ? "工作台 / 总览脉搏" : "Workspace / Pulse", badge: asks.length || undefined },
    { id: "sessions", label: zh ? "工作台 / 统一会话与文件" : "Workspace / Sessions & Files", badge: activeCount || undefined },
    { id: "projects", label: zh ? "工作台 / 项目空间" : "Workspace / Projects", badge: data.projects.length || undefined },
    { id: "pets", label: zh ? "工作台 / 桌宠与语音中心" : "Workspace / Pets & Voice Center", badge: data.snapshot?.pets?.pets.length || undefined },
    { id: "agents", label: zh ? "Agent 与工作流" : "Agents & Workflows", badge: runningInstancesCount || undefined },
    { id: "devices", label: zh ? "设备与原生 MCP 网关" : "Devices & Native MCP Gateway", badge: meshPeers.length || undefined },
    { id: "bots", label: zh ? "Bot 与扩展 / Bot 渠道" : "Ecosystem / Bot Channels", badge: data.bots.length || undefined },
    { id: "capabilities", label: zh ? "Bot 与扩展 / Skills 与插件" : "Ecosystem / Skills & Plugins", badge: data.plugins.length || undefined },
    { id: "usage", label: t(lang, "navUsage") },
    { id: "settings", label: t(lang, "navSettings") },
  ];

  const headerTitle = useMemo(() => {
    if (section === "workspace") return zh ? "工作台" : "Workspace";
    if (section === "agents") return zh ? "Agent 与工作流" : "Agents & Workflows";
    if (section === "devices") return zh ? "设备与网关" : "Devices & Gateway";
    if (section === "ecosystem") return zh ? "Bot 与扩展" : "Bots & Extensions";
    if (section === "usage") return t(lang, "navUsage");
    return t(lang, "navSettings");
  }, [section, zh, lang]);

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
            <div className="brand-title">MapleOS</div>
            <div className="brand-sub">{zh ? "AI Native 协同工作站" : "AI Native Workstation"}</div>
          </div>
        </div>

        <nav className="nav-list" aria-label="Primary Workspaces">
          {primaryWorkspaces.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`nav-item nav-ws-item ${section === item.id ? "active" : ""}`}
              onClick={() => setSection(item.id)}
            >
              <span className="nav-item-label">
                <WorkspaceIcon id={item.id} />
                <span className="nav-ws-copy">
                  <span className="nav-ws-title">{item.label}</span>
                  <span className="nav-ws-sub">{item.subtitle}</span>
                </span>
              </span>
              {item.badge !== undefined && (
                <span className={`md-pill tabular-nums ${item.badgeTone ?? ""}`}>
                  {item.badge}
                </span>
              )}
            </button>
          ))}

          <div className="nav-divider">{t(lang, "utilityLabel")}</div>
          {utilityNav.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${section === item.id ? "active" : ""}`}
              onClick={() => setSection(item.id)}
            >
              <span className="nav-item-label">
                <WorkspaceIcon id={item.id} />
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
              {data.gatewayStatus?.policy && (
                <span className="md-pill mono" style={{ fontSize: 9.5 }}>
                  {data.gatewayStatus.policy.activeLevel}
                </span>
              )}
            </div>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
            <button type="button" className="md-btn sm" onClick={() => void toggleWindow("hud")}>
              {t(lang, "openHud")}
            </button>
            <button type="button" className="md-btn sm" onClick={() => void toggleWindow("pet-strip")}>
              {t(lang, "openPetStrip")}
            </button>
          </div>
        </div>
      </aside>

      <main className="cockpit-main">
        <header className="cockpit-header">
          <div style={{ display: "flex", alignItems: "center", gap: 14, minWidth: 0, flexWrap: "wrap" }}>
            <h1 className="header-title">{headerTitle}</h1>

            {section === "workspace" && (
              <div className="ws-subbar" role="tablist">
                <button
                  type="button"
                  role="tab"
                  aria-selected={workspaceSub === "pulse"}
                  className={`ws-subbtn ${workspaceSub === "pulse" ? "active" : ""}`}
                  onClick={() => setWorkspaceSub("pulse")}
                >
                  {zh ? "总览脉搏" : "Pulse"}
                  {asks.length > 0 && <span className="md-pill warn tabular-nums">{asks.length}</span>}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={workspaceSub === "sessions"}
                  className={`ws-subbtn ${workspaceSub === "sessions" ? "active" : ""}`}
                  onClick={() => setWorkspaceSub("sessions")}
                >
                  {zh ? "统一会话与文件" : "Sessions & Files"}
                  {activeCount > 0 && <span className="md-pill live tabular-nums">{activeCount}</span>}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={workspaceSub === "projects"}
                  className={`ws-subbtn ${workspaceSub === "projects" ? "active" : ""}`}
                  onClick={() => setWorkspaceSub("projects")}
                >
                  {zh ? "项目空间" : "Projects"}
                  {data.projects.length > 0 && <span className="md-pill tabular-nums">{data.projects.length}</span>}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={workspaceSub === "pets"}
                  className={`ws-subbtn ${workspaceSub === "pets" ? "active" : ""}`}
                  onClick={() => setWorkspaceSub("pets")}
                >
                  {zh ? "桌宠与语音" : "Pets & Voice"}
                  {(data.snapshot?.pets?.pets.length ?? 0) > 0 && (
                    <span className="md-pill tabular-nums">{data.snapshot?.pets?.pets.length}</span>
                  )}
                </button>
              </div>
            )}

            {section === "devices" && (
              <div className="ws-subbar" role="tablist">
                <button
                  type="button"
                  role="tab"
                  aria-selected={devicesSub === "mesh"}
                  className={`ws-subbtn ${devicesSub === "mesh" ? "active" : ""}`}
                  onClick={() => setDevicesSub("mesh")}
                >
                  {zh ? "多设备 Mesh 与穿戴" : "Mesh & Wearables"}
                  {meshPeers.length > 0 && <span className="md-pill tabular-nums">{meshPeers.length}</span>}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={devicesSub === "gateway"}
                  className={`ws-subbtn ${devicesSub === "gateway" ? "active" : ""}`}
                  onClick={() => setDevicesSub("gateway")}
                >
                  {zh ? "原生 MCP 网关" : "Native MCP Gateway"}
                  {data.gatewayStatus && (
                    <span className={`md-pill ${data.gatewayStatus.enabled ? "ok" : "warn"} mono`}>
                      {data.gatewayStatus.policy.activeLevel}
                    </span>
                  )}
                </button>
              </div>
            )}

            {section === "ecosystem" && (
              <div className="ws-subbar" role="tablist">
                <button
                  type="button"
                  role="tab"
                  aria-selected={ecosystemSub === "bots"}
                  className={`ws-subbtn ${ecosystemSub === "bots" ? "active" : ""}`}
                  onClick={() => setEcosystemSub("bots")}
                >
                  {zh ? "Bot 渠道中心" : "Bot Channels"}
                  {data.bots.length > 0 && <span className="md-pill tabular-nums">{data.bots.length}</span>}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={ecosystemSub === "extensions"}
                  className={`ws-subbtn ${ecosystemSub === "extensions" ? "active" : ""}`}
                  onClick={() => setEcosystemSub("extensions")}
                >
                  {zh ? "技能、MCP 与插件" : "Skills, MCP & Plugins"}
                  {data.plugins.length > 0 && <span className="md-pill tabular-nums">{data.plugins.length}</span>}
                </button>
              </div>
            )}
          </div>

          <div className="header-actions">
            {!data.connected && (
              <span className="md-pill bad">
                {zh ? "SSE 离线重连中…" : "SSE Reconnecting…"}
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
            <GlassControlsPopover
              lang={lang}
              themeMode={themeMode}
              prefs={glassPrefs}
              onChangePrefs={handleUpdateGlassPrefs}
              onChangeTheme={(mode) => void data.updateSettings({ theme: mode })}
            />
            <button type="button" className="md-btn sm" onClick={() => void data.updateSettings({ language: lang === "zh" ? "en" : "zh" })}>
              {lang === "zh" ? "中文 / EN" : "EN / 中文"}
            </button>
            <button type="button" className="md-btn sm primary" onClick={() => void refresh()}>
              {t(lang, "refresh")}
            </button>
          </div>
        </header>

        <div className={`cockpit-body${section === "workspace" && workspaceSub === "sessions" ? " is-fluid" : ""}`}>
          {section === "workspace" && workspaceSub === "pulse" && (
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
              onNavigate={navigateByTab}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}

          {section === "workspace" && workspaceSub === "sessions" && (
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

          {section === "workspace" && workspaceSub === "projects" && (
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

          {section === "workspace" && workspaceSub === "pets" && (
            <PetVoiceCenterPage
              client={data.client}
              lang={lang}
              petsState={data.snapshot?.pets}
              petPacks={data.petPacks}
              settings={settings}
              agentDefinitions={data.agentDefinitions}
              llmProviders={data.llmProviders}
              sessions={rawSessions}
              projects={data.projects}
              voiceWakeSignal={voiceWakeSignal}
              onUpdateSettings={data.updateSettings}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}

          {section === "agents" && (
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

          {section === "devices" && devicesSub === "mesh" && (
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

          {section === "devices" && devicesSub === "gateway" && (
            <GatewayPolicyCard
              client={data.client}
              lang={lang}
              gatewayStatus={data.gatewayStatus}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}

          {section === "ecosystem" && ecosystemSub === "bots" && (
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
              onNavigateTab={navigateByTab}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}

          {section === "ecosystem" && ecosystemSub === "extensions" && (
            <CapabilitiesPage
              client={data.client}
              lang={lang}
              plugins={data.plugins}
              onOpenPetsCenter={() => navigateByTab("pets")}
              onRefresh={refresh}
              onNotice={data.setStatusBanner}
            />
          )}

          {section === "usage" && (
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

          {section === "settings" && (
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
        navItems={paletteNavItems}
        projects={data.projects}
        sessions={rawSessions}
        collabRuns={data.collabRuns}
        bots={data.bots}
        onClose={() => setPaletteOpen(false)}
        onSelect={(target) => {
          navigateByTab(
            target.tab,
            target.sessionId ?? target.projectId ?? target.runId ?? target.botId
          );
        }}
      />
    </div>
  );
};
