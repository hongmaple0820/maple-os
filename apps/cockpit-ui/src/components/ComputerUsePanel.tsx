import React, { useCallback, useEffect, useState } from "react";
import type {
  ComputerUseMode,
  ComputerUseStatus,
  DesktopWindowInfo,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtRelativeTime } from "../lib/format";
import type { Lang } from "../lib/i18n";

interface ComputerUsePanelProps {
  client: DeckClient | null;
  lang: Lang;
  onNotice: (msg: string) => void;
}

const MODES: { id: ComputerUseMode; zh: string; en: string; descZh: string; descEn: string }[] = [
  {
    id: "dry-run",
    zh: "预演 (Dry-run)",
    en: "Dry-run",
    descZh: "仅解析与审计，绝不触发任何键鼠输入",
    descEn: "Plan & audit only; zero OS input",
  },
  {
    id: "background",
    zh: "后台无抢焦点 (Background)",
    en: "Background",
    descZh: "Win32 PostMessageW 直达目标窗，不挪鼠标不抢焦点",
    descEn: "Win32 WM_* background input without moving cursor",
  },
  {
    id: "guide",
    zh: "指引画框 (Guide)",
    en: "Guide",
    descZh: "标注坐标与操作建议，永不代点",
    descEn: "Places visual callouts; never clicks",
  },
  {
    id: "drive",
    zh: "完整接管 (Drive)",
    en: "Drive",
    descZh: "受控执行；随时双击 Esc 100ms 急停",
    descEn: "Active control; press Esc twice to halt",
  },
];

const QUICK_CMDS = ["往下滚", "再滚一点", "点击 420, 310", "next tab", "zoom in"];

