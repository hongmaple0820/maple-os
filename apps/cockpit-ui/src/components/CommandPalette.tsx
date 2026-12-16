import React, { useEffect, useMemo, useRef, useState } from "react";
import type { BotProfile, ProjectRecord, RunSnapshot } from "../contracts/types";
import type { ScannedSessionItem } from "../lib/apiTypes";
import { fmtClientLabel } from "../lib/format";
import { t, type Lang } from "../lib/i18n";
import type { NavTabId } from "../pages/ControlRoomPage";

export interface PaletteJumpTarget {
  tab: NavTabId;
  projectId?: string;
  sessionId?: string;
  runId?: string;
  botId?: string;
}

interface CommandPaletteProps {
  open: boolean;
  lang: Lang;
  navItems: { id: NavTabId; label: string; badge?: number }[];
  projects: ProjectRecord[];
  sessions: ScannedSessionItem[];
  collabRuns: RunSnapshot[];
  bots: BotProfile[];
  onClose: () => void;
  onSelect: (target: PaletteJumpTarget) => void;
}

interface PaletteEntry {
  key: string;
  group: string;
  title: string;
  subtitle: string;
  badge?: string;
  target: PaletteJumpTarget;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({
  open,
  lang,
  navItems,
  projects,
  sessions,
  collabRuns,
  bots,
  onClose,
  onSelect,
}) => {
  const zh = lang === "zh";
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setActiveIndex(0);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [open]);

  const entries = useMemo<PaletteEntry[]>(() => {
    const out: PaletteEntry[] = [];
    for (const nav of navItems) {
      out.push({
        key: `nav-${nav.id}`,
        group: zh ? "页面导航" : "Navigation",
        title: nav.label,
        subtitle: `/${nav.id}`,
        badge: nav.badge !== undefined ? String(nav.badge) : undefined,
        target: { tab: nav.id },
      });
    }
    for (const p of projects) {
      out.push({
        key: `proj-${p.id}`,
        group: zh ? "项目" : "Projects",
        title: p.name,
        subtitle: p.rootPath,
        badge: p.repoKind,
        target: { tab: "projects", projectId: p.id },
      });
    }
    for (const r of collabRuns) {
      out.push({
        key: `run-${r.run.id}`,
        group: zh ? "多智能体协作" : "Collab Runs",
        title: r.run.objective,
        subtitle: `${r.run.mode} · ${r.convergence.completed}/${r.convergence.total}`,
        badge: r.run.status,
        target: { tab: "agents", runId: r.run.id },
      });
    }
    for (const b of bots) {
      out.push({
        key: `bot-${b.id}`,
        group: "Bots",
        title: b.name,
        subtitle: `${b.id} · ${b.role}`,
        badge: b.enabled ? "ON" : "OFF",
        target: { tab: "bots", botId: b.id },
      });
    }
    for (const s of sessions.slice(0, 60)) {
      out.push({
        key: `sess-${s.id}`,
        group: zh ? "会话" : "Sessions",
        title: s.title || s.id,
        subtitle: `${fmtClientLabel(s.client)} · ${s.projectPath || s.hostLabel}`,
        badge: s.phase,
        target: { tab: "sessions", sessionId: s.id },
      });
    }
    return out;
  }, [navItems, projects, collabRuns, bots, sessions, zh]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return entries.slice(0, 18);
    return entries
      .filter(
        (e) =>
          e.title.toLowerCase().includes(q) ||
          e.subtitle.toLowerCase().includes(q) ||
          e.group.toLowerCase().includes(q)
      )
      .slice(0, 24);
  }, [entries, query]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  if (!open) return null;

  const pick = (entry: PaletteEntry) => {
    onSelect(entry.target);
    onClose();
  };

  return (
    <div className="cmd-backdrop" onClick={onClose} role="dialog" aria-modal="true">
      <div className="cmd-modal" onClick={(e) => e.stopPropagation()}>
        <div className="cmd-head">
          <input
            ref={inputRef}
            className="cmd-input"
            placeholder={t(lang, "commandPalettePlaceholder")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                onClose();
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                setActiveIndex((i) => (filtered.length ? (i + 1) % filtered.length : 0));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setActiveIndex((i) =>
                  filtered.length ? (i - 1 + filtered.length) % filtered.length : 0
                );
              } else if (e.key === "Enter" && filtered[activeIndex]) {
                e.preventDefault();
                pick(filtered[activeIndex]);
              }
            }}
          />
          <span className="md-pill mono">ESC</span>
        </div>
        <div className="cmd-list">
          {filtered.length === 0 ? (
            <div className="empty-box" style={{ margin: 10 }}>
              {zh ? "没有匹配的跳转目标" : "No matching targets"}
            </div>
          ) : (
            filtered.map((item, idx) => (
              <button
                key={item.key}
                type="button"
                className={`cmd-item ${idx === activeIndex ? "active" : ""}`}
                onMouseEnter={() => setActiveIndex(idx)}
                onClick={() => pick(item)}
              >
                <div style={{ minWidth: 0, textAlign: "left" }}>
                  <div className="cmd-item-title">{item.title}</div>
                  <div className="cmd-item-sub mono">{item.subtitle}</div>
                </div>
                <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
                  {item.badge && <span className="md-pill">{item.badge}</span>}
                  <span className="md-pill live">{item.group}</span>
                </div>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
