import React from "react";
import {
  GlassControlsPopover,
  type GlassThemeMode,
  type GlassVisualPrefs,
} from "../components/GlassControlsPopover";
import { t, type Lang } from "../lib/i18n";
import type { DomainId, StageMode } from "../state/workspaceStore";

interface HostOption {
  id: string;
  label: string;
  online: boolean;
  isLocal?: boolean;
}

interface TopBarProps {
  lang: Lang;
  connected: boolean;
  statusBanner: string | null;
  onDismissBanner: () => void;
  domain: DomainId;
  activeRoomTitle: string | null;
  showStageModeTabs: boolean;
  stageMode: StageMode;
  onChangeStageMode: (mode: StageMode) => void;
  railCollapsed: boolean;
  onToggleRail: () => void;
  inspectorOpen: boolean;
  showInspectorToggle: boolean;
  onToggleInspector: () => void;
  hostFilter: string;
  onChangeHostFilter: (hostId: string) => void;
  nodeOptions: HostOption[];
  pendingAsksCount: number;
  onClickPendingAsks: () => void;
  onOpenPalette: () => void;
  themeMode: GlassThemeMode;
  glassPrefs: GlassVisualPrefs;
  onChangeGlassPrefs: (prefs: GlassVisualPrefs) => void;
  onChangeTheme: (mode: GlassThemeMode) => void;
  onToggleLang: () => void;
  onRefresh: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  lang,
  connected,
  statusBanner,
  onDismissBanner,
  domain,
  activeRoomTitle,
  showStageModeTabs,
  stageMode,
  onChangeStageMode,
  railCollapsed,
  onToggleRail,
  inspectorOpen,
  showInspectorToggle,
  onToggleInspector,
  hostFilter,
  onChangeHostFilter,
  nodeOptions,
  pendingAsksCount,
  onClickPendingAsks,
  onOpenPalette,
  themeMode,
  glassPrefs,
  onChangeGlassPrefs,
  onChangeTheme,
  onToggleLang,
  onRefresh,
}) => {
  const zh = lang === "zh";

  const domainTitle = (() => {
    switch (domain) {
      case "workspace":
        return zh ? "工作空间" : "Workspace";
      case "workflows":
        return zh ? "工作流与治理" : "Workflows";
      case "devices":
        return zh ? "设备与伴侣" : "Devices";
      case "ecosystem":
        return zh ? "生态与渠道" : "Ecosystem";
      case "usage":
        return t(lang, "navUsage");
      case "settings":
        return t(lang, "navSettings");
    }
  })();

  return (
    <header className="cockpit-header is-minimal-44" data-testid="cockpit-topbar">
      <div className="topbar-left">
        {domain === "workspace" && (
          <button
            type="button"
            className="md-btn sm topbar-icon-btn"
            title={
              railCollapsed
                ? zh
                  ? "展开工作区树 (⌘B)"
                  : "Expand workspace tree (⌘B)"
                : zh
                  ? "收起工作区树 (⌘B)"
                  : "Collapse workspace tree (⌘B)"
            }
            aria-label="Toggle workspace rail"
            onClick={onToggleRail}
          >
            ☰
          </button>
        )}

        <div className="topbar-host-pill" data-testid="topbar-host-switcher">
          <i className={`conn-dot ${connected ? "" : "off"}`} />
          <select
            className="topbar-host-select mono"
            aria-label={zh ? "切换目标主机" : "Switch Target Host"}
            value={hostFilter}
            onChange={(e) => onChangeHostFilter(e.target.value)}
          >
            <option value="all">
              {zh
                ? `全部设备 (${nodeOptions.length || 1})`
                : `All Devices (${nodeOptions.length || 1})`}
            </option>
            {nodeOptions.map((n) => (
              <option key={n.id} value={n.id}>
                {n.isLocal
                  ? zh
                    ? `本机 · ${n.label}`
                    : `Local · ${n.label}`
                  : `${n.online ? "●" : "○"} ${n.label}`}
              </option>
            ))}
          </select>
        </div>

        <span className="topbar-sep" aria-hidden="true" />
        <h1 className="header-title">{domainTitle}</h1>
        {domain === "workspace" && activeRoomTitle && (
          <span className="topbar-crumb" title={activeRoomTitle}>
            / {activeRoomTitle}
          </span>
        )}
      </div>

      {domain === "workspace" && showStageModeTabs && (
        <div className="ws-subbar topbar-stage-modes" role="tablist" aria-label="Workspace View Mode">
          {(
            [
              ["chat", zh ? "对话" : "Chat"],
              ["pty", zh ? "终端" : "Terminal"],
              ["files", zh ? "文件" : "Files"],
              ["workbench", zh ? "Git Diff" : "Git Diff"],
              ["tools", zh ? "MCP 工具" : "Tools"],
            ] as [StageMode, string][]
          ).map(([m, label]) => (
            <button
              key={m}
              type="button"
              role="tab"
              aria-selected={stageMode === m}
              className={`ws-subbtn${stageMode === m ? " active" : ""}`}
              onClick={() => onChangeStageMode(m)}
            >
              {label}
            </button>
          ))}
        </div>
      )}

      <div className="header-actions">
        {!connected && <span className="md-pill bad">{zh ? "离线" : "Offline"}</span>}

        {statusBanner && (
          <button
            type="button"
            className="md-pill warn"
            style={{
              cursor: "pointer",
              border: "none",
              maxWidth: 220,
              overflow: "hidden",
              textOverflow: "ellipsis",
            }}
            title={statusBanner}
            onClick={onDismissBanner}
          >
            {statusBanner.slice(0, 36)} ×
          </button>
        )}

        <button
          type="button"
          className="topbar-cmd-btn"
          data-testid="topbar-cmd-k"
          onClick={onOpenPalette}
          title="Ctrl+K / Cmd+K"
        >
          <span>⌘K</span>
        </button>

        <button
          type="button"
          className={`topbar-approvals-btn${pendingAsksCount > 0 ? " has-pending" : ""}`}
          data-testid="topbar-approvals-badge"
          title={zh ? `待审批事项 (${pendingAsksCount})` : `Pending Approvals (${pendingAsksCount})`}
          onClick={onClickPendingAsks}
        >
          <span className="topbar-approvals-dot" />
          <span className="tabular-nums">
            {zh ? `待处理 ${pendingAsksCount}` : `Needs You ${pendingAsksCount}`}
          </span>
        </button>

        {domain === "workspace" && showInspectorToggle && (
          <button
            type="button"
            className={`md-btn sm${inspectorOpen ? " primary" : ""}`}
            data-testid="topbar-inspector-toggle"
            title={zh ? "显隐右侧检查器 (⌘I)" : "Toggle right inspector (⌘I)"}
            onClick={onToggleInspector}
          >
            {zh ? "检查器" : "Inspector"}
          </button>
        )}

        <GlassControlsPopover
          lang={lang}
          themeMode={themeMode}
          prefs={glassPrefs}
          onChangePrefs={onChangeGlassPrefs}
          onChangeTheme={onChangeTheme}
        />

        <button type="button" className="md-btn sm" onClick={onToggleLang}>
          {lang === "zh" ? "EN" : "中文"}
        </button>

        <button
          type="button"
          className="md-btn sm topbar-icon-btn"
          title={t(lang, "refresh")}
          aria-label={t(lang, "refresh")}
          onClick={onRefresh}
        >
          ↻
        </button>
      </div>
    </header>
  );
};
