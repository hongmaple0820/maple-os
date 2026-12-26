import type { StageToTauriMsg, TauriToStageMsg } from "../contracts/types";

export interface DaemonConnection {
  baseUrl: string;
  token: string;
}

export interface JumpResult {
  jumped: boolean;
  method: string;
  matchedTitle?: string;
  reason?: string;
}

export interface UpdateCheckResult {
  status: "up-to-date" | "available" | "error";
  version?: string;
  notes?: string;
  endpoint?: string;
  downloadUrl?: string;
  message?: string;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
    __magpiePetStageRafRunning?: boolean;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

export async function resolveDaemonConnection(): Promise<DaemonConnection | null> {
  if (isTauriRuntime()) {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const conn = await invoke<DaemonConnection>("get_daemon_connection");
      if (conn?.baseUrl && conn?.token) return conn;
    } catch {
      return null;
    }
  }
  const params = new URLSearchParams(window.location.search);
  const hashQuery = window.location.hash.includes("?")
    ? new URLSearchParams(window.location.hash.split("?")[1])
    : null;
  const api = params.get("api") ?? hashQuery?.get("api");
  const token = params.get("token") ?? hashQuery?.get("token");
  if (api && token) {
    return { baseUrl: api.replace(/\/+$/, ""), token };
  }
  return null;
}

export async function sendStageMsg(msg: StageToTauriMsg): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("stage_ipc", { msg });
  } catch {
    // Ignore when non-stage or offline
  }
}

export async function focusCockpitTarget(payload: {
  domain: string;
  targetKind?: string | null;
  targetId?: string | null;
  askId?: string | null;
}): Promise<void> {
  await sendStageMsg({
    cmd: "focus_cockpit_target",
    domain: payload.domain,
    targetKind: payload.targetKind ?? null,
    targetId: payload.targetId ?? null,
    askId: payload.askId ?? null,
  });
}

export async function notifyActiveContext(payload: {
  activeRoomTitle?: string | null;
  activeSessionId?: string | null;
  activePetId?: string | null;
}): Promise<void> {
  await sendStageMsg({
    cmd: "notify_active_context",
    activeRoomTitle: payload.activeRoomTitle ?? null,
    activeSessionId: payload.activeSessionId ?? null,
    activePetId: payload.activePetId ?? null,
  });
}

export async function jumpToSessionWindow(
  sessionId: string,
  client: string,
  projectPath: string,
  pid?: number
): Promise<JumpResult | null> {
  if (!isTauriRuntime()) return null;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<JumpResult>("jump_to_session", {
    sessionId,
    client,
    projectPath,
    pid: pid ?? null,
  });
}

export async function toggleWindow(role: "cockpit" | "hud" | "pet-strip"): Promise<void> {
  if (!isTauriRuntime()) return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("toggle_window", { role });
}

export async function getAutostart(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    return await invoke<boolean>("get_autostart");
  } catch {
    return false;
  }
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<boolean>("set_autostart", { enabled });
}

export async function checkForUpdates(mirrorBase?: string): Promise<UpdateCheckResult> {
  if (!isTauriRuntime()) {
    return {
      status: "error",
      message: "Updater is only available inside the native desktop installer runtime.",
    };
  }
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<UpdateCheckResult>("check_for_updates", {
    mirrorBase: mirrorBase?.trim() || null,
  });
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!url.startsWith("https://") && !url.startsWith("http://")) return;
  if (isTauriRuntime()) {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("open_external_url", { url });
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

export async function onTauriStageEvent(
  cb: (msg: TauriToStageMsg) => void
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  try {
    const { listen } = await import("@tauri-apps/api/event");
    const unlisten = await listen<TauriToStageMsg>("tauri-stage-event", (event) => {
      if (event.payload) cb(event.payload);
    });
    return unlisten;
  } catch {
    return () => {};
  }
}
