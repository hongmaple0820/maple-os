import React, { useState } from "react";
import type {
  DeviceTaskAction,
  DeviceTaskRpcOutcome,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import type { Lang } from "../lib/i18n";

interface PeerDeviceTaskPanelProps {
  client: DeckClient | null;
  lang: Lang;
  envId: string;
  hostLabel: string;
  connected: boolean;
  onNotice: (msg: string) => void;
}

interface DispatchedTaskRecord {
  action: DeviceTaskAction;
  dispatchedAt: number;
  durationMs: number;
  outcome?: DeviceTaskRpcOutcome;
  transportError?: string;
}

interface ParsedAppItem {
  packageName: string;
  label: string;
  sensitiveBlocked: boolean;
}

interface ParsedNotificationItem {
  id?: string;
  packageName: string;
  title: string;
  text: string;
}

function outcomeStatusPill(status?: string): string {
  switch (status) {
    case "completed":
      return "md-pill ok";
    case "denied":
    case "failed":
      return "md-pill bad";
    case "unsupported":
      return "md-pill warn";
    default:
      return "md-pill";
  }
}

function parseAppsResult(result: Record<string, unknown> | null | undefined): ParsedAppItem[] {
  if (!result || !Array.isArray(result.apps)) return [];
  return result.apps
    .filter((x): x is Record<string, unknown> => Boolean(x && typeof x === "object"))
    .map((x) => ({
      packageName: String(x.packageName ?? ""),
      label: String(x.label ?? x.packageName ?? ""),
      sensitiveBlocked: Boolean(x.sensitiveBlocked),
    }))
    .filter((x) => x.packageName.length > 0);
}

function parseNotificationsResult(
  result: Record<string, unknown> | null | undefined
): ParsedNotificationItem[] {
  if (!result || !Array.isArray(result.notifications)) return [];
  return result.notifications
    .filter((x): x is Record<string, unknown> => Boolean(x && typeof x === "object"))
    .map((x) => ({
      id: x.id != null ? String(x.id) : undefined,
      packageName: String(x.packageName ?? ""),
      title: String(x.title ?? ""),
      text: String(x.text ?? ""),
    }));
}

export const PeerDeviceTaskPanel: React.FC<PeerDeviceTaskPanelProps> = ({
  client,
  lang,
  envId,
  hostLabel,
  connected,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [action, setAction] = useState<DeviceTaskAction>("launch_app");
  const [packageName, setPackageName] = useState("com.example.notes");
  const [deepLinkUri, setDeepLinkUri] = useState("https://");
  const [execSubAction, setExecSubAction] = useState("global_action");
  const [execValue, setExecValue] = useState("home");
  const [summaryInput, setSummaryInput] = useState("");
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [lastRecord, setLastRecord] = useState<DispatchedTaskRecord | null>(null);
  const [discoveredApps, setDiscoveredApps] = useState<ParsedAppItem[]>([]);

  const runDispatch = async (
    targetAction: DeviceTaskAction,
    params: Record<string, unknown>,
    summary: string
  ) => {
    if (!client || !connected) return;
    setBusyAction(targetAction);
    const started = performance.now();
    try {
      const res = await client.dispatchDeviceTask(envId, {
        action: targetAction,
        params,
        summary,
        timeoutMs: 45_000,
      });
      const durationMs = Math.round(performance.now() - started);
      setLastRecord({
        action: targetAction,
        dispatchedAt: Date.now(),
        durationMs,
        outcome: res.outcome,
      });
      if (targetAction === "list_apps" && res.outcome.ok) {
        const apps = parseAppsResult(res.outcome.result);
        setDiscoveredApps(apps);
      }
      if (!res.outcome.ok) {
        onNotice(
          `${hostLabel} · ${res.outcome.code ?? res.outcome.status}: ${
            res.outcome.error ?? "rejected"
          }`
        );
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setLastRecord({
        action: targetAction,
        dispatchedAt: Date.now(),
        durationMs: Math.round(performance.now() - started),
        transportError: msg,
      });
      onNotice(msg);
    } finally {
      setBusyAction(null);
    }
  };

  const handleSubmitCustom = async (e: React.FormEvent) => {
    e.preventDefault();
    let params: Record<string, unknown> = {};
    let defaultSummary = `${action} on ${hostLabel}`;

    switch (action) {
      case "capture_ui_tree":
        params = { maxNodes: 50, maxDepth: 8 };
        defaultSummary = zh ? "采样当前前台安全 UI 树" : "Capture safe UI tree";
        break;
      case "get_notifications":
        params = { limit: 15 };
        defaultSummary = zh ? "拉取已脱敏通知收件箱" : "Read redacted notifications";
        break;
      case "list_apps":
        params = { limit: 60 };
        defaultSummary = zh ? "探测可启动应用列表" : "List launchable apps";
        break;
      case "launch_app": {
        const pkg = packageName.trim();
        if (!pkg) {
          onNotice(zh ? "请输入目标应用包名 (packageName)" : "Target packageName is required");
          return;
        }
        params = { packageName: pkg };
        defaultSummary = zh ? `启动应用 ${pkg}` : `Launch app ${pkg}`;
        break;
      }
      case "open_deeplink": {
        const uri = deepLinkUri.trim();
        if (!uri) {
          onNotice(zh ? "请输入目标 URI" : "Target URI is required");
          return;
        }
        params = { uri };
        defaultSummary = zh ? `打开链接 ${uri}` : `Open deep link ${uri}`;
        break;
      }
      case "execute_action": {
        const val = execValue.trim();
        if (execSubAction === "global_action") {
          params = { action: "global_action", params: { globalAction: val || "home" } };
        } else {
          if (!val) {
            onNotice(zh ? "请输入目标文本" : "Target text is required");
            return;
          }
          params = { action: execSubAction, params: { text: val } };
        }
        defaultSummary = zh
          ? `无障碍操作 ${execSubAction}: ${val}`
          : `Accessibility ${execSubAction}: ${val}`;
        break;
      }
      case "read_clipboard":
        params = {};
        defaultSummary = zh ? "读取剪贴板（受 Android 前台限制）" : "Read clipboard";
        break;
      case "write_clipboard":
        params = { text: execValue };
        defaultSummary = zh ? "写入剪贴板文本" : "Write clipboard text";
        break;
    }

    await runDispatch(action, params, summaryInput.trim() || defaultSummary);
  };

  const disabled = !client || !connected || busyAction !== null;
  const outcome = lastRecord?.outcome;
  const resultObj = outcome?.result ?? null;
  const uiNodes =
    lastRecord?.action === "capture_ui_tree" && resultObj && Array.isArray(resultObj.nodes)
      ? (resultObj.nodes as Record<string, unknown>[])
      : [];
  const notifications =
    lastRecord?.action === "get_notifications" ? parseNotificationsResult(resultObj) : [];

  return (
    <div className="device-task-panel">
      <div className="session-top">
        <strong style={{ fontSize: 11.5 }}>
          {zh
            ? "受控手机任务派发（Ed25519 签名 · 非 ADB）"
            : "Controlled Device Task Dispatch (Ed25519 · Non-ADB)"}
        </strong>
        <span className={`md-pill ${connected ? "ok" : "warn"}`}>
          {connected
            ? busyAction
              ? zh
                ? "等待手机 SafetyGate 确认…"
                : "Awaiting Device SafetyGate…"
              : zh
                ? "WSS 就绪"
                : "WSS Ready"
            : zh
              ? "节点离线"
              : "Peer Offline"}
        </span>
      </div>

      <div className="muted" style={{ fontSize: 11 }}>
        {zh
          ? "指令经 Pinned-TLS WSS 下发至已配对终端，需在手机端 SafetyGate 显式确认后执行并回传结果。"
          : "Signed tasks travel over Pinned-TLS WSS and require explicit SafetyGate consent on the phone before execution."}
      </div>

      {/* Quick 1-click actions */}
      <div className="device-task-quick-row">
        <button
          type="button"
          className="md-btn sm"
          disabled={disabled}
          onClick={() =>
            void runDispatch(
              "capture_ui_tree",
              { maxNodes: 40, maxDepth: 6 },
              zh ? `从 ${hostLabel} 采样当前安全 UI 树` : `Capture safe UI tree on ${hostLabel}`
            )
          }
        >
          {busyAction === "capture_ui_tree"
            ? "…"
            : zh
              ? "采样 UI 树"
              : "Capture UI Tree"}
        </button>
        <button
          type="button"
          className="md-btn sm"
          disabled={disabled}
          onClick={() =>
            void runDispatch(
              "get_notifications",
              { limit: 15 },
              zh ? `拉取 ${hostLabel} 脱敏通知` : `Fetch redacted notifications from ${hostLabel}`
            )
          }
        >
          {busyAction === "get_notifications"
            ? "…"
            : zh
              ? "拉取脱敏通知"
              : "Redacted Notifications"}
        </button>
        <button
          type="button"
          className="md-btn sm"
          disabled={disabled}
          onClick={() =>
            void runDispatch(
              "list_apps",
              { limit: 60 },
              zh ? `探测 ${hostLabel} 可启动应用` : `List launchable apps on ${hostLabel}`
            )
          }
        >
          {busyAction === "list_apps"
            ? "…"
            : zh
              ? "探测已装应用"
              : "List Apps"}
        </button>
      </div>

      {/* Controlled action form (Launch App / Deep Link / Accessibility) */}
      <form className="device-task-form" onSubmit={handleSubmitCustom}>
        <div className="device-task-form-row">
          <select
            className="md-select"
            style={{ width: 170 }}
            value={action}
            disabled={disabled}
            onChange={(e) => setAction(e.target.value as DeviceTaskAction)}
          >
            <option value="launch_app">{zh ? "启动应用 (launch_app)" : "Launch App"}</option>
            <option value="open_deeplink">{zh ? "打开链接 (open_deeplink)" : "Open Deep Link"}</option>
            <option value="execute_action">{zh ? "无障碍动作 (execute_action)" : "Accessibility Action"}</option>
            <option value="capture_ui_tree">{zh ? "采样 UI 树" : "Capture UI Tree"}</option>
            <option value="get_notifications">{zh ? "拉取脱敏通知" : "Get Notifications"}</option>
            <option value="list_apps">{zh ? "列出可启动应用" : "List Apps"}</option>
            <option value="read_clipboard">{zh ? "读取剪贴板" : "Read Clipboard"}</option>
          </select>

          {action === "launch_app" && (
            <input
              className="md-input mono"
              style={{ flex: 1, fontSize: 11.5 }}
              value={packageName}
              disabled={disabled}
              onChange={(e) => setPackageName(e.target.value)}
              placeholder="com.example.notes"
            />
          )}

          {action === "open_deeplink" && (
            <input
              className="md-input mono"
              style={{ flex: 1, fontSize: 11.5 }}
              value={deepLinkUri}
              disabled={disabled}
              onChange={(e) => setDeepLinkUri(e.target.value)}
              placeholder="https://example.com"
            />
          )}

          {action === "execute_action" && (
            <>
              <select
                className="md-select"
                style={{ width: 132 }}
                value={execSubAction}
                disabled={disabled}
                onChange={(e) => setExecSubAction(e.target.value)}
              >
                <option value="global_action">global_action</option>
                <option value="click_text">click_text</option>
                <option value="input_text">input_text</option>
              </select>
              <input
                className="md-input mono"
                style={{ flex: 1, fontSize: 11.5 }}
                value={execValue}
                disabled={disabled}
                onChange={(e) => setExecValue(e.target.value)}
                placeholder={execSubAction === "global_action" ? "back | home | recents" : "target text"}
              />
            </>
          )}

          <button type="submit" className="md-btn sm primary" disabled={disabled}>
            {busyAction ? "…" : zh ? "派发任务" : "Dispatch"}
          </button>
        </div>

        <input
          className="md-input"
          style={{ fontSize: 11.5 }}
          value={summaryInput}
          disabled={disabled}
          onChange={(e) => setSummaryInput(e.target.value)}
          placeholder={
            zh
              ? "可选：展示给手机端 SafetyGate 确认卡的说明摘要…"
              : "Optional summary shown on phone SafetyGate consent card…"
          }
        />
      </form>

      {/* Discovered apps quick-launch chips */}
      {discoveredApps.length > 0 && (
        <div className="device-task-apps">
          <div className="muted" style={{ fontSize: 11 }}>
            {zh
              ? `已探测应用 (${discoveredApps.length})，点击可一键派发启动：`
              : `Discovered apps (${discoveredApps.length}) — click to dispatch launch:`}
          </div>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 4 }}>
            {discoveredApps.slice(0, 12).map((app) => (
              <button
                key={app.packageName}
                type="button"
                className={`md-btn sm ${app.sensitiveBlocked ? "danger" : ""}`}
                disabled={disabled || app.sensitiveBlocked}
                title={
                  app.sensitiveBlocked
                    ? zh
                      ? `${app.packageName} 受手机 SafetyGate 黑名单保护`
                      : `${app.packageName} protected by SafetyGate denylist`
                    : app.packageName
                }
                onClick={() => {
                  setAction("launch_app");
                  setPackageName(app.packageName);
                  void runDispatch(
                    "launch_app",
                    { packageName: app.packageName },
                    zh ? `启动应用 ${app.label}` : `Launch ${app.label}`
                  );
                }}
              >
                {app.label}
                {app.sensitiveBlocked ? (zh ? " · 拦截" : " · Blocked") : ""}
              </button>
            ))}
          </div>
        </div>
      )}

      {/* Result display */}
      {lastRecord && (
        <div className="device-task-result">
          <div className="session-top">
            <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
              <span className="mono" style={{ fontSize: 11.5, fontWeight: 600 }}>
                {lastRecord.action}
              </span>
              {lastRecord.transportError ? (
                <span className="md-pill bad">Transport Error</span>
              ) : (
                <>
                  <span className={outcomeStatusPill(outcome?.status)}>
                    {outcome?.status ?? "unknown"}
                  </span>
                  {outcome?.code && <span className="md-pill mono">{outcome.code}</span>}
                </>
              )}
            </div>
            <span className="muted mono tabular-nums" style={{ fontSize: 10.5 }}>
              {lastRecord.durationMs}ms
              {outcome?.requestId ? ` · ${outcome.requestId.slice(0, 12)}` : ""}
            </span>
          </div>

          {lastRecord.transportError && (
            <div className="notice-line warn" style={{ fontSize: 11.5 }}>
              {lastRecord.transportError}
            </div>
          )}

          {outcome && !outcome.ok && outcome.error && (
            <div className="notice-line warn" style={{ fontSize: 11.5 }}>
              {outcome.error}
            </div>
          )}

          {outcome?.ok && lastRecord.action === "capture_ui_tree" && resultObj && (
            <div style={{ display: "grid", gap: 4 }}>
              <div className="session-meta mono" style={{ fontSize: 11 }}>
                <span>pkg: {String(resultObj.packageName ?? "unknown")}</span>
                <span>nodes: {String(resultObj.count ?? uiNodes.length)}</span>
                <span className="md-pill ok">
                  {zh
                    ? `密码框隔离: ${String(resultObj.redactedPasswordFields ?? 0)}`
                    : `Passwords redacted: ${String(resultObj.redactedPasswordFields ?? 0)}`}
                </span>
              </div>
              {uiNodes.length > 0 && (
                <div className="device-task-list">
                  {uiNodes.slice(0, 12).map((n, idx) => (
                    <div key={idx} className="device-task-list-item mono">
                      <span>{String(n.text || n.contentDescription || n.className || "Node")}</span>
                      {Boolean(n.clickable) && <span className="md-pill">clickable</span>}
                      {Boolean(n.isPassword) && <span className="md-pill warn">redacted</span>}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {outcome?.ok && lastRecord.action === "get_notifications" && (
            <div className="device-task-list">
              {notifications.length === 0 ? (
                <div className="muted" style={{ fontSize: 11 }}>
                  {zh ? "手机端通知收件箱为空。" : "No redacted notifications returned."}
                </div>
              ) : (
                notifications.slice(0, 8).map((n, idx) => (
                  <div key={n.id ?? idx} className="device-task-list-item">
                    <strong style={{ fontSize: 11.5 }}>{n.title || n.packageName}</strong>
                    <span className="muted" style={{ fontSize: 11 }}>
                      {n.text}
                    </span>
                  </div>
                ))
              )}
            </div>
          )}

          {outcome && (
            <details style={{ marginTop: 4 }}>
              <summary className="muted" style={{ fontSize: 11, cursor: "pointer" }}>
                {zh ? "查看原始 JSON 回传" : "Inspect raw JSON outcome"}
              </summary>
              <pre className="ask-pre" style={{ maxHeight: 160, overflow: "auto", marginTop: 6 }}>
                {JSON.stringify(outcome, null, 2)}
              </pre>
            </details>
          )}
        </div>
      )}
    </div>
  );
};
