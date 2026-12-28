import React, { Suspense, lazy, useEffect, useMemo, useState } from "react";
import { AttentionCenterDrawer } from "../components/AttentionCenterDrawer";
import { CommandPalette } from "../components/CommandPalette";
import {
  applyGlassPrefs,
  GLASS_PREFS_STORAGE_KEY,
  loadGlassPrefs,
  saveGlassPrefs,
  type GlassThemeMode,
  type GlassVisualPrefs,
} from "../components/GlassControlsPopover";
import type { HudSettings } from "../contracts/types";
import { normalizeLang, t } from "../lib/i18n";
import { notifyActiveContext, onTauriStageEvent } from "../lib/tauriBridge";
import { useCockpitData } from "../lib/useCockpitData";
import type { NavTabId } from "../pages/ControlRoomPage";
import type { VoiceWakeSignal } from "../pages/PetVoiceCenterPage";
import { AppRail } from "../shell/AppRail";
import { TopBar } from "../shell/TopBar";
import { useWorkspaceStore, type DomainId } from "../state/workspaceStore";

const WorkspaceView = lazy(() =>
  import("../workspace/WorkspaceView").then((m) => ({ default: m.WorkspaceView }))
);
const AgentsPage = lazy(() =>
  import("../pages/AgentsPage").then((m) => ({ default: m.AgentsPage }))
);
const DevicesPage = lazy(() =>
  import("../pages/DevicesPage").then((m) => ({ default: m.DevicesPage }))
);
const EcosystemDomain = lazy(() =>
  import("../domains/EcosystemDomain").then((m) => ({ default: m.EcosystemDomain }))
);
const UsagePage = lazy(() =>
  import("../pages/UsagePage").then((m) => ({ default: m.UsagePage }))
);
const SettingsPage = lazy(() =>
  import("../pages/SettingsPage").then((m) => ({ default: m.SettingsPage }))
);

