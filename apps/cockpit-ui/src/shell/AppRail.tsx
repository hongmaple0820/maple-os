import React from "react";
import type { Lang } from "../lib/i18n";
import { toggleWindow } from "../lib/tauriBridge";
import type { DomainId } from "../state/workspaceStore";

interface AppRailProps {
  lang: Lang;
  activeDomain: DomainId;
  pendingAsksCount: number;
  activeSessionsCount: number;
  runningRunsCount: number;
  onlinePeersCount: number;
  botsCount: number;
  onSelectDomain: (domain: DomainId) => void;
}

const RailIcon: React.FC<{ id: DomainId | "hud" | "pet" }> = ({ id }) => {
  switch (id) {
    case "workspace":
      return (
        <svg className="rail-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="3" y="3" width="18" height="18" rx="3" />
          <path d="M9 3v18M9 12h12" />
        </svg>
      );
    case "workflows":
      return (
        <svg className="rail-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <circle cx="6" cy="6" r="2.5" />
          <circle cx="18" cy="6" r="2.5" />
          <circle cx="12" cy="18" r="2.5" />
          <path d="M8.3 7.3 15.7 7.3M7.4 8.2 10.8 15.8M16.6 8.2 13.2 15.8" />
        </svg>
      );
    case "devices":
      return (
        <svg className="rail-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="3" y="4" width="13" height="10" rx="2" />
          <rect x="15" y="10" width="6" height="10" rx="1.5" />
          <path d="M7 18h4" strokeLinecap="round" />
        </svg>
      );
    case "ecosystem":
      return (
        <svg className="rail-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <path d="M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3Z" />
          <path d="M12 12l8-4.5M12 12v9M12 12L4 7.5" />
        </svg>
      );
    case "usage":
      return (
        <svg className="rail-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <path d="M4 19V10M10 19V5M16 19v-7M21 19v-4" strokeLinecap="round" />
        </svg>
      );
    case "settings":
      return (
        <svg className="rail-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <circle cx="12" cy="12" r="3" />
          <path d="M12 3v2.5M12 18.5V21M3 12h2.5M18.5 12H21M5.6 5.6l1.8 1.8M16.6 16.6l1.8 1.8M18.4 5.6l-1.8 1.8M7.4 16.6l-1.8 1.8" strokeLinecap="round" />
        </svg>
      );
    case "hud":
      return (
        <svg className="rail-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <rect x="3" y="6" width="18" height="7" rx="3.5" />
          <circle cx="8" cy="9.5" r="1.2" fill="currentColor" />
          <path d="M12 9.5h5" strokeLinecap="round" />
          <path d="M7 17h10" strokeLinecap="round" opacity="0.55" />
        </svg>
      );
    case "pet":
      return (
        <svg className="rail-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9">
          <path d="M5 10c0-3.5 3-6 7-6s7 2.5 7 6v4a5 5 0 0 1-5 5h-4a5 5 0 0 1-5-5v-4Z" />
          <circle cx="9.5" cy="11" r="1" fill="currentColor" />
          <circle cx="14.5" cy="11" r="1" fill="currentColor" />
          <path d="M10 14.5c.7.7 3.3.7 4 0" strokeLinecap="round" />
        </svg>
      );
  }
};

