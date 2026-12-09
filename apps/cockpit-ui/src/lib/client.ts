import type { DecisionRequest, HudSettings } from "../contracts/types";
import type {
  CheckpointItem,
  DiffFileItem,
  HudSnapshotPayload,
  ImBindCodePayload,
  ImConfigUpdate,
  ImStatusPayload,
  InstalledPetPack,
  IntelBriefingPayload,
  IntelDealsPayload,
  IntelResetsPayload,
  LaunchedCliProcessItem,
  MeshPairQrPayload,
  MeshStatusPayload,
  PetStageState,
  PluginHealth,
  PtySessionItem,
  TreeEntryItem,
  WearableFramePayload,
  WorkbenchStatusPayload,
  WorktreeItem,
} from "./apiTypes";

export interface SseCallbacks {
  onEvent?: (eventName: string, data: unknown) => void;
  onStatusChange?: (connected: boolean) => void;
}

export class DeckClient {
  readonly baseUrl: string;
  readonly token: string;

  constructor(baseUrl: string, token: string) {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
    this.token = token;
  }

  private async request<T>(path: string, init?: RequestInit): Promise<T> {
    const headers = new Headers(init?.headers ?? {});
    headers.set("Authorization", `Bearer ${this.token}`);
    if (init?.body && !headers.has("Content-Type")) {
      headers.set("Content-Type", "application/json");
    }
    const res = await fetch(`${this.baseUrl}${path}`, {
      ...init,
      headers,
    });
    const text = await res.text();
    let parsed: unknown = {};
    try {
      parsed = text ? JSON.parse(text) : {};
    } catch {
      parsed = { error: text };
    }
    if (!res.ok) {
      const errObj = parsed as { error?: string; code?: string };
      throw new Error(errObj?.error || errObj?.code || `HTTP ${res.status}`);
    }
    return parsed as T;
  }

  getSnapshot(period = "24h"): Promise<HudSnapshotPayload> {
    return this.request<HudSnapshotPayload>(
      `/api/hud-snapshot?period=${encodeURIComponent(period)}`
    );
  }

  listPlugins(): Promise<{ at: number; plugins: PluginHealth[] }> {
    return this.request<{ at: number; plugins: PluginHealth[] }>("/api/plugins");
  }

  togglePlugin(id: string, enabled: boolean): Promise<{ ok: boolean; plugin: PluginHealth }> {
    return this.request<{ ok: boolean; plugin: PluginHealth }>(
      `/api/plugins/${encodeURIComponent(id)}/toggle`,
      {
        method: "POST",
        body: JSON.stringify({ enabled }),
      }
    );
  }

  updateSettings(patch: Partial<HudSettings>): Promise<HudSettings> {
    return this.request<HudSettings>("/api/settings", {
      method: "POST",
      body: JSON.stringify(patch),
    });
  }

  decideAsk(req: DecisionRequest): Promise<{ ok: boolean; ask?: unknown }> {
    return this.request<{ ok: boolean; ask?: unknown }>("/api/asks/decide", {
      method: "POST",
      body: JSON.stringify(req),
    });
  }

  sendMessage(to: string, text: string): Promise<{ id: string; state: string; reason?: string }> {
    return this.request<{ id: string; state: string; reason?: string }>("/api/send", {
      method: "POST",
      body: JSON.stringify({ to, text }),
    });
  }

  getPetsState(): Promise<PetStageState> {
    return this.request<PetStageState>("/api/pets/state");
  }

