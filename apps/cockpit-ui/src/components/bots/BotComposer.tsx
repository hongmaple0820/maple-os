import React, { useMemo, useRef, useState } from "react";
import type { BotProfile } from "../../contracts/types";
import type { Lang } from "../../lib/i18n";

interface AutocompleteItem {
  id: string;
  insert: string;
  label: string;
  meta: string;
  kind: "mention" | "slash";
}

interface BotComposerProps {
  lang: Lang;
  roomMode: "dm" | "group";
  selectedBot: BotProfile | null;
  groupMembers: BotProfile[];
  value: string;
  onChange: (next: string) => void;
  onSend: () => void;
  onSteer?: (text: string) => void;
  onCancel?: () => void;
  busy: boolean;
  isStreaming: boolean;
  disabledSend: boolean;
}

const SLASH_COMMANDS: { cmd: string; zh: string; en: string }[] = [
  { cmd: "/model ", zh: "覆盖本次模型", en: "Override model" },
  { cmd: "/effort high ", zh: "设置高推理强度", en: "High reasoning effort" },
  { cmd: "/workflow software-delivery ", zh: "触发 SCALE 工作流", en: "Trigger SCALE workflow" },
  { cmd: "#file:", zh: "引用工作区代码行", en: "Reference workspace file" },
];

