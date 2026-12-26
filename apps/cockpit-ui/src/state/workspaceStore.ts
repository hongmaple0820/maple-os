import { useCallback, useEffect, useState } from "react";

export type DomainId =
  | "workspace"
  | "workflows"
  | "devices"
  | "ecosystem"
  | "usage"
  | "settings";

export type EcosystemSubTab = "runtimes" | "gateway" | "im" | "pets" | "plugins";

export type WorkspaceTarget =
  | { kind: "session"; sessionId: string; projectId?: string | null }
  | { kind: "group"; groupId: string; threadId?: string | null; projectId?: string | null }
  | { kind: "dm"; botId: string }
  | { kind: "project"; projectId: string }
  | { kind: "empty" };

export type StageMode = "chat" | "pty" | "files" | "workbench" | "tools";

export interface WorkspaceUiState {
  domain: DomainId;
  ecosystemSub: EcosystemSubTab;
  hostFilter: "all" | string;
  target: WorkspaceTarget;
  stageMode: StageMode;
  railWidthPx: number;
  railCollapsed: boolean;
  inspectorOpen: boolean;
  highlightedAskId: string | null;
}

const STORAGE_KEY = "mapleos.workspace.ui.v1";

const DEFAULT_STATE: WorkspaceUiState = {
  domain: "workspace",
  ecosystemSub: "runtimes",
  hostFilter: "all",
  target: { kind: "empty" },
  stageMode: "chat",
  railWidthPx: 268,
  railCollapsed: false,
  inspectorOpen: false,
  highlightedAskId: null,
};

function isValidDomain(v: unknown): v is DomainId {
  return (
    v === "workspace" ||
    v === "workflows" ||
    v === "devices" ||
    v === "ecosystem" ||
    v === "usage" ||
    v === "settings"
  );
}

function isValidStageMode(v: unknown): v is StageMode {
  return (
    v === "chat" ||
    v === "pty" ||
    v === "files" ||
    v === "workbench" ||
    v === "tools"
  );
}

function isValidEcosystemSub(v: unknown): v is EcosystemSubTab {
  return (
    v === "runtimes" ||
    v === "gateway" ||
    v === "im" ||
    v === "pets" ||
    v === "plugins"
  );
}

function parseTarget(raw: unknown): WorkspaceTarget {
  if (!raw || typeof raw !== "object") return { kind: "empty" };
  const obj = raw as Record<string, unknown>;
  if (obj.kind === "session" && typeof obj.sessionId === "string" && obj.sessionId) {
    return {
      kind: "session",
      sessionId: obj.sessionId,
      projectId: typeof obj.projectId === "string" ? obj.projectId : null,
    };
  }
  if (obj.kind === "group" && typeof obj.groupId === "string" && obj.groupId) {
    return {
      kind: "group",
      groupId: obj.groupId,
      threadId: typeof obj.threadId === "string" ? obj.threadId : null,
      projectId: typeof obj.projectId === "string" ? obj.projectId : null,
    };
  }
  if (obj.kind === "dm" && typeof obj.botId === "string" && obj.botId) {
    return { kind: "dm", botId: obj.botId };
  }
  if (obj.kind === "project" && typeof obj.projectId === "string" && obj.projectId) {
    return { kind: "project", projectId: obj.projectId };
  }
  return { kind: "empty" };
}

export function loadWorkspaceUiState(): WorkspaceUiState {
  if (typeof window === "undefined") return DEFAULT_STATE;
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_STATE;
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    const railWidthRaw = Number(parsed.railWidthPx);
    return {
      domain: isValidDomain(parsed.domain) ? parsed.domain : DEFAULT_STATE.domain,
      ecosystemSub: isValidEcosystemSub(parsed.ecosystemSub)
        ? parsed.ecosystemSub
        : DEFAULT_STATE.ecosystemSub,
      hostFilter:
        typeof parsed.hostFilter === "string" && parsed.hostFilter.trim()
          ? parsed.hostFilter
          : "all",
      target: parseTarget(parsed.target),
      stageMode: isValidStageMode(parsed.stageMode) ? parsed.stageMode : "chat",
      railWidthPx:
        Number.isFinite(railWidthRaw) && railWidthRaw >= 210 && railWidthRaw <= 400
          ? Math.round(railWidthRaw)
          : DEFAULT_STATE.railWidthPx,
      railCollapsed: Boolean(parsed.railCollapsed),
      inspectorOpen: Boolean(parsed.inspectorOpen),
      highlightedAskId: null,
    };
  } catch {
    return DEFAULT_STATE;
  }
}

export function saveWorkspaceUiState(state: WorkspaceUiState): void {
  if (typeof window === "undefined") return;
  try {
    const toPersist = {
      domain: state.domain,
      ecosystemSub: state.ecosystemSub,
      hostFilter: state.hostFilter,
      target: state.target,
      stageMode: state.stageMode,
      railWidthPx: state.railWidthPx,
      railCollapsed: state.railCollapsed,
      inspectorOpen: state.inspectorOpen,
    };
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(toPersist));
  } catch {
    // ignore quota errors
  }
}

export function useWorkspaceStore() {
  const [state, setState] = useState<WorkspaceUiState>(() => loadWorkspaceUiState());

  useEffect(() => {
    saveWorkspaceUiState(state);
  }, [state]);

  const setDomain = useCallback((domain: DomainId) => {
    setState((prev) => ({ ...prev, domain }));
  }, []);

  const setEcosystemSub = useCallback((ecosystemSub: EcosystemSubTab) => {
    setState((prev) => ({ ...prev, domain: "ecosystem", ecosystemSub }));
  }, []);

  const setHostFilter = useCallback((hostFilter: string) => {
    setState((prev) => ({ ...prev, hostFilter }));
  }, []);

  const selectTarget = useCallback(
    (target: WorkspaceTarget, opts?: { stageMode?: StageMode; askId?: string | null; openInspector?: boolean }) => {
      setState((prev) => ({
        ...prev,
        domain: "workspace",
        target,
        stageMode: opts?.stageMode ?? (target.kind === "session" ? prev.stageMode : "chat"),
        highlightedAskId: opts?.askId ?? null,
        inspectorOpen:
          opts?.openInspector !== undefined
            ? opts.openInspector
            : opts?.askId
              ? true
              : prev.inspectorOpen,
      }));
    },
    []
  );

  const setStageMode = useCallback((stageMode: StageMode) => {
    setState((prev) => ({ ...prev, stageMode }));
  }, []);

  const setRailWidthPx = useCallback((width: number) => {
    const clamped = Math.max(210, Math.min(400, Math.round(width)));
    setState((prev) => ({ ...prev, railWidthPx: clamped }));
  }, []);

  const toggleRailCollapsed = useCallback(() => {
    setState((prev) => ({ ...prev, railCollapsed: !prev.railCollapsed }));
  }, []);

  const setInspectorOpen = useCallback((open: boolean) => {
    setState((prev) => ({ ...prev, inspectorOpen: open }));
  }, []);

  const toggleInspector = useCallback(() => {
    setState((prev) => ({ ...prev, inspectorOpen: !prev.inspectorOpen }));
  }, []);

  const clearHighlightedAsk = useCallback(() => {
    setState((prev) => (prev.highlightedAskId ? { ...prev, highlightedAskId: null } : prev));
  }, []);

  return {
    state,
    setDomain,
    setEcosystemSub,
    setHostFilter,
    selectTarget,
    setStageMode,
    setRailWidthPx,
    toggleRailCollapsed,
    setInspectorOpen,
    toggleInspector,
    clearHighlightedAsk,
  };
}