  sayPet(petId: string, text: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/pets/say", {
      method: "POST",
      body: JSON.stringify({ petId, text, ttlMs: 4200 }),
    });
  }

  setFocusShield(active: boolean): Promise<{ ok: boolean; focusShield: boolean }> {
    return this.request<{ ok: boolean; focusShield: boolean }>("/api/pets/focus-shield", {
      method: "POST",
      body: JSON.stringify({ active }),
    });
  }

  getIntelResets(force = false): Promise<IntelResetsPayload> {
    return this.request<IntelResetsPayload>(`/api/intel/resets?force=${force}`);
  }

  getIntelBriefing(force = false): Promise<IntelBriefingPayload> {
    return this.request<IntelBriefingPayload>(`/api/intel/briefing?force=${force}`);
  }

  getIntelDeals(force = false): Promise<IntelDealsPayload> {
    return this.request<IntelDealsPayload>(`/api/intel/deals?force=${force}`);
  }

  refreshIntel(): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/intel/refresh", { method: "POST" });
  }

  listPetPacks(): Promise<{ at: number; packs: InstalledPetPack[] }> {
    return this.request<{ at: number; packs: InstalledPetPack[] }>("/api/pets/packs");
  }

  importPetPack(sourceDir: string): Promise<{ ok: boolean; pack: InstalledPetPack }> {
    return this.request<{ ok: boolean; pack: InstalledPetPack }>("/api/pets/packs/import", {
      method: "POST",
      body: JSON.stringify({ sourceDir }),
    });
  }

  deletePetPack(id: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>(`/api/pets/packs/${encodeURIComponent(id)}`, {
      method: "DELETE",
    });
  }

  installExternalPlugin(sourceDir: string): Promise<{ ok: boolean; plugin: PluginHealth }> {
    return this.request<{ ok: boolean; plugin: PluginHealth }>("/api/plugins/install", {
      method: "POST",
      body: JSON.stringify({ sourceDir }),
    });
  }

  async getPluginUiSlotHtml(id: string): Promise<string> {
    const res = await fetch(`${this.baseUrl}/api/plugins/${encodeURIComponent(id)}/ui-slot`, {
      headers: { Authorization: `Bearer ${this.token}` },
    });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return res.text();
  }

  getMeshStatus(): Promise<MeshStatusPayload> {
    return this.request<MeshStatusPayload>("/api/mesh/status");
  }

  createMeshPairQr(ttlSecs = 300): Promise<MeshPairQrPayload> {
    return this.request<MeshPairQrPayload>("/api/mesh/pair-qr", {
      method: "POST",
      body: JSON.stringify({ ttlSecs, includeLoopback: false }),
    });
  }

  pairMeshUri(uri: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/mesh/pair", {
      method: "POST",
      body: JSON.stringify({ uri }),
    });
  }

  deleteMeshPeer(envId: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>(`/api/mesh/peers/${encodeURIComponent(envId)}`, {
      method: "DELETE",
    });
  }

  getWearableFrame(): Promise<WearableFramePayload> {
    return this.request<WearableFramePayload>("/api/wearable/frame");
  }

  getWorkbenchStatus(): Promise<WorkbenchStatusPayload> {
    return this.request<WorkbenchStatusPayload>("/api/workbench/status");
  }

  activateWorkbench(enabled: boolean): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/workbench/activate", {
      method: "POST",
      body: JSON.stringify({ enabled }),
    });
  }

  getWorkbenchTree(repo: string): Promise<{ ok: boolean; entries: TreeEntryItem[] }> {
    return this.request<{ ok: boolean; entries: TreeEntryItem[] }>(
      `/api/workbench/tree?repo=${encodeURIComponent(repo)}`
    );
  }

  getWorkbenchDiff(repo: string): Promise<{ ok: boolean; files: DiffFileItem[] }> {
    return this.request<{ ok: boolean; files: DiffFileItem[] }>(
      `/api/workbench/diff?repo=${encodeURIComponent(repo)}`
    );
  }

  listWorktrees(repo: string): Promise<{ ok: boolean; worktrees: WorktreeItem[] }> {
    return this.request<{ ok: boolean; worktrees: WorktreeItem[] }>(
      `/api/workbench/worktrees?repo=${encodeURIComponent(repo)}`
    );
  }

  createWorktree(repo: string, slug: string): Promise<{ ok: boolean; worktree: WorktreeItem }> {
    return this.request<{ ok: boolean; worktree: WorktreeItem }>("/api/workbench/worktrees", {
      method: "POST",
      body: JSON.stringify({ repo, slug }),
    });
  }

  deleteWorktree(repo: string, slug: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>(
      `/api/workbench/worktrees?repo=${encodeURIComponent(repo)}&slug=${encodeURIComponent(slug)}`,
      { method: "DELETE" }
    );
  }

  listCheckpoints(repo: string): Promise<{ ok: boolean; checkpoints: CheckpointItem[] }> {
    return this.request<{ ok: boolean; checkpoints: CheckpointItem[] }>(
      `/api/workbench/checkpoints?repo=${encodeURIComponent(repo)}`
    );
  }

  createCheckpoint(
    repo: string,
    sessionId: string,
    seq: number,
    summary: string
  ): Promise<{ ok: boolean; checkpoint: CheckpointItem }> {
    return this.request<{ ok: boolean; checkpoint: CheckpointItem }>(
      "/api/workbench/checkpoints",
      {
        method: "POST",
        body: JSON.stringify({ repo, sessionId, seq, summary }),
      }
    );
  }

  restoreCheckpoint(repo: string, gitRef: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/workbench/checkpoints/restore", {
      method: "POST",
      body: JSON.stringify({ repo, gitRef }),
    });
  }

  spawnPty(cwd: string, cols = 96, rows = 24): Promise<{ ok: boolean; pty: PtySessionItem }> {
    return this.request<{ ok: boolean; pty: PtySessionItem }>("/api/workbench/pty", {
      method: "POST",
      body: JSON.stringify({ cwd, cols, rows }),
    });
  }

  killPty(id: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>(`/api/workbench/pty/${encodeURIComponent(id)}`, {
      method: "DELETE",
    });
  }

  launchCli(
    clientName: string,
    repo: string,
    prompt: string,
    resumeSessionId?: string
  ): Promise<{ ok: boolean; process: LaunchedCliProcessItem }> {
    return this.request<{ ok: boolean; process: LaunchedCliProcessItem }>(
      "/api/workbench/launch",
      {
        method: "POST",
        body: JSON.stringify({
          client: clientName,
          repo,
          prompt,
          ...(resumeSessionId?.trim() ? { resumeSessionId: resumeSessionId.trim() } : {}),
        }),
      }
    );
  }

  interruptPid(pid: number): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/workbench/interrupt", {
      method: "POST",
      body: JSON.stringify({ pid }),
    });
  }

  getImStatus(): Promise<ImStatusPayload> {
    return this.request<ImStatusPayload>("/api/im/status");
  }

  saveImConfig(patch: ImConfigUpdate): Promise<{ ok: boolean } & Pick<ImStatusPayload, "status" | "config">> {
    return this.request<{ ok: boolean } & Pick<ImStatusPayload, "status" | "config">>("/api/im/config", {
      method: "POST",
      body: JSON.stringify(patch),
    });
  }

  issueImBindCode(channel?: string): Promise<ImBindCodePayload> {
    return this.request<ImBindCodePayload>("/api/im/bind-code", {
      method: "POST",
      body: JSON.stringify(channel ? { channel } : {}),
    });
  }

  deleteImBinding(id: string): Promise<{ ok: boolean; deleted: boolean }> {
    return this.request<{ ok: boolean; deleted: boolean }>(
      `/api/im/bindings/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  startOneBotWorker(wsUrl?: string, accessToken?: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/im/workers/onebot/start", {
      method: "POST",
      body: JSON.stringify({ wsUrl, accessToken }),
    });
  }

  stopOneBotWorker(): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/im/workers/onebot/stop", {
      method: "POST",
    });
  }

  startBilibiliLiveWorker(roomId: number, wsUrl?: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/im/workers/bilibili-live/start", {
      method: "POST",
      body: JSON.stringify({ roomId, wsUrl }),
    });
  }

  stopBilibiliLiveWorker(): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/im/workers/bilibili-live/stop", {
      method: "POST",
    });
  }

  ptyWsUrl(id: string, offset = 0): string {
    const wsBase = this.baseUrl.replace(/^http:/i, "ws:").replace(/^https:/i, "wss:");
    return `${wsBase}/api/workbench/pty/${encodeURIComponent(id)}/ws?token=${encodeURIComponent(
      this.token
    )}&offset=${offset}`;
  }

  /** Connects authenticated EventStream with bounded exponential reconnect. */
  connectEvents(callbacks: SseCallbacks): () => void {
    let closed = false;
    let ctrl: AbortController | null = null;
    let backoffMs = 1000;

    const pump = async () => {
      while (!closed) {
        ctrl = new AbortController();
        try {
          const res = await fetch(`${this.baseUrl}/api/events`, {
            headers: {
              Authorization: `Bearer ${this.token}`,
              Accept: "text/event-stream",
            },
            signal: ctrl.signal,
          });
          if (!res.ok || !res.body) {
            throw new Error(`SSE HTTP ${res.status}`);
          }
          callbacks.onStatusChange?.(true);
          backoffMs = 1000;

          const reader = res.body.getReader();
          const decoder = new TextDecoder();
          let buffer = "";
          let curEvent = "message";
          let dataLines: string[] = [];

          while (!closed) {
            const { value, done } = await reader.read();
            if (done) break;
            buffer += decoder.decode(value, { stream: true });
            let nl = buffer.indexOf("\n");
            while (nl !== -1) {
              const rawLine = buffer.slice(0, nl).replace(/\r$/, "");
              buffer = buffer.slice(nl + 1);
              if (rawLine === "") {
                if (dataLines.length > 0) {
                  const joined = dataLines.join("\n");
                  let payload: unknown = joined;
                  try {
                    payload = JSON.parse(joined);
                  } catch {
                    // keep plain text
                  }
                  callbacks.onEvent?.(curEvent, payload);
                }
                curEvent = "message";
                dataLines = [];
              } else if (rawLine.startsWith("event:")) {
                curEvent = rawLine.slice(6).trim() || "message";
              } else if (rawLine.startsWith("data:")) {
                dataLines.push(rawLine.slice(5).trimStart());
              }
              nl = buffer.indexOf("\n");
            }
          }
        } catch {
          callbacks.onStatusChange?.(false);
        }
        if (closed) break;
        await new Promise((r) => setTimeout(r, backoffMs));
        backoffMs = Math.min(backoffMs * 2, 8000);
      }
    };

    void pump();
    return () => {
      closed = true;
      ctrl?.abort();
    };
  }
}