export const CockpitApp: React.FC = () => {
  const ws = useWorkspaceStore();
  const { state: ui } = ws;

  const [focusRunId, setFocusRunId] = useState<string | null>(null);
  const [voiceWakeSignal, setVoiceWakeSignal] = useState<VoiceWakeSignal | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [attentionDrawerOpen, setAttentionDrawerOpen] = useState(false);
  const [period, setPeriod] = useState<"24h" | "7d" | "30d">("24h");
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
    () =>
      ui.hostFilter === "all"
        ? rawSessions
        : rawSessions.filter((s) => s.environmentId === ui.hostFilter),
    [rawSessions, ui.hostFilter]
  );

  const asks = useMemo(
    () =>
      ui.hostFilter === "all"
        ? rawAsks
        : rawAsks.filter((a) => a.environmentId === ui.hostFilter),
    [rawAsks, ui.hostFilter]
  );

  const localEnvId = data.snapshot?.state.environmentId;
  const hostAttentionEntries = useMemo(
    () =>
      ui.hostFilter === "all" || (localEnvId && ui.hostFilter === localEnvId)
        ? data.attentionEntries
        : [],
    [data.attentionEntries, ui.hostFilter, localEnvId]
  );

  const unmirroredAttentionEntries = useMemo(() => {
    const askIds = new Set(asks.map((a) => a.askId));
    return hostAttentionEntries.filter(
      (e) => !(e.kind === "approval" && askIds.has(e.sourceId))
    );
  }, [hostAttentionEntries, asks]);

  const totalNeedsYouCount = asks.length + unmirroredAttentionEntries.length;

  const activeCount = useMemo(
    () => sessions.filter((s) => s.phase === "running" || s.phase === "waiting").length,
    [sessions]
  );

  const runningRunsCount = useMemo(
    () =>
      data.collabRuns.filter((r) => r.run.status === "running" || r.run.status === "pending")
        .length,
    [data.collabRuns]
  );

  const onlinePeersCount = useMemo(
    () => meshPeers.filter((p) => p.connected).length,
    [meshPeers]
  );

  const activeRoomTitle = useMemo(() => {
    const target = ui.target;
    if (target.kind === "session") {
      const s = rawSessions.find((x) => x.id === target.sessionId);
      return (
        s?.title ||
        (target.sessionId === "__new__"
          ? zh
            ? "新建会话"
            : "New Session"
          : target.sessionId.slice(0, 12))
      );
    }
    if (target.kind === "group") {
      const g = data.botGroups.find((x) => x.id === target.groupId);
      return g ? `@ ${g.name}` : zh ? "多 Bot 群组" : "Bot Group";
    }
    if (target.kind === "dm") {
      const b = data.bots.find((x) => x.id === target.botId);
      return b ? `@${b.name}` : "Bot DM";
    }
    if (target.kind === "project") {
      const p = data.projects.find((x) => x.id === target.projectId);
      return p?.name || (zh ? "项目空间" : "Project");
    }
    return null;
  }, [ui.target, rawSessions, data.botGroups, data.bots, data.projects, zh]);

  // Broadcast active workspace context to HUD & PetStrip windows
  useEffect(() => {
    void notifyActiveContext({
      activeRoomTitle,
      activeSessionId:
        ui.target.kind === "session" && ui.target.sessionId !== "__new__"
          ? ui.target.sessionId
          : null,
      activePetId: null,
    });
  }, [activeRoomTitle, ui.target]);

  // Global keyboard shortcuts & cross-window Tauri stage events (HUD/Pet jump-back + Voice Wake)
  useEffect(() => {
    const triggerVoiceWake = (petId?: string | null, chord = "Ctrl+Alt+V", source = "hotkey") => {
      setVoiceWakeSignal((prev) => ({
        nonce: (prev?.nonce ?? 0) + 1,
        petId,
        chord,
        source,
      }));
      if (ui.domain === "ecosystem" && ui.ecosystemSub === "pets") {
        return;
      }
      data.setStatusBanner(
        zh
          ? `🎙 语音唤醒 (${chord}) 已就绪 — 可前往「生态 → 多桌宠与语音」或直接通过桌宠对话`
          : `🎙 Voice wake (${chord}) triggered`
      );
    };

    let lastEscAt = 0;
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (mod && key === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      } else if (mod && !e.shiftKey && !e.altKey && ["1", "2", "3", "4"].includes(key)) {
        e.preventDefault();
        const map: Record<string, DomainId> = {
          "1": "workspace",
          "2": "workflows",
          "3": "devices",
          "4": "ecosystem",
        };
        ws.setDomain(map[key]);
      } else if (mod && !e.shiftKey && !e.altKey && key === "b") {
        e.preventDefault();
        ws.toggleRailCollapsed();
      } else if (mod && !e.shiftKey && !e.altKey && key === "i") {
        e.preventDefault();
        ws.toggleInspector();
      } else if (mod && e.key === "\\") {
        e.preventDefault();
        ws.setStageMode(ui.stageMode === "pty" ? "chat" : "pty");
      } else if (e.ctrlKey && e.altKey && !e.shiftKey && key === "v") {
        e.preventDefault();
        triggerVoiceWake(null, "Ctrl+Alt+V", "in-app-hotkey");
      } else if (e.key === "Escape" && !e.repeat) {
        const now = Date.now();
        if (now - lastEscAt <= 500) {
          lastEscAt = 0;
          if (data.client) {
            void data.client
              .triggerComputerUseEmergencyStop("Global Double-Esc (Esc×2) in Cockpit")
              .then(() => {
                data.setStatusBanner(
                  zh
                    ? "■ 双击 Esc 急停已触发：所有控机操作已暂停并释放 gui:desktop 租约"
                    : "■ Double-Esc Emergency Stop engaged: computer-use halted & lease released"
                );
              })
              .catch(() => {});
          }
        } else {
          lastEscAt = now;
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);

    let unlistenTauri: (() => void) | null = null;
    void onTauriStageEvent((msg) => {
      if (msg.evt === "voice_wake_triggered") {
        triggerVoiceWake(msg.petId, msg.chord, "global-hotkey");
      } else if (msg.evt === "cockpit_focus_requested") {
        const dom = msg.domain as DomainId;
        if (msg.targetKind === "session" && msg.targetId) {
          ws.selectTarget(
            { kind: "session", sessionId: msg.targetId },
            { askId: msg.askId ?? null, openInspector: Boolean(msg.askId) }
          );
        } else if (msg.targetKind === "group" && msg.targetId) {
          ws.selectTarget({ kind: "group", groupId: msg.targetId });
        } else if (msg.targetKind === "dm" && msg.targetId) {
          ws.selectTarget({ kind: "dm", botId: msg.targetId });
        } else if (msg.targetKind === "project" && msg.targetId) {
          ws.selectTarget({ kind: "project", projectId: msg.targetId });
        } else if (
          dom === "workspace" ||
          dom === "workflows" ||
          dom === "devices" ||
          dom === "ecosystem" ||
          dom === "usage" ||
          dom === "settings"
        ) {
          ws.setDomain(dom);
        }
      }
    }).then((fn) => {
      unlistenTauri = fn;
    });

    const unsubSseWake = data.subscribeVoiceWake((ev) => {
      triggerVoiceWake(ev.petId, ev.chord, ev.source);
    });

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      unlistenTauri?.();
      unsubSseWake();
    };
  }, [
    data.subscribeVoiceWake,
    data.client,
    data.setStatusBanner,
    ui.domain,
    ui.ecosystemSub,
    ui.stageMode,
    ws.setDomain,
    ws.toggleRailCollapsed,
    ws.toggleInspector,
    ws.setStageMode,
    ws.selectTarget,
    zh,
  ]);

  const navigateByTab = (nextTab: NavTabId, targetId?: string) => {
    switch (nextTab) {
      case "overview":
        ws.selectTarget({ kind: "empty" });
        break;
      case "sessions":
        ws.selectTarget(
          targetId ? { kind: "session", sessionId: targetId } : { kind: "empty" }
        );
        break;
      case "projects":
        ws.selectTarget(
          targetId ? { kind: "project", projectId: targetId } : { kind: "empty" }
        );
        break;
      case "pets":
        ws.setEcosystemSub("pets");
        break;
      case "agents":
        if (targetId) setFocusRunId(targetId);
        ws.setDomain("workflows");
        break;
      case "devices":
        ws.setDomain("devices");
        break;
      case "gateway":
        ws.setEcosystemSub("gateway");
        break;
      case "bots":
        if (targetId) {
          ws.selectTarget({ kind: "dm", botId: targetId });
        } else {
          ws.setDomain("workspace");
        }
        break;
      case "capabilities":
        ws.setEcosystemSub("plugins");
        break;
      case "usage":
        ws.setDomain("usage");
        break;
      case "settings":
        ws.setDomain("settings");
        break;
    }
  };

  const paletteNavItems: { id: NavTabId; label: string; badge?: number }[] = [
    { id: "overview", label: zh ? "工作空间 (⌘1)" : "Workspace (⌘1)", badge: totalNeedsYouCount || activeCount || undefined },
    { id: "agents", label: zh ? "工作流与治理 (⌘2)" : "Workflows & SCALE (⌘2)", badge: runningRunsCount || undefined },
    { id: "devices", label: zh ? "多设备与手机伴侣 (⌘3)" : "Devices & Companion (⌘3)", badge: onlinePeersCount || undefined },
    { id: "gateway", label: zh ? "生态 / MCP 网关 (⌘4)" : "Ecosystem / MCP Gateway", badge: data.gatewayStatus?.exposedToolCount || undefined },
    { id: "pets", label: zh ? "生态 / 多桌宠与离线语音" : "Ecosystem / Pets & Voice", badge: data.snapshot?.pets?.pets.length || undefined },
    { id: "capabilities", label: zh ? "生态 / Skills 与插件" : "Ecosystem / Skills & Plugins", badge: data.plugins.length || undefined },
    { id: "usage", label: t(lang, "navUsage") },
    { id: "settings", label: t(lang, "navSettings") },
  ];

  const refresh = async () => {
    if (data.client) await data.refreshAll(data.client);
  };

  const handleClickPendingAsks = () => {
    setAttentionDrawerOpen(true);
  };

  return (
    <div className="maple-shell" data-testid="maple-shell">
      <AppRail
        lang={lang}
        activeDomain={ui.domain}
        pendingAsksCount={totalNeedsYouCount}
        activeSessionsCount={activeCount}
        runningRunsCount={runningRunsCount}
        onlinePeersCount={onlinePeersCount}
        botsCount={data.bots.length + data.botGroups.length}
        onSelectDomain={ws.setDomain}
      />

      <main className="cockpit-main">
        <TopBar
          lang={lang}
          connected={data.connected}
          statusBanner={data.statusBanner}
          onDismissBanner={() => data.setStatusBanner(null)}
          domain={ui.domain}
          activeRoomTitle={activeRoomTitle}
          showStageModeTabs={ui.domain === "workspace" && ui.target.kind === "session"}
          stageMode={ui.stageMode}
          onChangeStageMode={ws.setStageMode}
          railCollapsed={ui.railCollapsed}
          onToggleRail={ws.toggleRailCollapsed}
          inspectorOpen={ui.inspectorOpen}
          showInspectorToggle={ui.domain === "workspace" && ui.target.kind === "session"}
          onToggleInspector={ws.toggleInspector}
          hostFilter={ui.hostFilter}
          onChangeHostFilter={ws.setHostFilter}
          nodeOptions={nodeOptions}
          pendingAsksCount={totalNeedsYouCount}
          onClickPendingAsks={handleClickPendingAsks}
          onOpenPalette={() => setPaletteOpen(true)}
          themeMode={themeMode}
          glassPrefs={glassPrefs}
          onChangeGlassPrefs={handleUpdateGlassPrefs}
          onChangeTheme={(mode) => void data.updateSettings({ theme: mode })}
          onToggleLang={() => void data.updateSettings({ language: lang === "zh" ? "en" : "zh" })}
          onRefresh={() => void refresh()}
        />

        <div
          className={`cockpit-body${
            ui.domain === "workspace" || ui.domain === "ecosystem" ? " is-fluid is-flush" : ""
          }`}
        >
          <Suspense
            fallback={
              <div className="empty-box">{zh ? "加载 MapleOS 模块…" : "Loading MapleOS…"}</div>
            }
          >
            {ui.domain === "workspace" && (
              <WorkspaceView
                client={data.client}
                lang={lang}
                snapshot={data.snapshot}
                projects={data.projects}
                sessions={sessions}
                bots={data.bots}
                botGroups={data.botGroups}
                collabRuns={data.collabRuns}
                asks={asks}
                attentionEntries={unmirroredAttentionEntries}
                onlinePeersCount={onlinePeersCount}
                modelCatalog={data.modelCatalog}
                installedRuntimes={data.installedRuntimes}
                llmProviders={data.llmProviders}
                target={ui.target}
                stageMode={ui.stageMode}
                railWidthPx={ui.railWidthPx}
                railCollapsed={ui.railCollapsed}
                inspectorOpen={ui.inspectorOpen}
                highlightedAskId={ui.highlightedAskId}
                onSelectTarget={ws.selectTarget}
                onChangeStageMode={ws.setStageMode}
                onChangeRailWidth={ws.setRailWidthPx}
                onChangeInspectorOpen={ws.setInspectorOpen}
                onSelectRun={(rid) => {
                  setFocusRunId(rid);
                  ws.setDomain("workflows");
                }}
                onOpenWorkflows={() => ws.setDomain("workflows")}
                subscribeSessionStream={data.subscribeSessionStream}
                subscribeBotStream={data.subscribeBotStream}
                onDecideAsk={data.handleDecideAsk}
                onAckAttention={data.handleAckAttention}
                onResolveAttention={data.handleResolveAttention}
                onDismissAttention={data.handleDismissAttention}
                onRefresh={refresh}
                onNotice={data.setStatusBanner}
              />
            )}

            {ui.domain === "workflows" && (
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
                initialTab="workflows"
                initialRunId={focusRunId}
                onRefreshAgents={refresh}
                onNotice={data.setStatusBanner}
              />
            )}

            {ui.domain === "devices" && (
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

            {ui.domain === "ecosystem" && (
              <EcosystemDomain
                client={data.client}
                lang={lang}
                subTab={ui.ecosystemSub}
                onChangeSubTab={ws.setEcosystemSub}
                snapshot={data.snapshot}
                settings={settings}
                projects={data.projects}
                sessions={rawSessions}
                agentInstances={data.agentInstances}
                agentDefinitions={data.agentDefinitions}
                collabRuns={data.collabRuns}
                installedRuntimes={data.installedRuntimes}
                modelCatalog={data.modelCatalog}
                llmProviders={data.llmProviders}
                gatewayStatus={data.gatewayStatus}
                plugins={data.plugins}
                petPacks={data.petPacks}
                voiceWakeSignal={voiceWakeSignal}
                onUpdateSettings={data.updateSettings}
                onRefresh={refresh}
                onNotice={data.setStatusBanner}
              />
            )}

            {ui.domain === "usage" && (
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

            {ui.domain === "settings" && (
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
          </Suspense>
        </div>
      </main>

      <AttentionCenterDrawer
        open={attentionDrawerOpen}
        lang={lang}
        asks={asks}
        attentionEntries={hostAttentionEntries}
        onClose={() => setAttentionDrawerOpen(false)}
        onRefresh={async () => {
          if (data.client) await data.refreshAll(data.client);
        }}
        onFocusSession={(sessionId, askId) => {
          ws.setDomain("workspace");
          ws.selectTarget(
            { kind: "session", sessionId },
            { askId: askId ?? null, openInspector: true }
          );
        }}
        onDecideAsk={data.handleDecideAsk}
        onAckAttention={data.handleAckAttention}
        onResolveAttention={data.handleResolveAttention}
        onDismissAttention={data.handleDismissAttention}
      />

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