export const ComputerUsePanel: React.FC<ComputerUsePanelProps> = ({
  client,
  lang,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [status, setStatus] = useState<ComputerUseStatus | null>(null);
  const [windows, setWindows] = useState<DesktopWindowInfo[]>([]);
  const [selectedHwnd, setSelectedHwnd] = useState<string>("");
  const [cmdDraft, setCmdDraft] = useState("");
  const [busy, setBusy] = useState(false);

  const loadAll = useCallback(async () => {
    if (!client) return;
    const [stRes, winRes] = await Promise.all([
      client.getComputerUseStatus().catch(() => null),
      client.listComputerUseWindows(undefined, false, 30).catch(() => null),
    ]);
    if (stRes) setStatus(stRes.computerUse);
    if (winRes) setWindows(winRes.windows);
  }, [client]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleSetMode = async (mode: ComputerUseMode) => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.setComputerUseMode(mode);
      setStatus(res.computerUse);
      onNotice(zh ? `控机模式已切换为 ${mode}` : `Computer-use mode: ${mode}`);
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleRunCommand = async (rawCmd?: string) => {
    const cmd = (rawCmd ?? cmdDraft).trim();
    if (!client || !cmd) return;
    const chosenWin = windows.find((w) => String(w.hwnd) === selectedHwnd);
    setBusy(true);
    try {
      const res = await client.runComputerUseCommand({
        command: cmd,
        targetHwnd: chosenWin ? chosenWin.hwnd : undefined,
        targetPid: chosenWin ? chosenWin.pid : undefined,
      });
      setStatus(res.computerUse);
      if (!rawCmd) setCmdDraft("");
      onNotice(
        `${res.entry.code} (${res.entry.clocks.totalMs.toFixed(1)}ms): ${res.entry.message}`
      );
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
      await loadAll();
    } finally {
      setBusy(false);
    }
  };

  const handleEmergencyStop = async () => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.triggerComputerUseEmergencyStop("Manual Emergency Stop button");
      setStatus(res.computerUse);
      onNotice(zh ? "已触发全局控机急停并释放 gui:desktop 租约" : "Emergency Stop engaged");
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleReset = async () => {
    if (!client) return;
    setBusy(true);
    try {
      const res = await client.resetComputerUseEmergencyStop();
      setStatus(res.computerUse);
      onNotice(zh ? "已解除控机急停锁定（当前保持 Dry-run）" : "Emergency Stop cleared");
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const stopped = Boolean(status?.emergencyStopActive);

  return (
    <div className="card" data-testid="computer-use-panel">
      <div className="card-head">
        <div>
          <h2 className="card-title">
            {zh
              ? "Freefall × WinNative 安全控机引擎（4 模式 · 毫秒指令 · Esc×2 急停）"
              : "Safe Computer-Use Engine (4 Modes · Instant Grammar · Esc×2 Stop)"}
          </h2>
          <div className="muted mono" style={{ fontSize: 11 }}>
            backend:{status?.platformBackend ?? "—"} · lease:
            {status?.leaseHeld ? `HELD(${status.leaseHolder})` : "gui:desktop free"} · audits:
            {status?.auditCount ?? 0}
          </div>
        </div>
        <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
          <button
            type="button"
            className="md-btn sm"
            disabled={busy || !client}
            onClick={() => void loadAll()}
          >
            {zh ? "刷新窗口" : "Refresh"}
          </button>
          {stopped ? (
            <button
              type="button"
              className="md-btn sm primary"
              data-testid="cu-reset-btn"
              disabled={busy || !client}
              onClick={() => void handleReset()}
            >
              {zh ? "解除急停锁定" : "Reset Stop"}
            </button>
          ) : (
            <button
              type="button"
              className="md-btn sm danger"
              data-testid="cu-estop-btn"
              disabled={busy || !client}
              onClick={() => void handleEmergencyStop()}
            >
              {zh ? "■ 全局急停 (Esc×2)" : "■ Emergency Stop"}
            </button>
          )}
        </div>
      </div>

      {stopped && (
        <div
          className="wf-blocked-banner"
          data-testid="cu-estop-banner"
          style={{ marginBottom: 8 }}
        >
          <strong>
            {zh ? "全局急停已激活 (HTTP 423 LOCKED)" : "EMERGENCY STOP ACTIVE (423 LOCKED)"}
          </strong>
          <span>{status?.emergencyStopReason || "Halted by operator"}</span>
        </div>
      )}

      {/* 4 Modes Selector */}
      <div className="tab-strip" data-testid="cu-mode-strip">
        {MODES.map((m) => (
          <button
            key={m.id}
            type="button"
            className={`md-btn sm ${status?.mode === m.id ? "primary" : ""}`}
            data-testid={`cu-mode-${m.id}`}
            disabled={busy || !client}
            title={zh ? m.descZh : m.descEn}
            onClick={() => void handleSetMode(m.id)}
          >
            {zh ? m.zh : m.en}
          </button>
        ))}
      </div>

      {/* Target Win32 Window Picker + Instant Local Grammar Command Input */}
      <div className="form-grid" style={{ marginTop: 8 }}>
        <select
          className="md-select mono"
          aria-label={zh ? "目标后台窗口" : "Target Background Window"}
          value={selectedHwnd}
          onChange={(e) => setSelectedHwnd(e.target.value)}
        >
          <option value="">
            {zh
              ? `不绑定具体窗口（探测到 ${windows.length} 个可见窗口）`
              : `No target HWND (${windows.length} visible windows)`}
          </option>
          {windows.map((w) => (
            <option key={`${w.hwnd}-${w.pid}`} value={String(w.hwnd)}>
              {w.foreground ? "★ " : ""}
              {w.title.slice(0, 42)} (pid:{w.pid} · {w.rect.width}×{w.rect.height})
            </option>
          ))}
        </select>

        <form
          className="reply-row"
          onSubmit={(e) => {
            e.preventDefault();
            void handleRunCommand();
          }}
        >
          <input
            className="md-input"
            aria-label={zh ? "毫秒级本地控机指令" : "Instant local command"}
            placeholder={
              zh
                ? "输入毫秒级本地指令（往下滚 / 点击 420, 310 / 输入 hello / 急停）…"
                : "Instant command (scroll down / click 420, 310 / type hello / stop)…"
            }
            value={cmdDraft}
            onChange={(e) => setCmdDraft(e.target.value)}
          />
          <button
            type="submit"
            className="md-btn sm primary"
            data-testid="cu-run-btn"
            disabled={busy || !client || !cmdDraft.trim()}
          >
            {zh ? "执行" : "Run"}
          </button>
        </form>
      </div>

      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 6 }}>
        {QUICK_CMDS.map((q) => (
          <button
            key={q}
            type="button"
            className="md-btn sm"
            disabled={busy || !client}
            onClick={() => void handleRunCommand(q)}
          >
            {q}
          </button>
        ))}
      </div>

      {status?.lastGuide && (
        <div className="session-card" data-testid="cu-guide-callout" style={{ marginTop: 8 }}>
          <div className="session-top">
            <span className="md-pill ok">GUIDE CALLOUT</span>
            <span className="mono" style={{ fontSize: 11.5 }}>
              ({status.lastGuide.x}, {status.lastGuide.y}) · {status.lastGuide.hint}
            </span>
          </div>
        </div>
      )}

      {(status?.recentAudits ?? []).length > 0 && (
        <div style={{ display: "grid", gap: 4, marginTop: 8 }} data-testid="cu-audit-list">
          {(status?.recentAudits ?? []).slice(0, 4).map((au) => (
            <div key={au.id} className="switch-row" style={{ fontSize: 11.5 }}>
              <div style={{ display: "flex", gap: 6, alignItems: "center", minWidth: 0 }}>
                <span className={`md-pill ${au.ok ? "ok" : "bad"} mono`}>{au.code}</span>
                <span className="mono">{au.rawCommand || String(au.action.kind || "")}</span>
                <span className="muted" style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
                  {au.message}
                </span>
              </div>
              <span className="muted mono tabular-nums" style={{ fontSize: 10.5 }}>
                {au.clocks.totalMs.toFixed(1)}ms · {fmtRelativeTime(au.at, lang)}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
