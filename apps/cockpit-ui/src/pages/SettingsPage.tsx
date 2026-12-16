import React, { useState } from "react";
import type { HudMode, HudPosition, HudSettings, LlmProviderRecord } from "../contracts/types";
import type { DeckClient } from "../lib/client";
import { t, type Lang } from "../lib/i18n";
import {
  checkForUpdates,
  openExternalUrl,
  sendStageMsg,
  setAutostart,
  type UpdateCheckResult,
} from "../lib/tauriBridge";

interface SettingsPageProps {
  client?: DeckClient | null;
  lang: Lang;
  theme: "dark" | "light";
  settings: HudSettings | undefined;
  llmProviders?: LlmProviderRecord[];
  autostartOn: boolean;
  onAutostartChange: (next: boolean) => void;
  onUpdateSettings: (patch: Partial<HudSettings>) => Promise<void>;
  onRefreshLlm?: () => Promise<void>;
  onNotice?: (msg: string) => void;
}

export const SettingsPage: React.FC<SettingsPageProps> = ({
  client = null,
  lang,
  theme,
  settings,
  llmProviders = [],
  autostartOn,
  onAutostartChange,
  onUpdateSettings,
  onRefreshLlm,
  onNotice,
}) => {
  const zh = lang === "zh";
  const hideFromCapture = Boolean(settings?.hideFromCapture);
  const clickThroughLocked = Boolean(settings?.clickThroughLocked);
  const alwaysOnTop = settings?.alwaysOnTop ?? true;
  const edgeAutoOrient = settings?.edgeAutoOrient ?? true;
  const [mirrorUrl, setMirrorUrl] = useState("");
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckResult | null>(null);

  // LLM Provider form state (DPAPI stored in daemon; never plaintext over HTTP)
  const [editingId, setEditingId] = useState<string | undefined>(undefined);
  const [provName, setProvName] = useState("");
  const [provKind, setProvKind] = useState("openai");
  const [provBaseUrl, setProvBaseUrl] = useState("https://api.openai.com");
  const [provApiKey, setProvApiKey] = useState("");
  const [provDefaultModel, setProvDefaultModel] = useState("gpt-4.1");
  const [provModelsCsv, setProvModelsCsv] = useState("gpt-4.1, gpt-4o");
  const [provEnabled, setProvEnabled] = useState(true);
  const [provBusy, setProvBusy] = useState(false);
  const [testResults, setTestResults] = useState<Record<string, string>>({});

  const showOnlyActive = settings?.hudShowOnlyActive ?? true;
  const maxEngines = settings?.hudMaxEngines ?? 6;

  return (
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
            onChange={(e) => void onUpdateSettings({ hudMode: e.target.value as HudMode })}
          >
            <option value="bar">Bar (Top Pill)</option>
            <option value="notch">Notch (Dual Wing)</option>
            <option value="orb">Orb (Concentric Rings)</option>
            <option value="dock">Dock (Side Strip)</option>
            <option value="simple">Simple (Minimal Pill)</option>
          </select>
        </div>

        <div className="field-row">
          <span>{zh ? "HUD 停靠锚点" : "HUD Dock Position"}</span>
          <select
            className="md-select"
            value={settings?.position ?? "top-center"}
            onChange={(e) => void onUpdateSettings({ position: e.target.value as HudPosition })}
          >
            <option value="top-center">{zh ? "顶部居中 (Top Center)" : "Top Center"}</option>
            <option value="top-left">{zh ? "左上角 (Top Left)" : "Top Left"}</option>
            <option value="top-right">{zh ? "右上角 (Top Right)" : "Top Right"}</option>
            <option value="left">{zh ? "左侧边停靠 (Left Edge)" : "Left Edge"}</option>
            <option value="right">{zh ? "右侧边停靠 (Right Edge)" : "Right Edge"}</option>
            <option value="bottom-center">{zh ? "底部居中 (Bottom Center)" : "Bottom Center"}</option>
            <option value="custom">{zh ? "自由拖拽位置 (Custom)" : "Custom"}</option>
          </select>
        </div>

        <div className="field-row">
          <span>{zh ? "额度环极性" : "Quota Ring Polarity"}</span>
          <select
            className="md-select"
            value={settings?.quotaPolarity ?? "remaining"}
            onChange={(e) =>
              void onUpdateSettings({ quotaPolarity: e.target.value as "remaining" | "used" })
            }
          >
            <option value="remaining">{zh ? "剩余可用百分比 (Remaining)" : "Remaining %"}</option>
            <option value="used">{zh ? "已使用百分比 (Used)" : "Used %"}</option>
          </select>
        </div>

        <div className="field-row">
          <span>
            {zh ? "刘海双翼中置宽度" : "Notch Cutout Width"} ({settings?.notchWidth ?? 180}px)
          </span>
          <input
            type="range"
            min={120}
            max={280}
            step={10}
            value={settings?.notchWidth ?? 180}
            onChange={(e) => void onUpdateSettings({ notchWidth: Number(e.target.value) })}
          />
        </div>

        <div className="switch-row">
          <span>{zh ? "贴边自动切换形态 (左/右→Dock, 顶→Notch)" : "Auto-Orient on Edge Snap"}</span>
          <button
            type="button"
            className={`md-btn sm ${edgeAutoOrient ? "ok" : ""}`}
            onClick={() => void onUpdateSettings({ edgeAutoOrient: !edgeAutoOrient })}
          >
            {edgeAutoOrient ? "ON" : "OFF"}
          </button>
        </div>

        <div className="switch-row">
          <span>{zh ? "HUD / 桌宠始终置顶" : "Always On Top"}</span>
          <button
            type="button"
            className={`md-btn sm ${alwaysOnTop ? "ok" : ""}`}
            onClick={() => {
              const next = !alwaysOnTop;
              void sendStageMsg({ cmd: "set_always_on_top", enabled: next });
              void onUpdateSettings({ alwaysOnTop: next });
            }}
          >
            {alwaysOnTop ? "ON" : "OFF"}
          </button>
        </div>

        <div className="switch-row">
          <span>{t(lang, "hudShowOnlyActiveLabel")}</span>
          <button
            type="button"
            className={`md-btn sm ${showOnlyActive ? "ok" : ""}`}
            onClick={() => void onUpdateSettings({ hudShowOnlyActive: !showOnlyActive })}
          >
            {showOnlyActive ? "ON" : "OFF"}
          </button>
        </div>

        <div className="field-row">
          <span>
            {t(lang, "hudMaxEnginesLabel")} ({maxEngines})
          </span>
          <input
            type="range"
            min={1}
            max={12}
            step={1}
            value={maxEngines}
            onChange={(e) => void onUpdateSettings({ hudMaxEngines: Number(e.target.value) })}
          />
        </div>

        <div className="field-row">
          <span>
            HUD Opacity ({Math.round((settings?.opacity ?? 0.94) * 100)}%)
          </span>
          <input
            type="range"
            min={0.55}
            max={1}
            step={0.05}
            value={settings?.opacity ?? 0.94}
            onChange={(e) => void onUpdateSettings({ opacity: Number(e.target.value) })}
          />
        </div>

        <div className="field-row">
          <span>{t(lang, "themeLabel")}</span>
          <select
            className="md-select"
            value={settings?.theme ?? theme}
            onChange={(e) =>
              void onUpdateSettings({ theme: e.target.value as "auto" | "dark" | "light" })
            }
          >
            <option value="auto">{zh ? "跟随系统 (Auto)" : "Follow System (Auto)"}</option>
            <option value="dark">{t(lang, "themeDark")}</option>
            <option value="light">{t(lang, "themeLight")}</option>
          </select>
        </div>

        <div className="field-row">
          <span>{zh ? "账单货币与汇率" : "Billing Currency & Rate"}</span>
          <div className="reply-row">
            <select
              className="md-select"
              value={settings?.currency ?? "USD"}
              onChange={(e) =>
                void onUpdateSettings({ currency: e.target.value as "USD" | "CNY" })
              }
            >
              <option value="USD">USD ($)</option>
              <option value="CNY">CNY (¥)</option>
            </select>
            <input
              className="md-input mono"
              type="number"
              step={0.05}
              min={1}
              max={20}
              style={{ maxWidth: 96 }}
              value={settings?.cnyRate ?? 7.25}
              onChange={(e) => {
                const v = Number(e.target.value);
                if (Number.isFinite(v) && v >= 1) void onUpdateSettings({ cnyRate: v });
              }}
              title="USD → CNY"
            />
          </div>
        </div>

        <div className="field-row">
          <span>{t(lang, "langLabel")}</span>
          <select
            className="md-select"
            value={lang}
            onChange={(e) => void onUpdateSettings({ language: e.target.value })}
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
            onClick={() => void onUpdateSettings({ privacyMode: !settings?.privacyMode })}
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
              try {
                const next = await setAutostart(!autostartOn);
                onAutostartChange(next);
              } catch (err) {
                onNotice?.(err instanceof Error ? err.message : String(err));
              }
            }}
          >
            {autostartOn ? "ON" : "OFF"}
          </button>
        </div>

        <div className="switch-row">
          <span>{zh ? "录屏 / OBS 隐身防捕获" : "OBS / Screen Capture Hide"}</span>
          <button
            type="button"
            className={`md-btn sm ${hideFromCapture ? "warn" : ""}`}
            onClick={() => {
              const next = !hideFromCapture;
              void sendStageMsg({ cmd: "set_hide_from_capture", hidden: next });
              void onUpdateSettings({ hideFromCapture: next });
            }}
          >
            {hideFromCapture ? "HIDDEN" : "VISIBLE"}
          </button>
        </div>

        <div className="switch-row">
          <span>{zh ? "交互防穿透锁定" : "Interactive Click-Through Lock"}</span>
          <button
            type="button"
            className={`md-btn sm ${clickThroughLocked ? "primary" : ""}`}
            onClick={() => {
              const next = !clickThroughLocked;
              void sendStageMsg({ cmd: "set_click_through_lock", locked: next });
              void onUpdateSettings({ clickThroughLocked: next });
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
                void onUpdateSettings({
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
                void onUpdateSettings({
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
            <div style={{ display: "grid", gap: 4 }}>
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <span className={`md-pill ${updateInfo.status === "available" ? "ok" : updateInfo.status === "error" ? "bad" : ""}`}>
                  {updateInfo.status}
                  {updateInfo.version ? ` · v${updateInfo.version}` : ""}
                </span>
                {updateInfo.downloadUrl && (
                  <button
                    type="button"
                    className="md-btn sm primary"
                    onClick={() =>
                      void openExternalUrl(updateInfo.downloadUrl!).catch((err) =>
                        onNotice?.(err instanceof Error ? err.message : String(err))
                      )
                    }
                  >
                    {zh ? "打开下载页 ↗" : "Download Release ↗"}
                  </button>
                )}
              </div>
              {updateInfo.message && (
                <span className="muted" style={{ fontSize: 11 }}>{updateInfo.message}</span>
              )}
              {updateInfo.notes && (
                <div className="muted" style={{ fontSize: 11, whiteSpace: "pre-wrap", maxHeight: 72, overflowY: "auto" }}>
                  {updateInfo.notes.slice(0, 360)}
                </div>
              )}
            </div>
          )}
        </div>
      </div>

      <div className="card-head" style={{ marginTop: 22 }}>
        <h2 className="card-title">{t(lang, "llmProvidersTitle")}</h2>
        <span className="md-pill">{llmProviders.length}</span>
      </div>
      <div className="notice-line" style={{ marginBottom: 12 }}>
        {t(lang, "hybridTrackNote")}
      </div>

      <div className="md-provider-grid" style={{ marginBottom: 14 }}>
        {llmProviders.map((p) => (
          <div key={p.id} className="md-provider-card">
            <div className="row-between">
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <strong>{p.name}</strong>
                <span className="md-pill">{p.kind}</span>
                <span className={`md-pill ${p.enabled ? "ok" : ""}`}>
                  {p.enabled ? "Enabled" : "Disabled"}
                </span>
                <span className={`md-pill ${p.hasApiKey ? "ok" : "warn"}`}>
                  {p.hasApiKey
                    ? zh
                      ? "密钥已安全存储"
                      : "Key Saved (DPAPI)"
                    : zh
                      ? "无密钥"
                      : "No Key"}
                </span>
              </div>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  type="button"
                  className="md-btn sm"
                  disabled={!client || provBusy}
                  onClick={async () => {
                    if (!client) return;
                    setProvBusy(true);
                    try {
                      const res = await client.testLlmProvider(p.id);
                      const msg = res.message ?? (res.ok ? "OK" : res.error ?? "Failed");
                      setTestResults((prev) => ({ ...prev, [p.id]: msg }));
                      onNotice?.(msg);
                    } catch (err) {
                      const msg = err instanceof Error ? err.message : String(err);
                      setTestResults((prev) => ({ ...prev, [p.id]: msg }));
                      onNotice?.(msg);
                    } finally {
                      setProvBusy(false);
                    }
                  }}
                >
                  {zh ? "测试连接" : "Test"}
                </button>
                <button
                  type="button"
                  className="md-btn sm"
                  onClick={() => {
                    setEditingId(p.id);
                    setProvName(p.name);
                    setProvKind(p.kind);
                    setProvBaseUrl(p.baseUrl);
                    setProvApiKey("");
                    setProvDefaultModel(p.defaultModel);
                    setProvModelsCsv(p.models.join(", "));
                    setProvEnabled(p.enabled);
                  }}
                >
                  {zh ? "编辑" : "Edit"}
                </button>
                <button
                  type="button"
                  className="md-btn sm danger"
                  disabled={!client || provBusy}
                  onClick={async () => {
                    if (!client) return;
                    setProvBusy(true);
                    try {
                      await client.deleteLlmProvider(p.id);
                      await onRefreshLlm?.();
                    } catch (err) {
                      onNotice?.(err instanceof Error ? err.message : String(err));
                    } finally {
                      setProvBusy(false);
                    }
                  }}
                >
                  {zh ? "删除" : "Delete"}
                </button>
              </div>
            </div>
            <div className="mono muted" style={{ fontSize: 11.5 }}>
              {p.baseUrl} · default: {p.defaultModel} · models: {p.models.join(", ")}
            </div>
            {testResults[p.id] && (
              <div className="mono" style={{ fontSize: 11, color: "var(--primary)" }}>
                {testResults[p.id]}
              </div>
            )}
          </div>
        ))}
      </div>

      <form
        className="md-provider-card"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!client || !provName.trim() || !provBaseUrl.trim() || !provDefaultModel.trim()) return;
          setProvBusy(true);
          try {
            const models = provModelsCsv
              .split(",")
              .map((s) => s.trim())
              .filter(Boolean);
            await client.upsertLlmProvider({
              id: editingId,
              name: provName.trim(),
              kind: provKind,
              baseUrl: provBaseUrl.trim(),
              apiKey: provApiKey.trim() || undefined,
              defaultModel: provDefaultModel.trim(),
              models,
              enabled: provEnabled,
            });
            setEditingId(undefined);
            setProvName("");
            setProvApiKey("");
            await onRefreshLlm?.();
            onNotice?.(zh ? "LLM 供应商已安全保存" : "LLM provider saved securely");
          } catch (err) {
            onNotice?.(err instanceof Error ? err.message : String(err));
          } finally {
            setProvBusy(false);
          }
        }}
      >
        <div className="row-between">
          <strong>
            {editingId
              ? zh
                ? `编辑供应商 (${editingId})`
                : `Edit Provider (${editingId})`
              : zh
                ? "添加 OpenAI / Anthropic 兼容供应商"
                : "Add OpenAI / Anthropic Compatible Provider"}
          </strong>
          {editingId && (
            <button
              type="button"
              className="md-btn sm"
              onClick={() => {
                setEditingId(undefined);
                setProvName("");
                setProvApiKey("");
              }}
            >
              {zh ? "取消编辑" : "Cancel Edit"}
            </button>
          )}
        </div>
        <div className="form-grid">
          <input
            className="md-input"
            placeholder={zh ? "显示名称（如 DeepSeek / OpenRouter）" : "Provider name"}
            value={provName}
            onChange={(e) => setProvName(e.target.value)}
          />
          <select
            className="md-select"
            value={provKind}
            onChange={(e) => setProvKind(e.target.value)}
          >
            <option value="openai">OpenAI Compatible</option>
            <option value="anthropic">Anthropic Compatible</option>
          </select>
          <input
            className="md-input"
            placeholder="Base URL (e.g. https://api.openai.com)"
            value={provBaseUrl}
            onChange={(e) => setProvBaseUrl(e.target.value)}
          />
          <input
            type="password"
            className="md-input"
            placeholder={
              editingId
                ? zh
                  ? "API Key（留空则保留原密钥）"
                  : "API Key (leave empty to keep existing)"
                : "API Key (DPAPI encrypted)"
            }
            value={provApiKey}
            onChange={(e) => setProvApiKey(e.target.value)}
          />
          <input
            className="md-input"
            placeholder={zh ? "默认模型（如 gpt-4.1）" : "Default model"}
            value={provDefaultModel}
            onChange={(e) => setProvDefaultModel(e.target.value)}
          />
          <input
            className="md-input"
            placeholder={zh ? "模型列表，逗号分隔" : "Models (comma-separated)"}
            value={provModelsCsv}
            onChange={(e) => setProvModelsCsv(e.target.value)}
          />
        </div>
        <div className="row-between">
          <label className="chip-toggle">
            <input
              type="checkbox"
              checked={provEnabled}
              onChange={(e) => setProvEnabled(e.target.checked)}
            />
            <span>{zh ? "启用" : "Enabled"}</span>
          </label>
          <button
            type="submit"
            className="md-btn sm primary"
            disabled={!client || provBusy || !provName.trim() || !provBaseUrl.trim()}
          >
            {provBusy ? "…" : zh ? "保存供应商" : "Save Provider"}
          </button>
        </div>
      </form>
    </div>
  );
};
