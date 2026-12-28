import type {
  AgentDefinitionRecord,
  AgentInstanceRecord,
  DecisionRequest,
  HudSettings,
  LlmProviderRecord,
  ProjectRecord,
  UnifiedSession,
} from "../contracts/types";
import type {
  AddSessionAttachmentPayload,
  AdvanceWorkflowRunOutcome,
  AdvanceWorkflowRunPayload,
  AgentDefinitionCreatePayload,
  AgentInstanceSpawnPayload,
  AutomationRule,
  AutomationRunLog,
  BotChatMessageRecord,
  BotChatSendPayload,
  BotDispatchPayload,
  BotGroupRecord,
  BotProfile,
  BotThreadWorktreeRecord,
  CheckpointItem,
  CollabMessage,
  CollabTask,
  ComputerUseAuditEntry,
  ComputerUseMode,
  ComputerUseStatus,
  CoreWorkflowDefinition,
  CreateAutomationPayload,
  CreateCollabRunPayload,
  CreateCollabTaskPayload,
  CreateGatewayClientPayload,
  CreateMcpServerPayload,
  CreateSessionPayload,
  DecideCollabGatePayload,
  DecisionGate,
  DesktopWindowInfo,
  DeviceTaskDispatchPayload,
  DeviceTaskDispatchResponse,
  DiffFileItem,
  DispatchCollabPayload,
  DshAgentPackStatus,
  EsmPluginInspection,
  ExternalManifestInfo,
  FederatedUiResource,
  FederationDiscoverPayload,
  FilePreviewPayload,
  FileTreeEntry,
  ForkBotThreadPayload,
  ForkSessionPayload,
  ForkSessionResponse,
  GatewayClientRecord,
  GatewayClientTokenResponse,
  GatewayPermissionLevel,
  GatewayPolicy,
  GatewayPolicyUpdatePayload,
  GatewaySkillsInstallPayload,
  GatewaySkillsInstallResponse,
  GatewaySkillsListPayload,
  GatewayStatusPayload,
  GatewayToolCallOutcome,
  GatewayToolCallPayload,
  GatewayToolDescriptor,
  GatewayToolInvocationRecord,
  GroupThreadRecord,
  HealthPayload,
  HudSnapshotPayload,
  ImBindCodePayload,
  ImConfigUpdate,
  ImPushAskPayload,
  ImPushTextPayload,
  ImStatusPayload,
  InstalledPetPack,
  InstalledRuntimeInfo,
  IntelBriefingPayload,
  IntelDealsPayload,
  IntelResetsPayload,
  KernelAttentionEntryResponse,
  KernelAttentionListQuery,
  KernelAttentionListResponse,
  KernelAttentionRecordPayload,
  KernelAttentionRecordResponse,
  KernelAttentionResolvePayload,
  KernelAttentionRevisionPayload,
  KernelInboxEnqueuePayload,
  KernelInboxEnqueueResponse,
  KernelInboxListResponse,
  LaunchedCliProcessItem,
  LaunchWorkflowPayload,
  LlmProviderUpsertPayload,
  MapleGatewaySkillDocument,
  McpServerEntry,
  MemloomItemView,
  MemloomStatusReport,
  MemoryRevision,
  MeshPairQrPayload,
  MeshStatusPayload,
  ModelCatalogGroup,
  ModeTemplate,
  MountedServerSummary,
  OpenCollabGatePayload,
  OutboxEntry,
  PetAgentBindingRecord,
  PetConversePayload,
  PetConverseResponse,
  PetConversationTurnRecord,
  PetInteractPayload,
  PetMovePayload,
  PetStageState,
  PluginAuditEntry,
  PluginHealth,
  PostCollabMessagePayload,
  ProjectCreatePayload,
  PtySessionItem,
  RecordWorkflowEvidencePayload,
  RunSnapshot,
  ScaleAdapterStatus,
  SessionAttachmentRecord,
  SessionChatPayload,
  SessionLineageInfo,
  SessionModelPayload,
  SessionSearchParams,
  SessionSearchResponse,
  SessionTranscriptResponse,
  TurnDispatchRecord,
  UpsertThreadWorktreePayload,
  SkillEntry,
  SupervisedLogResponse,
  TreeEntryItem,
  UpdateGatewayClientPayload,
  UpdateSessionPayload,
  UpsertBotGroupPayload,
  UpsertBotPayload,
  UpsertPetBindingPayload,
  UsageSeriesPayload,
  VoiceBackendConfigResponse,
  VoiceBackendConfigUpdate,
  VoiceSttOutcome,
  WearableFramePayload,
  WorkbenchStatusPayload,
  WorkflowEvidenceRecord,
  WorkflowGateVerification,
  WorkflowRunDetailResponse,
  WorkflowRunRecord,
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

  getHealth(): Promise<HealthPayload> {
    return this.request<HealthPayload>("/api/health");
  }

  getSnapshot(period = "24h"): Promise<HudSnapshotPayload> {
    return this.request<HudSnapshotPayload>(
      `/api/hud-snapshot?period=${encodeURIComponent(period)}`
    );
  }

  getTokenSeries(period: "24h" | "7d" | "30d" = "24h"): Promise<UsageSeriesPayload> {
    return this.request<UsageSeriesPayload>(
      `/api/tokens/series?period=${encodeURIComponent(period)}`
    );
  }

  listProjects(): Promise<{ at: number; projects: ProjectRecord[] }> {
    return this.request<{ at: number; projects: ProjectRecord[] }>("/api/projects");
  }

  createProject(body: ProjectCreatePayload): Promise<{ ok: boolean; project: ProjectRecord }> {
    return this.request<{ ok: boolean; project: ProjectRecord }>("/api/projects", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  deleteProject(id: string): Promise<{ ok: boolean; deleted: boolean }> {
    return this.request<{ ok: boolean; deleted: boolean }>(
      `/api/projects/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  listAgentDefinitions(): Promise<{ at: number; definitions: AgentDefinitionRecord[] }> {
    return this.request<{ at: number; definitions: AgentDefinitionRecord[] }>(
      "/api/agents/definitions"
    );
  }

  createAgentDefinition(
    body: AgentDefinitionCreatePayload
  ): Promise<{ ok: boolean; definition: AgentDefinitionRecord }> {
    return this.request<{ ok: boolean; definition: AgentDefinitionRecord }>(
      "/api/agents/definitions",
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  deleteAgentDefinition(id: string): Promise<{ ok: boolean; deleted: boolean }> {
    return this.request<{ ok: boolean; deleted: boolean }>(
      `/api/agents/definitions/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  listAgentInstances(): Promise<{ at: number; instances: AgentInstanceRecord[] }> {
    return this.request<{ at: number; instances: AgentInstanceRecord[] }>(
      "/api/agents/instances"
    );
  }

  spawnAgentInstance(
    body: AgentInstanceSpawnPayload
  ): Promise<{ ok: boolean; instance: AgentInstanceRecord }> {
    return this.request<{ ok: boolean; instance: AgentInstanceRecord }>(
      "/api/agents/instances/spawn",
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  stopAgentInstance(id: string): Promise<{ ok: boolean; instance: AgentInstanceRecord }> {
    return this.request<{ ok: boolean; instance: AgentInstanceRecord }>(
      `/api/agents/instances/${encodeURIComponent(id)}/stop`,
      { method: "POST" }
    );
  }

  getAgentInstanceLogs(id: string, offset = 0): Promise<SupervisedLogResponse> {
    return this.request<SupervisedLogResponse>(
      `/api/agents/instances/${encodeURIComponent(id)}/logs?offset=${encodeURIComponent(
        String(offset)
      )}`
    );
  }

  listAgentRuntimes(): Promise<{ at: number; runtimes: InstalledRuntimeInfo[] }> {
    return this.request<{ at: number; runtimes: InstalledRuntimeInfo[] }>("/api/agents/runtimes");
  }

  restartAgentInstance(
    id: string,
    body?: { model?: string; prompt?: string }
  ): Promise<{ ok: boolean; instance: AgentInstanceRecord }> {
    return this.request<{ ok: boolean; instance: AgentInstanceRecord }>(
      `/api/agents/instances/${encodeURIComponent(id)}/restart`,
      {
        method: "POST",
        body: JSON.stringify(body ?? {}),
      }
    );
  }

  sendAgentInstanceFollowup(
    id: string,
    body: { prompt: string; model?: string }
  ): Promise<{ ok: boolean; instance: AgentInstanceRecord }> {
    return this.request<{ ok: boolean; instance: AgentInstanceRecord }>(
      `/api/agents/instances/${encodeURIComponent(id)}/send`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  listLlmProviders(): Promise<{ at: number; providers: LlmProviderRecord[] }> {
    return this.request<{ at: number; providers: LlmProviderRecord[] }>("/api/llm/providers");
  }

  upsertLlmProvider(
    body: LlmProviderUpsertPayload
  ): Promise<{ ok: boolean; provider: LlmProviderRecord }> {
    return this.request<{ ok: boolean; provider: LlmProviderRecord }>("/api/llm/providers", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  deleteLlmProvider(id: string): Promise<{ ok: boolean; deleted?: boolean }> {
    return this.request<{ ok: boolean; deleted?: boolean }>(
      `/api/llm/providers/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  testLlmProvider(id: string): Promise<{ ok: boolean; message?: string; error?: string }> {
    return this.request<{ ok: boolean; message?: string; error?: string }>(
      `/api/llm/providers/${encodeURIComponent(id)}/test`,
      { method: "POST" }
    );
  }

  getModelsCatalog(): Promise<{ at: number; groups: ModelCatalogGroup[] }> {
    return this.request<{ at: number; groups: ModelCatalogGroup[] }>("/api/models/catalog");
  }

  createSession(
    body: CreateSessionPayload
  ): Promise<{ ok: boolean; session: UnifiedSession; turnId?: string | null }> {
    return this.request<{ ok: boolean; session: UnifiedSession; turnId?: string | null }>(
      "/api/sessions/create",
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  getSessionTranscript(id: string): Promise<SessionTranscriptResponse> {
    return this.request<SessionTranscriptResponse>(
      `/api/sessions/${encodeURIComponent(id)}/transcript`
    );
  }

  updateSession(
    id: string,
    body: UpdateSessionPayload
  ): Promise<{ ok: boolean; sessionId: string; lineage?: SessionLineageInfo | null }> {
    return this.request<{ ok: boolean; sessionId: string; lineage?: SessionLineageInfo | null }>(
      `/api/sessions/${encodeURIComponent(id)}`,
      {
        method: "PATCH",
        body: JSON.stringify(body),
      }
    );
  }

  deleteSession(
    id: string
  ): Promise<{ ok: boolean; deleted: boolean; sessionId: string }> {
    return this.request<{ ok: boolean; deleted: boolean; sessionId: string }>(
      `/api/sessions/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  forkSession(
    id: string,
    body: ForkSessionPayload = {}
  ): Promise<ForkSessionResponse> {
    return this.request<ForkSessionResponse>(
      `/api/sessions/${encodeURIComponent(id)}/fork`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  listSessionAttachments(
    id: string
  ): Promise<{ ok: boolean; sessionId: string; attachments: SessionAttachmentRecord[] }> {
    return this.request<{ ok: boolean; sessionId: string; attachments: SessionAttachmentRecord[] }>(
      `/api/sessions/${encodeURIComponent(id)}/attachments`
    );
  }

  addSessionAttachment(
    id: string,
    body: AddSessionAttachmentPayload
  ): Promise<{ ok: boolean; attachment: SessionAttachmentRecord }> {
    return this.request<{ ok: boolean; attachment: SessionAttachmentRecord }>(
      `/api/sessions/${encodeURIComponent(id)}/attachments`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  deleteSessionAttachment(
    id: string,
    attachmentId: string
  ): Promise<{ ok: boolean; deleted: boolean; sessionId: string; attachmentId: string }> {
    return this.request<{ ok: boolean; deleted: boolean; sessionId: string; attachmentId: string }>(
      `/api/sessions/${encodeURIComponent(id)}/attachments/${encodeURIComponent(attachmentId)}`,
      { method: "DELETE" }
    );
  }

  sendSessionChat(
    id: string,
    body: SessionChatPayload
  ): Promise<{ ok: boolean; sessionId: string; turnId: string }> {
    return this.request<{ ok: boolean; sessionId: string; turnId: string }>(
      `/api/sessions/${encodeURIComponent(id)}/chat`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  setSessionModel(
    id: string,
    body: SessionModelPayload
  ): Promise<{
    ok: boolean;
    sessionId: string;
    model?: string | null;
    reasoningEffort?: string | null;
    providerId?: string | null;
  }> {
    return this.request<{
      ok: boolean;
      sessionId: string;
      model?: string | null;
      reasoningEffort?: string | null;
      providerId?: string | null;
    }>(`/api/sessions/${encodeURIComponent(id)}/model`, {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  openSessionPty(
    id: string
  ): Promise<{ ok: boolean; sessionId: string; ptyId: string; cwd: string }> {
    return this.request<{ ok: boolean; sessionId: string; ptyId: string; cwd: string }>(
      `/api/sessions/${encodeURIComponent(id)}/pty`,
      { method: "POST" }
    );
  }

  searchSessions(params: SessionSearchParams = {}): Promise<SessionSearchResponse> {
    const qs = new URLSearchParams();
    qs.set("q", params.q ?? "");
    qs.set("projectPath", params.projectPath ?? "");
    qs.set("activeOnly", String(Boolean(params.activeOnly)));
    qs.set("limit", String(params.limit ?? 50));
    qs.set("offset", String(params.offset ?? 0));
    return this.request<SessionSearchResponse>(`/api/sessions/search?${qs.toString()}`);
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

  sayPet(petId: string, text: string, durationMs = 4200): Promise<{ ok: boolean; stage?: PetStageState }> {
    return this.request<{ ok: boolean; stage?: PetStageState }>("/api/pets/say", {
      method: "POST",
      body: JSON.stringify({ petId, text, durationMs }),
    });
  }

  emotePet(petId: string, emote: string): Promise<{ ok: boolean; stage?: PetStageState }> {
    return this.request<{ ok: boolean; stage?: PetStageState }>("/api/pets/emote", {
      method: "POST",
      body: JSON.stringify({ petId, emote }),
    });
  }

  interactPet(
    body: PetInteractPayload
  ): Promise<{ ok: boolean; message?: string; stage?: PetStageState }> {
    return this.request<{ ok: boolean; message?: string; stage?: PetStageState }>(
      "/api/pets/interact",
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  movePet(body: PetMovePayload): Promise<{ ok: boolean; stage?: PetStageState }> {
    return this.request<{ ok: boolean; stage?: PetStageState }>("/api/pets/move", {
      method: "POST",
      body: JSON.stringify(body),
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

  listPetBindings(): Promise<{ at: number; bindings: PetAgentBindingRecord[] }> {
    return this.request<{ at: number; bindings: PetAgentBindingRecord[] }>("/api/pets/bindings");
  }

  upsertPetBinding(body: UpsertPetBindingPayload): Promise<{
    ok: boolean;
    binding: PetAgentBindingRecord;
    stage?: PetStageState | null;
  }> {
    return this.request("/api/pets/bindings", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  deletePetBinding(petId: string): Promise<{ ok: boolean; deleted: boolean }> {
    return this.request(`/api/pets/bindings/${encodeURIComponent(petId)}`, {
      method: "DELETE",
    });
  }

  getPetHistory(
    petId: string,
    limit = 60
  ): Promise<{ at: number; petId: string; turns: PetConversationTurnRecord[] }> {
    return this.request(
      `/api/pets/${encodeURIComponent(petId)}/history?limit=${encodeURIComponent(String(limit))}`
    );
  }

  clearPetHistory(petId: string): Promise<{ ok: boolean; cleared: number }> {
    return this.request(`/api/pets/${encodeURIComponent(petId)}/history`, {
      method: "DELETE",
    });
  }

  conversePet(petId: string, body: PetConversePayload): Promise<PetConverseResponse> {
    return this.request(`/api/pets/${encodeURIComponent(petId)}/converse`, {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  triggerVoiceWake(body?: {
    petId?: string;
    chord?: string;
    source?: string;
  }): Promise<{ ok: boolean; at: number; petId: string; chord: string; stage?: PetStageState | null }> {
    return this.request("/api/pets/voice/wake", {
      method: "POST",
      body: JSON.stringify(body ?? {}),
    });
  }

  getVoiceCapabilities(): Promise<VoiceBackendConfigResponse> {
    return this.request<VoiceBackendConfigResponse>("/api/voice/capabilities");
  }

  getVoiceConfig(): Promise<VoiceBackendConfigResponse> {
    return this.request<VoiceBackendConfigResponse>("/api/voice/config");
  }

  saveVoiceConfig(body: VoiceBackendConfigUpdate): Promise<VoiceBackendConfigResponse> {
    return this.request<VoiceBackendConfigResponse>("/api/voice/config", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  async transcribeVoiceAudio(audioBlob: Blob, language?: string): Promise<VoiceSttOutcome> {
    const qs = language ? `?language=${encodeURIComponent(language)}` : "";
    const res = await fetch(`${this.baseUrl}/api/voice/stt${qs}`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${this.token}`,
        "Content-Type": audioBlob.type || "audio/wav",
      },
      body: audioBlob,
    });
    const text = await res.text();
    let parsed: Record<string, unknown> = {};
    try {
      parsed = JSON.parse(text) as Record<string, unknown>;
    } catch {
      // non-json error
    }
    if (!res.ok) {
      throw new Error(String(parsed.error || `STT HTTP ${res.status}: ${text}`));
    }
    return parsed as unknown as VoiceSttOutcome;
  }

  async synthesizeVoiceSpeech(body: {
    text: string;
    petId?: string;
    voice?: string;
    speed?: number;
  }): Promise<{ blob: Blob; provider: string; durationMs: number }> {
    const res = await fetch(`${this.baseUrl}/api/voice/tts`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${this.token}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify(body),
    });
    if (!res.ok) {
      const errText = await res.text();
      let msg = `TTS HTTP ${res.status}: ${errText}`;
      try {
        const parsed = JSON.parse(errText) as { error?: string };
        if (parsed.error) msg = parsed.error;
      } catch {
        // keep raw
      }
      throw new Error(msg);
    }
    const blob = await res.blob();
    const provider = res.headers.get("x-maple-tts-provider") || "backend";
    const durationMs = Number(res.headers.get("x-maple-tts-duration-ms") || "0") || 0;
    return { blob, provider, durationMs };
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

  dispatchDeviceTask(
    envId: string,
    body: DeviceTaskDispatchPayload
  ): Promise<DeviceTaskDispatchResponse> {
    return this.request<DeviceTaskDispatchResponse>(
      `/api/mesh/peers/${encodeURIComponent(envId)}/device-task`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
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

  resizePty(id: string, cols: number, rows: number): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>(
      `/api/workbench/pty/${encodeURIComponent(id)}/resize`,
      {
        method: "POST",
        body: JSON.stringify({ cols, rows }),
      }
    );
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

  startQqOfficialWorker(gatewayUrl: string, botToken?: string): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/im/workers/qq-official/start", {
      method: "POST",
      body: JSON.stringify(botToken ? { gatewayUrl, botToken } : { gatewayUrl }),
    });
  }

  stopQqOfficialWorker(): Promise<{ ok: boolean }> {
    return this.request<{ ok: boolean }>("/api/im/workers/qq-official/stop", {
      method: "POST",
    });
  }

  pushImText(
    body: ImPushTextPayload
  ): Promise<{ ok: boolean; channel: string; queued?: boolean; response?: unknown }> {
    return this.request<{ ok: boolean; channel: string; queued?: boolean; response?: unknown }>(
      "/api/im/push-text",
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  pushImAsk(
    body: ImPushAskPayload
  ): Promise<{ ok: boolean; channel: string; queued?: boolean; response?: unknown }> {
    return this.request<{ ok: boolean; channel: string; queued?: boolean; response?: unknown }>(
      "/api/im/push-ask",
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  // --- Phase 2: Multi-Agent Collaboration & DAG ---

  listCollabTemplates(): Promise<{ at: number; templates: ModeTemplate[] }> {
    return this.request<{ at: number; templates: ModeTemplate[] }>("/api/collab/templates");
  }

  listCollabRuns(): Promise<{ at: number; runs: RunSnapshot[] }> {
    return this.request<{ at: number; runs: RunSnapshot[] }>("/api/collab/runs");
  }

  createCollabRun(body: CreateCollabRunPayload): Promise<{ ok: boolean; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; snapshot: RunSnapshot }>("/api/collab/runs", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  addCollabTask(
    runId: string,
    body: CreateCollabTaskPayload
  ): Promise<{ ok: boolean; task: CollabTask; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; task: CollabTask; snapshot: RunSnapshot }>(
      `/api/collab/runs/${encodeURIComponent(runId)}/tasks`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  startCollabRun(id: string): Promise<{ ok: boolean; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; snapshot: RunSnapshot }>(
      `/api/collab/runs/${encodeURIComponent(id)}/start`,
      { method: "POST" }
    );
  }

  pauseCollabRun(id: string): Promise<{ ok: boolean; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; snapshot: RunSnapshot }>(
      `/api/collab/runs/${encodeURIComponent(id)}/pause`,
      { method: "POST" }
    );
  }

  cancelCollabRun(id: string): Promise<{ ok: boolean; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; snapshot: RunSnapshot }>(
      `/api/collab/runs/${encodeURIComponent(id)}/cancel`,
      { method: "POST" }
    );
  }

  dispatchCollabRun(
    runId: string,
    body: DispatchCollabPayload = {}
  ): Promise<{ ok: boolean; dispatched: unknown; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; dispatched: unknown; snapshot: RunSnapshot }>(
      `/api/collab/runs/${encodeURIComponent(runId)}/dispatch`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  completeCollabTask(
    taskId: string,
    artifactSummary?: string
  ): Promise<{ ok: boolean; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; snapshot: RunSnapshot }>(
      `/api/collab/tasks/${encodeURIComponent(taskId)}/complete`,
      {
        method: "POST",
        body: JSON.stringify(artifactSummary !== undefined ? { artifactSummary } : {}),
      }
    );
  }

  failCollabTask(taskId: string, reason?: string): Promise<{ ok: boolean; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; snapshot: RunSnapshot }>(
      `/api/collab/tasks/${encodeURIComponent(taskId)}/fail`,
      {
        method: "POST",
        body: JSON.stringify(reason !== undefined ? { reason } : {}),
      }
    );
  }

  retryCollabTask(
    taskId: string,
    body?: { model?: string; runtimeId?: string; providerId?: string; autoRun?: boolean }
  ): Promise<{ ok: boolean; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; snapshot: RunSnapshot }>(
      `/api/collab/tasks/${encodeURIComponent(taskId)}/retry`,
      {
        method: "POST",
        ...(body ? { body: JSON.stringify(body) } : {}),
      }
    );
  }

  postCollabMessage(
    runId: string,
    body: PostCollabMessagePayload
  ): Promise<{ ok: boolean; message: CollabMessage; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; message: CollabMessage; snapshot: RunSnapshot }>(
      `/api/collab/runs/${encodeURIComponent(runId)}/messages`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  openCollabGate(
    runId: string,
    body: OpenCollabGatePayload
  ): Promise<{ ok: boolean; gate: DecisionGate; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; gate: DecisionGate; snapshot: RunSnapshot }>(
      `/api/collab/runs/${encodeURIComponent(runId)}/gates`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  decideCollabGate(
    gateId: string,
    body: DecideCollabGatePayload
  ): Promise<{ ok: boolean; gate: DecisionGate; snapshot: RunSnapshot }> {
    return this.request<{ ok: boolean; gate: DecisionGate; snapshot: RunSnapshot }>(
      `/api/collab/gates/${encodeURIComponent(gateId)}/decide`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  // --- Phase 3: Bots & Automations ---

  listBots(): Promise<{ at: number; bots: BotProfile[] }> {
    return this.request<{ at: number; bots: BotProfile[] }>("/api/bots");
  }

  upsertBot(body: UpsertBotPayload): Promise<{ ok: boolean; bot: BotProfile }> {
    return this.request<{ ok: boolean; bot: BotProfile }>("/api/bots", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  deleteBot(id: string): Promise<{ ok: boolean; deleted: boolean }> {
    return this.request<{ ok: boolean; deleted: boolean }>(
      `/api/bots/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  getBotHistory(id: string): Promise<{ at: number; entries: MemoryRevision[] }> {
    return this.request<{ at: number; entries: MemoryRevision[] }>(
      `/api/bots/${encodeURIComponent(id)}/history`
    );
  }

  listBotMessages(id: string): Promise<{ at: number; messages: BotChatMessageRecord[] }> {
    return this.request<{ at: number; messages: BotChatMessageRecord[] }>(
      `/api/bots/${encodeURIComponent(id)}/messages`
    );
  }

  clearBotMessages(id: string): Promise<{ ok: boolean; cleared: number }> {
    return this.request<{ ok: boolean; cleared: number }>(
      `/api/bots/${encodeURIComponent(id)}/messages`,
      { method: "DELETE" }
    );
  }

  sendBotDm(
    id: string,
    body: BotChatSendPayload
  ): Promise<{ ok: boolean; userTurn: BotChatMessageRecord; replyMessageId: string }> {
    return this.request<{ ok: boolean; userTurn: BotChatMessageRecord; replyMessageId: string }>(
      `/api/bots/${encodeURIComponent(id)}/chat`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  appendBotMemory(id: string, note: string): Promise<{ ok: boolean; bot: BotProfile }> {
    return this.request<{ ok: boolean; bot: BotProfile }>(
      `/api/bots/${encodeURIComponent(id)}/memory/append`,
      {
        method: "POST",
        body: JSON.stringify({ note }),
      }
    );
  }

  listBotGroups(): Promise<{ at: number; groups: BotGroupRecord[] }> {
    return this.request<{ at: number; groups: BotGroupRecord[] }>("/api/bots/groups");
  }

  upsertBotGroup(body: UpsertBotGroupPayload): Promise<{ ok: boolean; group: BotGroupRecord }> {
    return this.request<{ ok: boolean; group: BotGroupRecord }>("/api/bots/groups", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  deleteBotGroup(id: string): Promise<{ ok: boolean; deleted: boolean }> {
    return this.request<{ ok: boolean; deleted: boolean }>(
      `/api/bots/groups/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  listBotGroupMessages(
    id: string,
    threadId?: string | null
  ): Promise<{ at: number; messages: BotChatMessageRecord[] }> {
    const qs = threadId ? `?threadId=${encodeURIComponent(threadId)}` : "";
    return this.request<{ at: number; messages: BotChatMessageRecord[] }>(
      `/api/bots/groups/${encodeURIComponent(id)}/messages${qs}`
    );
  }

  clearBotGroupMessages(id: string): Promise<{ ok: boolean; cleared: number }> {
    return this.request<{ ok: boolean; cleared: number }>(
      `/api/bots/groups/${encodeURIComponent(id)}/messages`,
      { method: "DELETE" }
    );
  }

  sendBotGroupMessage(
    id: string,
    textOrBody: string | BotChatSendPayload
  ): Promise<{ ok: boolean; userTurn: BotChatMessageRecord; responders: string[] }> {
    const payload: BotChatSendPayload =
      typeof textOrBody === "string" ? { text: textOrBody } : textOrBody;
    return this.request<{ ok: boolean; userTurn: BotChatMessageRecord; responders: string[] }>(
      `/api/bots/groups/${encodeURIComponent(id)}/chat`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    );
  }

  steerBotGroup(
    groupId: string,
    text: string,
    threadId?: string | null
  ): Promise<{ ok: boolean; groupId: string; delivered: boolean }> {
    return this.request<{ ok: boolean; groupId: string; delivered: boolean }>(
      `/api/bots/groups/${encodeURIComponent(groupId)}/steer`,
      {
        method: "POST",
        body: JSON.stringify({ text, threadId: threadId || undefined }),
      }
    );
  }

  cancelBotGroup(groupId: string): Promise<{ ok: boolean; groupId: string; cancelled: boolean }> {
    return this.request<{ ok: boolean; groupId: string; cancelled: boolean }>(
      `/api/bots/groups/${encodeURIComponent(groupId)}/cancel`,
      { method: "POST" }
    );
  }

  steerKernelSession(
    sessionId: string,
    text: string,
    sourceId?: string
  ): Promise<KernelInboxEnqueueResponse> {
    return this.request<KernelInboxEnqueueResponse>(
      `/api/kernel/sessions/${encodeURIComponent(sessionId)}/steer`,
      {
        method: "POST",
        body: JSON.stringify({ text, sourceId: sourceId || undefined }),
      }
    );
  }

  cancelKernelSession(
    sessionId: string
  ): Promise<{ ok: boolean; sessionId: string; cancelled: boolean }> {
    return this.request<{ ok: boolean; sessionId: string; cancelled: boolean }>(
      `/api/kernel/sessions/${encodeURIComponent(sessionId)}/cancel`,
      { method: "POST" }
    );
  }

  listKernelInbox(sessionId: string): Promise<KernelInboxListResponse> {
    return this.request<KernelInboxListResponse>(
      `/api/kernel/sessions/${encodeURIComponent(sessionId)}/inbox`
    );
  }

  enqueueKernelInbox(
    sessionId: string,
    body: KernelInboxEnqueuePayload
  ): Promise<KernelInboxEnqueueResponse> {
    return this.request<KernelInboxEnqueueResponse>(
      `/api/kernel/sessions/${encodeURIComponent(sessionId)}/inbox`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  listKernelAttention(
    query: KernelAttentionListQuery = {}
  ): Promise<KernelAttentionListResponse> {
    const params = new URLSearchParams();
    if (query.sessionId) params.set("sessionId", query.sessionId);
    if (query.includeSettled) params.set("includeSettled", "true");
    if (query.afterUpdatedAt !== undefined) {
      params.set("afterUpdatedAt", String(query.afterUpdatedAt));
    }
    const qs = params.toString();
    return this.request<KernelAttentionListResponse>(
      `/api/kernel/attention${qs ? `?${qs}` : ""}`
    );
  }

  recordKernelAttention(
    body: KernelAttentionRecordPayload
  ): Promise<KernelAttentionRecordResponse> {
    return this.request<KernelAttentionRecordResponse>("/api/kernel/attention", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  getKernelAttention(id: string): Promise<KernelAttentionEntryResponse> {
    return this.request<KernelAttentionEntryResponse>(
      `/api/kernel/attention/${encodeURIComponent(id)}`
    );
  }

  ackKernelAttention(
    id: string,
    expectedRevision?: number
  ): Promise<KernelAttentionEntryResponse> {
    const payload: KernelAttentionRevisionPayload =
      expectedRevision !== undefined ? { expectedRevision } : {};
    return this.request<KernelAttentionEntryResponse>(
      `/api/kernel/attention/${encodeURIComponent(id)}/ack`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    );
  }

  resolveKernelAttention(
    id: string,
    body: KernelAttentionResolvePayload = {}
  ): Promise<KernelAttentionEntryResponse> {
    return this.request<KernelAttentionEntryResponse>(
      `/api/kernel/attention/${encodeURIComponent(id)}/resolve`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  dismissKernelAttention(
    id: string,
    expectedRevision?: number
  ): Promise<KernelAttentionEntryResponse> {
    const payload: KernelAttentionRevisionPayload =
      expectedRevision !== undefined ? { expectedRevision } : {};
    return this.request<KernelAttentionEntryResponse>(
      `/api/kernel/attention/${encodeURIComponent(id)}/dismiss`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    );
  }

  // --- MVP-2: Group Threads, Worktrees & Turn Dispatch Ledger ---

  listGroupThreads(groupId: string): Promise<{ at: number; threads: GroupThreadRecord[] }> {
    return this.request<{ at: number; threads: GroupThreadRecord[] }>(
      `/api/bots/groups/${encodeURIComponent(groupId)}/threads`
    );
  }

  createGroupThread(
    groupId: string,
    title: string
  ): Promise<{ ok: boolean; thread: GroupThreadRecord }> {
    return this.request<{ ok: boolean; thread: GroupThreadRecord }>(
      `/api/bots/groups/${encodeURIComponent(groupId)}/threads`,
      {
        method: "POST",
        body: JSON.stringify({ title }),
      }
    );
  }

  forkBotThread(
    threadId: string,
    body: ForkBotThreadPayload = {}
  ): Promise<{ ok: boolean; thread: GroupThreadRecord; copiedMessages: number }> {
    return this.request<{ ok: boolean; thread: GroupThreadRecord; copiedMessages: number }>(
      `/api/bots/threads/${encodeURIComponent(threadId)}/fork`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  deleteBotThread(threadId: string): Promise<{ ok: boolean; deleted: boolean }> {
    return this.request<{ ok: boolean; deleted: boolean }>(
      `/api/bots/threads/${encodeURIComponent(threadId)}`,
      { method: "DELETE" }
    );
  }

  listGroupDispatches(groupId: string): Promise<{ at: number; dispatches: TurnDispatchRecord[] }> {
    return this.request<{ at: number; dispatches: TurnDispatchRecord[] }>(
      `/api/bots/groups/${encodeURIComponent(groupId)}/dispatches`
    );
  }

  listThreadWorktrees(
    threadId: string
  ): Promise<{ at: number; worktrees: BotThreadWorktreeRecord[] }> {
    return this.request<{ at: number; worktrees: BotThreadWorktreeRecord[] }>(
      `/api/bots/threads/${encodeURIComponent(threadId)}/worktrees`
    );
  }

  upsertThreadWorktree(
    threadId: string,
    body: UpsertThreadWorktreePayload
  ): Promise<{ ok: boolean; worktree: BotThreadWorktreeRecord }> {
    return this.request<{ ok: boolean; worktree: BotThreadWorktreeRecord }>(
      `/api/bots/threads/${encodeURIComponent(threadId)}/worktrees`,
      {
        method: "POST",
        body: JSON.stringify(body),
      }
    );
  }

  dispatchBotAction(body: BotDispatchPayload): Promise<{
    ok: boolean;
    targetKind: string;
    refId: string;
    session?: UnifiedSession;
    snapshot?: RunSnapshot;
    turnId?: string | null;
  }> {
    return this.request<{
      ok: boolean;
      targetKind: string;
      refId: string;
      session?: UnifiedSession;
      snapshot?: RunSnapshot;
      turnId?: string | null;
    }>("/api/bots/dispatch", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  listAutomations(): Promise<{
    at: number;
    rules: AutomationRule[];
    runs: AutomationRunLog[];
  }> {
    return this.request<{ at: number; rules: AutomationRule[]; runs: AutomationRunLog[] }>(
      "/api/automations"
    );
  }

  createAutomation(body: CreateAutomationPayload): Promise<{ ok: boolean; rule: AutomationRule }> {
    return this.request<{ ok: boolean; rule: AutomationRule }>("/api/automations", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  runAutomationNow(id: string): Promise<{ ok: boolean; run: AutomationRunLog }> {
    return this.request<{ ok: boolean; run: AutomationRunLog }>(
      `/api/automations/${encodeURIComponent(id)}/run`,
      { method: "POST" }
    );
  }

  deleteAutomation(id: string): Promise<{ ok: boolean; deleted: boolean }> {
    return this.request<{ ok: boolean; deleted: boolean }>(
      `/api/automations/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  // --- Phase 4: Mesh Outbox ---

  listMeshOutbox(): Promise<{ at: number; items: OutboxEntry[] }> {
    return this.request<{ at: number; items: OutboxEntry[] }>("/api/mesh/outbox");
  }

  deleteMeshOutboxItem(id: string): Promise<{ ok: boolean; removed: boolean }> {
    return this.request<{ ok: boolean; removed: boolean }>(
      `/api/mesh/outbox/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  // --- Phase 5: Skills, Zero-Secret MCP & Plugin AuditLog ---

  listSkills(): Promise<{ at: number; skills: SkillEntry[]; targetDirs: string[] }> {
    return this.request<{ at: number; skills: SkillEntry[]; targetDirs: string[] }>("/api/skills");
  }

  syncSkill(skillId: string, targetDirs: string[]): Promise<{ ok: boolean; synced?: string[] }> {
    return this.request<{ ok: boolean; synced?: string[] }>("/api/skills/sync", {
      method: "POST",
      body: JSON.stringify({ skillId, targetDirs }),
    });
  }

  listMcpServers(): Promise<{ at: number; servers: McpServerEntry[] }> {
    return this.request<{ at: number; servers: McpServerEntry[] }>("/api/mcp/servers");
  }

  createMcpServer(body: CreateMcpServerPayload): Promise<{
    ok: boolean;
    server: McpServerEntry;
    zeroSecretBridgeCmd?: string;
  }> {
    return this.request<{
      ok: boolean;
      server: McpServerEntry;
      zeroSecretBridgeCmd?: string;
    }>("/api/mcp/servers", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  deleteMcpServer(id: string): Promise<{ ok: boolean; deleted?: boolean }> {
    return this.request<{ ok: boolean; deleted?: boolean }>(
      `/api/mcp/servers/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  listPluginAudit(): Promise<{ at: number; entries: PluginAuditEntry[] }> {
    return this.request<{ at: number; entries: PluginAuditEntry[] }>("/api/plugins/audit");
  }

  getGatewayStatus(): Promise<GatewayStatusPayload> {
    return this.request<GatewayStatusPayload>("/api/gateway/status");
  }

  getGatewayPolicy(): Promise<{ at: number; policy: GatewayPolicy }> {
    return this.request<{ at: number; policy: GatewayPolicy }>("/api/gateway/policy");
  }

  saveGatewayPolicy(
    body: GatewayPolicyUpdatePayload
  ): Promise<{ ok: boolean; policy: GatewayPolicy }> {
    return this.request<{ ok: boolean; policy: GatewayPolicy }>("/api/gateway/policy", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  listGatewayTools(includeBlocked = false): Promise<{
    at: number;
    activeLevel: GatewayPermissionLevel;
    maxLevel: GatewayPermissionLevel;
    count: number;
    tools: GatewayToolDescriptor[];
  }> {
    const qs = includeBlocked ? "?includeBlocked=true" : "";
    return this.request<{
      at: number;
      activeLevel: GatewayPermissionLevel;
      maxLevel: GatewayPermissionLevel;
      count: number;
      tools: GatewayToolDescriptor[];
    }>(`/api/gateway/tools${qs}`);
  }

  callGatewayTool(body: GatewayToolCallPayload): Promise<GatewayToolCallOutcome> {
    return this.request<GatewayToolCallOutcome>("/api/gateway/call", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  listGatewayInvocations(
    sessionId?: string,
    limit = 50
  ): Promise<{ at: number; invocations: GatewayToolInvocationRecord[] }> {
    const params = new URLSearchParams();
    if (sessionId) params.set("sessionId", sessionId);
    if (limit) params.set("limit", String(limit));
    const qs = params.toString();
    return this.request<{ at: number; invocations: GatewayToolInvocationRecord[] }>(
      `/api/gateway/invocations${qs ? `?${qs}` : ""}`
    );
  }

  getGatewayInvocation(id: string): Promise<{ ok: boolean; invocation: GatewayToolInvocationRecord }> {
    return this.request<{ ok: boolean; invocation: GatewayToolInvocationRecord }>(
      `/api/gateway/invocations/${encodeURIComponent(id)}`
    );
  }

  listGatewaySkills(): Promise<GatewaySkillsListPayload> {
    return this.request<GatewaySkillsListPayload>("/api/gateway/skills");
  }

  getGatewaySkill(id: string): Promise<{ ok: boolean; skill: MapleGatewaySkillDocument }> {
    return this.request<{ ok: boolean; skill: MapleGatewaySkillDocument }>(
      `/api/gateway/skills/${encodeURIComponent(id)}`
    );
  }

  installGatewaySkills(
    body?: GatewaySkillsInstallPayload
  ): Promise<GatewaySkillsInstallResponse> {
    return this.request<GatewaySkillsInstallResponse>("/api/gateway/skills/install", {
      method: "POST",
      body: JSON.stringify(body ?? {}),
    });
  }

  // --- MVP-3: External Scoped MCP Gateway Clients ---

  listGatewayClients(): Promise<{ at: number; count: number; clients: GatewayClientRecord[] }> {
    return this.request<{ at: number; count: number; clients: GatewayClientRecord[] }>(
      "/api/gateway/clients"
    );
  }

  createGatewayClient(body: CreateGatewayClientPayload): Promise<GatewayClientTokenResponse> {
    return this.request<GatewayClientTokenResponse>("/api/gateway/clients", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  updateGatewayClient(
    id: string,
    body: UpdateGatewayClientPayload
  ): Promise<{ ok: boolean; client: GatewayClientRecord }> {
    return this.request<{ ok: boolean; client: GatewayClientRecord }>(
      `/api/gateway/clients/${encodeURIComponent(id)}`,
      {
        method: "PATCH",
        body: JSON.stringify(body),
      }
    );
  }

  rotateGatewayClientToken(id: string): Promise<GatewayClientTokenResponse> {
    return this.request<GatewayClientTokenResponse>(
      `/api/gateway/clients/${encodeURIComponent(id)}/rotate`,
      { method: "POST" }
    );
  }

  deleteGatewayClient(id: string): Promise<{ ok: boolean; deleted: boolean; clientId: string }> {
    return this.request<{ ok: boolean; deleted: boolean; clientId: string }>(
      `/api/gateway/clients/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  // --- Stage 3: MCP Federation, SEP-1865 UI Apps, Memloom L0-L3, Compat Bridge ---

  discoverFederatedMcp(): Promise<FederationDiscoverPayload> {
    return this.request<FederationDiscoverPayload>("/api/ecosystem/federation/discover");
  }

  mountFederatedMcp(
    serverId: string,
    prefix?: string
  ): Promise<{ ok: boolean; mounted: MountedServerSummary }> {
    return this.request<{ ok: boolean; mounted: MountedServerSummary }>(
      "/api/ecosystem/federation/mount",
      {
        method: "POST",
        body: JSON.stringify({ serverId, prefix: prefix || undefined }),
      }
    );
  }

  unmountFederatedMcp(
    serverId: string
  ): Promise<{ ok: boolean; removed: boolean; serverId: string }> {
    return this.request<{ ok: boolean; removed: boolean; serverId: string }>(
      "/api/ecosystem/federation/unmount",
      {
        method: "POST",
        body: JSON.stringify({ serverId }),
      }
    );
  }

  callFederatedTool(
    toolName: string,
    argumentsObj: Record<string, unknown>
  ): Promise<{ ok: boolean; result: unknown }> {
    return this.request<{ ok: boolean; result: unknown }>("/api/ecosystem/federation/call", {
      method: "POST",
      body: JSON.stringify({ toolName, arguments: argumentsObj }),
    });
  }

  listUiApps(): Promise<{ at: number; count: number; apps: FederatedUiResource[] }> {
    return this.request<{ at: number; count: number; apps: FederatedUiResource[] }>(
      "/api/ecosystem/ui-apps"
    );
  }

  readUiApp(
    uri: string
  ): Promise<{ ok: boolean; uri: string; mimeType: string; html: string }> {
    return this.request<{ ok: boolean; uri: string; mimeType: string; html: string }>(
      `/api/ecosystem/ui-apps/read?uri=${encodeURIComponent(uri)}`
    );
  }

  getMemloomStatus(
    workspace?: string
  ): Promise<{ at: number; memloom: MemloomStatusReport }> {
    const q = workspace ? `?workspace=${encodeURIComponent(workspace)}` : "";
    return this.request<{ at: number; memloom: MemloomStatusReport }>(
      `/api/ecosystem/memloom/status${q}`
    );
  }

  recallMemloom(
    query: string,
    limit = 12
  ): Promise<{ at: number; count: number; items: MemloomItemView[] }> {
    return this.request<{ at: number; count: number; items: MemloomItemView[] }>(
      `/api/ecosystem/memloom/recall?q=${encodeURIComponent(query)}&limit=${limit}`
    );
  }

  rememberMemloom(body: {
    content: string;
    target?: string;
    importance?: string;
    pinned?: boolean;
  }): Promise<{ ok: boolean; entry: unknown }> {
    return this.request<{ ok: boolean; entry: unknown }>("/api/ecosystem/memloom/remember", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  inspectEsmPlugin(
    pathStr: string
  ): Promise<{ ok: boolean; inspection: EsmPluginInspection }> {
    return this.request<{ ok: boolean; inspection: EsmPluginInspection }>(
      "/api/ecosystem/compat/esm/inspect",
      {
        method: "POST",
        body: JSON.stringify({ path: pathStr }),
      }
    );
  }

  probeDshAgentPack(
    repoPath?: string
  ): Promise<{ at: number; dshAgentPack: DshAgentPackStatus }> {
    const q = repoPath ? `?repoPath=${encodeURIComponent(repoPath)}` : "";
    return this.request<{ at: number; dshAgentPack: DshAgentPackStatus }>(
      `/api/ecosystem/compat/dsh-agent-pack${q}`
    );
  }

  listExternalManifests(): Promise<{
    at: number;
    count: number;
    manifests: ExternalManifestInfo[];
  }> {
    return this.request<{
      at: number;
      count: number;
      manifests: ExternalManifestInfo[];
    }>("/api/ecosystem/compat/manifests");
  }

  loadExternalManifest(
    pathStr: string
  ): Promise<{ ok: boolean; manifest: ExternalManifestInfo }> {
    return this.request<{ ok: boolean; manifest: ExternalManifestInfo }>(
      "/api/ecosystem/compat/manifests",
      {
        method: "POST",
        body: JSON.stringify({ path: pathStr }),
      }
    );
  }

  // --- Stage 4: Freefall Safe Computer-Use & Pet Semantic/Quota Linkage ---

  getComputerUseStatus(): Promise<{ at: number; computerUse: ComputerUseStatus }> {
    return this.request<{ at: number; computerUse: ComputerUseStatus }>(
      "/api/computer-use/status"
    );
  }

  setComputerUseMode(
    mode: ComputerUseMode
  ): Promise<{ ok: boolean; computerUse: ComputerUseStatus }> {
    return this.request<{ ok: boolean; computerUse: ComputerUseStatus }>(
      "/api/computer-use/mode",
      {
        method: "POST",
        body: JSON.stringify({ mode }),
      }
    );
  }

  listComputerUseWindows(
    query?: string,
    includeMinimized = false,
    limit = 40
  ): Promise<{ at: number; count: number; windows: DesktopWindowInfo[] }> {
    const qs = new URLSearchParams();
    if (query?.trim()) qs.set("query", query.trim());
    if (includeMinimized) qs.set("includeMinimized", "true");
    qs.set("limit", String(limit));
    return this.request<{ at: number; count: number; windows: DesktopWindowInfo[] }>(
      `/api/computer-use/windows?${qs.toString()}`
    );
  }

  runComputerUseCommand(body: {
    command?: string;
    action?: Record<string, unknown>;
    mode?: ComputerUseMode;
    targetHwnd?: number;
    targetPid?: number;
    actorId?: string;
  }): Promise<{
    ok: boolean;
    entry: ComputerUseAuditEntry;
    computerUse: ComputerUseStatus;
  }> {
    return this.request("/api/computer-use/command", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  triggerComputerUseEmergencyStop(
    reason?: string
  ): Promise<{ ok: boolean; computerUse: ComputerUseStatus }> {
    return this.request<{ ok: boolean; computerUse: ComputerUseStatus }>(
      "/api/computer-use/emergency-stop",
      {
        method: "POST",
        body: JSON.stringify({ reason }),
      }
    );
  }

  resetComputerUseEmergencyStop(): Promise<{ ok: boolean; computerUse: ComputerUseStatus }> {
    return this.request<{ ok: boolean; computerUse: ComputerUseStatus }>(
      "/api/computer-use/reset",
      { method: "POST" }
    );
  }

  announcePetToolActivity(body: {
    petId?: string;
    toolName: string;
    detail?: string;
    ttsDurationMs?: number;
  }): Promise<{ ok: boolean; bubble: string; stage: PetStageState }> {
    return this.request("/api/pets/tool-activity", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  updatePetQuotaMood(body: {
    remainingPct?: number | null;
    announce?: boolean;
  }): Promise<{
    ok: boolean;
    tier?: number | null;
    code?: string | null;
    label?: string | null;
    stage: PetStageState;
  }> {
    return this.request("/api/pets/quota-mood", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  listFilesTree(
    root: string,
    limit = 300
  ): Promise<{ ok: boolean; at: number; root: string; count: number; entries: FileTreeEntry[] }> {
    return this.request<{
      ok: boolean;
      at: number;
      root: string;
      count: number;
      entries: FileTreeEntry[];
    }>(`/api/files/tree?root=${encodeURIComponent(root)}&limit=${limit}`);
  }

  previewFile(
    root: string,
    path: string
  ): Promise<{ ok: boolean; at: number; preview: FilePreviewPayload }> {
    return this.request<{ ok: boolean; at: number; preview: FilePreviewPayload }>(
      `/api/files/preview?root=${encodeURIComponent(root)}&path=${encodeURIComponent(path)}`
    );
  }

  listWorkflowTemplates(includeScalePresets = false): Promise<{
    at: number;
    count: number;
    workflows: CoreWorkflowDefinition[];
    scaleAdapter: ScaleAdapterStatus;
    scalePresets?: unknown;
  }> {
    const qs = includeScalePresets ? "?includeScalePresets=true" : "";
    return this.request(`/api/workflows/templates${qs}`);
  }

  launchWorkflow(body: LaunchWorkflowPayload): Promise<{
    ok: boolean;
    workflow: CoreWorkflowDefinition;
    snapshot: RunSnapshot;
    evidence: WorkflowEvidenceRecord;
    scaleGateSummary?: unknown;
  }> {
    return this.request("/api/workflows/launch", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  inspectScaleGates(
    dir: string,
    profile?: string
  ): Promise<{ ok: boolean; at: number; report: Record<string, unknown> }> {
    const params = new URLSearchParams({ dir });
    if (profile) params.set("profile", profile);
    return this.request(`/api/workflows/scale/gates?${params.toString()}`);
  }

  runScalePreflight(body: {
    projectDir: string;
    preflightProfile?: string;
    runId?: string;
    workflowId?: string;
  }): Promise<{
    ok: boolean;
    passed: boolean;
    result: Record<string, unknown>;
    evidence: WorkflowEvidenceRecord;
  }> {
    return this.request("/api/workflows/scale/preflight", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  listWorkflowEvidence(params?: {
    runId?: string;
    dir?: string;
    limit?: number;
  }): Promise<{ at: number; count: number; evidence: WorkflowEvidenceRecord[] }> {
    const qs = new URLSearchParams();
    if (params?.runId) qs.set("runId", params.runId);
    if (params?.dir) qs.set("dir", params.dir);
    if (params?.limit) qs.set("limit", String(params.limit));
    const suffix = qs.toString() ? `?${qs.toString()}` : "";
    return this.request(`/api/workflows/evidence${suffix}`);
  }

  recordWorkflowEvidence(
    body: RecordWorkflowEvidencePayload
  ): Promise<{ ok: boolean; evidence: WorkflowEvidenceRecord }> {
    return this.request("/api/workflows/evidence", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  listWorkflowRuns(
    limit = 50
  ): Promise<{ at: number; count: number; runs: WorkflowRunRecord[] }> {
    return this.request(`/api/workflows/runs?limit=${encodeURIComponent(String(limit))}`);
  }

  getWorkflowRun(runId: string): Promise<WorkflowRunDetailResponse> {
    return this.request(`/api/workflows/runs/${encodeURIComponent(runId)}`);
  }

  verifyWorkflowRunGates(runId: string): Promise<{
    ok: boolean;
    at: number;
    run: WorkflowRunRecord;
    verification: WorkflowGateVerification;
  }> {
    return this.request(`/api/workflows/runs/${encodeURIComponent(runId)}/verify-gates`, {
      method: "POST",
    });
  }

  async advanceWorkflowRun(
    runId: string,
    body: AdvanceWorkflowRunPayload = { targetStatus: "completed" }
  ): Promise<AdvanceWorkflowRunOutcome> {
    const res = await fetch(
      `${this.baseUrl}/api/workflows/runs/${encodeURIComponent(runId)}/advance`,
      {
        method: "POST",
        headers: {
          Authorization: `Bearer ${this.token}`,
          "Content-Type": "application/json",
        },
        body: JSON.stringify(body),
      }
    );
    const text = await res.text();
    let parsed: Record<string, unknown> = {};
    try {
      parsed = text ? (JSON.parse(text) as Record<string, unknown>) : {};
    } catch {
      parsed = { error: text };
    }
    if (res.status === 412) {
      return {
        ok: false,
        blocked: true,
        code: typeof parsed.code === "string" ? parsed.code : "EVIDENCE_GATE_BLOCKED",
        error: typeof parsed.error === "string" ? parsed.error : "Evidence gate blocked",
        verification: parsed.verification as WorkflowGateVerification | undefined,
      };
    }
    if (!res.ok) {
      throw new Error(
        (typeof parsed.error === "string" && parsed.error) ||
          (typeof parsed.code === "string" && parsed.code) ||
          `HTTP ${res.status}`
      );
    }
    return {
      ok: true,
      blocked: false,
      run: parsed.run as WorkflowRunRecord | undefined,
      verification: parsed.verification as WorkflowGateVerification | undefined,
      acceptanceEvidence: (parsed.acceptanceEvidence as WorkflowEvidenceRecord | null) ?? null,
    };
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