export const BotComposer: React.FC<BotComposerProps> = ({
  lang,
  roomMode,
  selectedBot,
  groupMembers,
  value,
  onChange,
  onSend,
  onSteer,
  onCancel,
  busy,
  isStreaming,
  disabledSend,
}) => {
  const zh = lang === "zh";
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const [selectedIdx, setSelectedIdx] = useState(0);
  const [steerOpen, setSteerOpen] = useState(false);
  const [steerDraft, setSteerDraft] = useState("");

  // Detect active @mention or /command token at the end of current text
  const activeTrigger = useMemo(() => {
    const match = value.match(/(?:^|\s)([@/])([^\s]*)$/);
    if (!match) return null;
    const prefix = match[1] as "@" | "/";
    const query = match[2].toLowerCase();
    const tokenStart = value.length - match[2].length - 1;
    return { prefix, query, tokenStart };
  }, [value]);

  const suggestions = useMemo<AutocompleteItem[]>(() => {
    if (!activeTrigger) return [];
    if (activeTrigger.prefix === "@") {
      if (roomMode !== "group") return [];
      const items: AutocompleteItem[] = [
        {
          id: "__all",
          insert: "@all ",
          label: "@all",
          meta: zh ? "全体成员" : "All group bots",
          kind: "mention",
        },
        ...groupMembers.map((m) => ({
          id: m.id,
          insert: `@${m.id} `,
          label: `@${m.id}`,
          meta: `${m.name} · ${m.agent?.platform ?? "open_ai_compat"}${
            m.aliases?.length ? ` · ${m.aliases.join("/")}` : ""
          }`,
          kind: "mention" as const,
        })),
      ];
      return items.filter(
        (it) =>
          !activeTrigger.query ||
          it.label.toLowerCase().includes(activeTrigger.query) ||
          it.meta.toLowerCase().includes(activeTrigger.query)
      );
    }

    return SLASH_COMMANDS.filter(
      (c) =>
        !activeTrigger.query ||
        c.cmd.toLowerCase().includes(activeTrigger.query) ||
        c.zh.includes(activeTrigger.query) ||
        c.en.toLowerCase().includes(activeTrigger.query)
    ).map((c) => ({
      id: c.cmd,
      insert: c.cmd,
      label: c.cmd.trim(),
      meta: zh ? c.zh : c.en,
      kind: "slash",
    }));
  }, [activeTrigger, roomMode, groupMembers, zh]);

  const applySuggestion = (item: AutocompleteItem) => {
    if (!activeTrigger) return;
    const next = `${value.slice(0, activeTrigger.tokenStart)}${item.insert}`;
    onChange(next);
    setSelectedIdx(0);
    textareaRef.current?.focus();
  };

  const handleSubmitSteer = () => {
    const clean = steerDraft.trim();
    if (!clean || !onSteer) return;
    onSteer(clean);
    setSteerDraft("");
    setSteerOpen(false);
  };

  return (
    <div className="md-composer bot-composer-enhanced">
      {/* Live @Bot / Slash Autocomplete Popover */}
      {suggestions.length > 0 && (
        <div
          className="bot-mention-popover"
          role="listbox"
          data-testid="bot-mention-popover"
        >
          {suggestions.slice(0, 7).map((item, idx) => (
            <button
              key={item.id}
              type="button"
              role="option"
              aria-selected={idx === selectedIdx}
              className={`bot-mention-option${idx === selectedIdx ? " is-active" : ""}`}
              onMouseEnter={() => setSelectedIdx(idx)}
              onMouseDown={(e) => {
                e.preventDefault();
                applySuggestion(item);
              }}
            >
              <span className="mono" style={{ fontWeight: 600 }}>
                {item.label}
              </span>
              <span className="muted" style={{ fontSize: 11 }}>
                {item.meta}
              </span>
            </button>
          ))}
        </div>
      )}

      {/* Mid-turn Steer / Cancel Strip for Multi-Bot Group Rooms */}
      {roomMode === "group" && (onSteer || onCancel) && (
        <div className="bot-steer-bar" data-testid="bot-steer-bar">
          <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
            {isStreaming && (
              <span className="md-pill live">
                {zh ? "协作执行中" : "Dispatch Running"}
              </span>
            )}
            <button
              type="button"
              className={`md-btn sm ${steerOpen ? "primary" : ""}`}
              onClick={() => setSteerOpen((v) => !v)}
            >
              {zh ? "⚡ 中途插话 (Steer)" : "⚡ Steer"}
            </button>
            {onCancel && (
              <button
                type="button"
                className="md-btn sm danger"
                onClick={onCancel}
                title={zh ? "中止当前多 Bot 调度" : "Cancel active dispatch"}
              >
                {zh ? "■ 停止调度" : "■ Stop"}
              </button>
            )}
          </div>

          {steerOpen && (
            <div className="bot-steer-input-row">
              <input
                className="md-input"
                aria-label={zh ? "中途插话内容" : "Steer instruction"}
                placeholder={
                  zh
                    ? "输入中途引导指令，立即注入下一回合上下文…"
                    : "Inject mid-turn steering guidance for the next round…"
                }
                value={steerDraft}
                onChange={(e) => setSteerDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    handleSubmitSteer();
                  }
                }}
              />
              <button
                type="button"
                className="md-btn sm primary"
                disabled={!steerDraft.trim()}
                onClick={handleSubmitSteer}
              >
                {zh ? "立即插话" : "Send Steer"}
              </button>
            </div>
          )}
        </div>
      )}

      <div className="md-composer-input-row">
        <textarea
          ref={textareaRef}
          className="md-textarea md-composer-textarea"
          placeholder={
            roomMode === "dm"
              ? zh
                ? `向 ${selectedBot?.name ?? "Bot"} 发送指令，输入 / 查看斜杠指令（Enter 发送）…`
                : `Message ${selectedBot?.name ?? "Bot"} or type / for commands…`
              : zh
                ? "输入 @ 唤醒成员联想，输入 / 使用模型或工作流指令（Enter 发送）…"
                : "Type @ to mention bots, / for directives (Enter to send)…"
          }
          value={value}
          onChange={(e) => {
            onChange(e.target.value);
            setSelectedIdx(0);
          }}
          onKeyDown={(e) => {
            if (suggestions.length > 0) {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setSelectedIdx((i) => (i + 1) % suggestions.length);
                return;
              }
              if (e.key === "ArrowUp") {
                e.preventDefault();
                setSelectedIdx((i) => (i - 1 + suggestions.length) % suggestions.length);
                return;
              }
              if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
                e.preventDefault();
                applySuggestion(suggestions[selectedIdx] ?? suggestions[0]);
                return;
              }
            }
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              onSend();
            }
          }}
        />
        <button
          type="button"
          className="md-btn primary"
          disabled={busy || disabledSend || !value.trim()}
          onClick={onSend}
        >
          {zh ? "发送" : "Send"}
        </button>
      </div>
    </div>
  );
};