export const AppRail: React.FC<AppRailProps> = ({
  lang,
  activeDomain,
  pendingAsksCount,
  activeSessionsCount,
  runningRunsCount,
  onlinePeersCount,
  botsCount,
  onSelectDomain,
}) => {
  const zh = lang === "zh";

  const primaryItems: {
    id: DomainId;
    label: string;
    shortcut: string;
    badge?: number;
    tone?: "warn" | "live";
  }[] = [
    {
      id: "workspace",
      label: zh ? "工作空间 · 会话/群聊/项目" : "Workspace · Rooms & Projects",
      shortcut: "⌘1",
      badge: pendingAsksCount || activeSessionsCount || undefined,
      tone: pendingAsksCount > 0 ? "warn" : "live",
    },
    {
      id: "workflows",
      label: zh ? "工作流与治理 · SCALE DAG" : "Workflows · SCALE DAG",
      shortcut: "⌘2",
      badge: runningRunsCount || undefined,
      tone: "live",
    },
    {
      id: "devices",
      label: zh ? "多设备与手机伴侣" : "Devices & Companion",
      shortcut: "⌘3",
      badge: onlinePeersCount || undefined,
    },
    {
      id: "ecosystem",
      label: zh ? "能力、渠道与桌宠生态" : "Ecosystem, Channels & Pets",
      shortcut: "⌘4",
      badge: botsCount || undefined,
    },
  ];

  return (
    <aside className="maple-app-rail" aria-label="MapleOS Primary Rail" data-testid="maple-app-rail">
      <button
        type="button"
        className="rail-brand-btn"
        title="MapleOS — AI Native Workstation"
        onClick={() => onSelectDomain("workspace")}
      >
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none">
          <path
            d="M12 2.8C7.2 4 4 8 4 13c0 4 3 7.2 8 8.2 5-1 8-4.2 8-8.2 0-5-3.2-9-8-10.2Z"
            stroke="currentColor"
            strokeWidth="2"
          />
          <circle cx="12" cy="11.2" r="2.6" fill="currentColor" />
        </svg>
      </button>

      <nav className="rail-group" aria-label="Core Domains">
        {primaryItems.map((item) => (
          <button
            key={item.id}
            type="button"
            data-testid={`rail-domain-${item.id}`}
            className={`rail-icon-btn${activeDomain === item.id ? " active" : ""}`}
            title={`${item.label} (${item.shortcut})`}
            aria-label={item.label}
            aria-current={activeDomain === item.id ? "page" : undefined}
            onClick={() => onSelectDomain(item.id)}
          >
            <RailIcon id={item.id} />
            {item.badge !== undefined && item.badge > 0 && (
              <span className={`rail-badge tabular-nums ${item.tone ?? ""}`}>
                {item.badge > 99 ? "99+" : item.badge}
              </span>
            )}
          </button>
        ))}
      </nav>

      <div className="rail-spacer" />

      <div className="rail-group rail-bottom-group">
        <button
          type="button"
          className="rail-icon-btn rail-stage-btn"
          data-testid="rail-toggle-hud"
          title={zh ? "显隐桌面原生 HUD 悬浮窗 (Ctrl+Alt+H)" : "Toggle Floating HUD (Ctrl+Alt+H)"}
          aria-label="Toggle HUD"
          onClick={() => void toggleWindow("hud")}
        >
          <RailIcon id="hud" />
        </button>
        <button
          type="button"
          className="rail-icon-btn rail-stage-btn"
          data-testid="rail-toggle-pet"
          title={zh ? "显隐桌面多桌宠舞台" : "Toggle Multi-Pet Stage"}
          aria-label="Toggle Pet Stage"
          onClick={() => void toggleWindow("pet-strip")}
        >
          <RailIcon id="pet" />
        </button>
        <span className="rail-sep" aria-hidden="true" />
        <button
          type="button"
          data-testid="rail-domain-usage"
          className={`rail-icon-btn${activeDomain === "usage" ? " active" : ""}`}
          title={zh ? "用量、额度与 3D 消耗小票" : "Usage, Quotas & 3D Receipt"}
          aria-label="Usage"
          onClick={() => onSelectDomain("usage")}
        >
          <RailIcon id="usage" />
        </button>
        <button
          type="button"
          data-testid="rail-domain-settings"
          className={`rail-icon-btn${activeDomain === "settings" ? " active" : ""}`}
          title={zh ? "模型、外观与系统设置" : "Settings"}
          aria-label="Settings"
          onClick={() => onSelectDomain("settings")}
        >
          <RailIcon id="settings" />
        </button>
      </div>
    </aside>
  );
};
