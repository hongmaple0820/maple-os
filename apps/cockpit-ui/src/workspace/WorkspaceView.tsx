import React, { useRef, useState } from "react";
import type {
  ApprovalAsk,
  BotGroupRecord,
  BotProfile,
  DecisionAction,
  LlmProviderRecord,
  ProjectRecord,
  RunSnapshot,
} from "../contracts/types";
import type {
  HudSnapshotPayload,
  InstalledRuntimeInfo,
  KernelAttentionEntry,
  ModelCatalogGroup,
  ScannedSessionItem,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import type { Lang } from "../lib/i18n";
import type { BotStreamEvent, SessionStreamEvent } from "../lib/useCockpitData";
import { BotsPage } from "../pages/BotsPage";
import { ProjectsPage } from "../pages/ProjectsPage";
import { SessionsPage } from "../pages/SessionsPage";
import type { StageMode, WorkspaceTarget } from "../state/workspaceStore";
import { EmptyWorkbenchHero } from "./EmptyWorkbenchHero";
import { WorkspaceRail } from "./WorkspaceRail";

interface WorkspaceViewProps {
  client: DeckClient | null;
  lang: Lang;
  snapshot: HudSnapshotPayload | null;
  projects: ProjectRecord[];
  sessions: ScannedSessionItem[];
  bots: BotProfile[];
  botGroups: BotGroupRecord[];
  collabRuns: RunSnapshot[];
  asks: ApprovalAsk[];
  attentionEntries: KernelAttentionEntry[];
  onlinePeersCount: number;
  modelCatalog: ModelCatalogGroup[];
  installedRuntimes: InstalledRuntimeInfo[];
  llmProviders: LlmProviderRecord[];
  target: WorkspaceTarget;
  stageMode: StageMode;
  railWidthPx: number;
  railCollapsed: boolean;
  inspectorOpen: boolean;
  highlightedAskId: string | null;
  onSelectTarget: (
    target: WorkspaceTarget,
    opts?: { stageMode?: StageMode; askId?: string | null; openInspector?: boolean }
  ) => void;
  onChangeStageMode: (mode: StageMode) => void;
  onChangeRailWidth: (width: number) => void;
  onChangeInspectorOpen: (open: boolean) => void;
  onSelectRun: (runId: string) => void;
  onOpenWorkflows: () => void;
  subscribeSessionStream: (listener: (ev: SessionStreamEvent) => void) => () => void;
  subscribeBotStream: (listener: (ev: BotStreamEvent) => void) => () => void;
  onDecideAsk: (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => Promise<void>;
  onAckAttention: (id: string, expectedRevision?: number) => Promise<void>;
  onResolveAttention: (
    id: string,
    resolution?: unknown,
    expectedRevision?: number
  ) => Promise<void>;
  onDismissAttention: (id: string, expectedRevision?: number) => Promise<void>;
  onRefresh: () => Promise<void>;
  onNotice: (msg: string) => void;
}

export const WorkspaceView: React.FC<WorkspaceViewProps> = ({
  client,
  lang,
  snapshot,
  projects,
  sessions,
  bots,
  botGroups,
  collabRuns,
  asks,
  attentionEntries,
  onlinePeersCount,
  modelCatalog,
  installedRuntimes,
  llmProviders,
  target,
  stageMode,
  railWidthPx,
  railCollapsed,
  inspectorOpen,
  highlightedAskId,
  onSelectTarget,
  onChangeStageMode,
  onChangeRailWidth,
  onChangeInspectorOpen,
  onSelectRun,
  onOpenWorkflows,
  subscribeSessionStream,
  subscribeBotStream,
  onDecideAsk,
  onAckAttention,
  onResolveAttention,
  onDismissAttention,
  onRefresh,
  onNotice,
}) => {
  const [newSessionReq, setNewSessionReq] = useState<{
    nonce: number;
    projectPath?: string;
  } | null>(null);
  const [botDrawerReq, setBotDrawerReq] = useState<{
    nonce: number;
    drawer: "new-bot" | "new-group";
  } | null>(null);

  const draggingSplitRef = useRef<{ startX: number; startW: number } | null>(null);

  const startResizeRail = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    (e.currentTarget as HTMLDivElement).setPointerCapture(e.pointerId);
    draggingSplitRef.current = { startX: e.clientX, startW: railWidthPx };
  };

  const moveResizeRail = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = draggingSplitRef.current;
    if (!drag) return;
    onChangeRailWidth(drag.startW + (e.clientX - drag.startX));
  };

  const endResizeRail = () => {
    draggingSplitRef.current = null;
  };

  const handleCreateSession = (projectPath?: string) => {
    setNewSessionReq((prev) => ({
      nonce: (prev?.nonce ?? 0) + 1,
      projectPath,
    }));
    const existing = sessions[0];
    onSelectTarget(
      {
        kind: "session",
        sessionId: existing?.id ?? "__new__",
      },
      { stageMode: "chat" }
    );
  };

  const handleCreateGroup = () => {
    setBotDrawerReq((prev) => ({ nonce: (prev?.nonce ?? 0) + 1, drawer: "new-group" }));
    onSelectTarget({
      kind: "group",
      groupId: botGroups[0]?.id ?? "__new__",
    });
  };

  const handleCreateBot = () => {
    setBotDrawerReq((prev) => ({ nonce: (prev?.nonce ?? 0) + 1, drawer: "new-bot" }));
    onSelectTarget({
      kind: "dm",
      botId: bots[0]?.id ?? "__new__",
    });
  };

  const handleAddProject = () => {
    onSelectTarget({
      kind: "project",
      projectId: projects[0]?.id ?? "__new__",
    });
  };

  return (
    <div className="ws-three-col-shell" data-testid="ws-three-col-shell">
      {!railCollapsed && (
        <>
          <WorkspaceRail
            lang={lang}
            widthPx={railWidthPx}
            projects={projects}
            sessions={sessions}
            bots={bots}
            botGroups={botGroups}
            collabRuns={collabRuns}
            asks={asks}
            attentionEntries={attentionEntries}
            target={target}
            onSelectTarget={onSelectTarget}
            onSelectRun={onSelectRun}
            onCreateSession={handleCreateSession}
            onCreateGroup={handleCreateGroup}
            onCreateBot={handleCreateBot}
            onAddProject={handleAddProject}
            onDecideAsk={onDecideAsk}
            onAckAttention={onAckAttention}
            onResolveAttention={onResolveAttention}
            onDismissAttention={onDismissAttention}
          />
          <div
            className="ws-rail-splitter"
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize workspace sidebar"
            onPointerDown={startResizeRail}
            onPointerMove={moveResizeRail}
            onPointerUp={endResizeRail}
            onPointerCancel={endResizeRail}
          />
        </>
      )}

      <div className="ws-stage-host" data-testid="ws-stage-host">
        {target.kind === "session" && (
          <SessionsPage
            embedded
            client={client}
            lang={lang}
            snapshot={snapshot}
            projects={projects}
            modelCatalog={modelCatalog}
            installedRuntimes={installedRuntimes}
            llmProviders={llmProviders}
            subscribeSessionStream={subscribeSessionStream}
            onDecideAsk={onDecideAsk}
            attentionEntries={attentionEntries}
            onAckAttention={onAckAttention}
            onResolveAttention={onResolveAttention}
            onDismissAttention={onDismissAttention}
            initialSessionId={target.sessionId === "__new__" ? null : target.sessionId}
            externalMode={stageMode}
            onModeChange={onChangeStageMode}
            externalInspectorOpen={inspectorOpen}
            onInspectorOpenChange={onChangeInspectorOpen}
            highlightedAskId={highlightedAskId}
            openNewSessionRequest={newSessionReq}
            onSessionCreated={(sid) =>
              onSelectTarget({ kind: "session", sessionId: sid }, { stageMode: "chat" })
            }
            onRefresh={onRefresh}
            onNotice={onNotice}
          />
        )}

        {(target.kind === "group" || target.kind === "dm") && (
          <BotsPage
            embedded
            forcedRoomMode={target.kind === "group" ? "group" : "dm"}
            openDrawerRequest={botDrawerReq}
            client={client}
            lang={lang}
            projects={projects}
            bots={bots}
            botGroups={botGroups}
            llmProviders={llmProviders}
            modelCatalog={modelCatalog}
            asks={asks}
            subscribeBotStream={subscribeBotStream}
            initialBotId={
              target.kind === "dm" && target.botId !== "__new__" ? target.botId : null
            }
            initialGroupId={
              target.kind === "group" && target.groupId !== "__new__" ? target.groupId : null
            }
            onRefresh={onRefresh}
            onNotice={onNotice}
          />
        )}

        {target.kind === "project" && (
          <div className="ws-project-stage-scroll">
            <ProjectsPage
              client={client}
              lang={lang}
              projects={projects}
              sessions={sessions}
              startFolders={snapshot?.state.startFolders ?? {}}
              initialProjectId={target.projectId === "__new__" ? null : target.projectId}
              onRefreshProjects={onRefresh}
              onNotice={onNotice}
            />
          </div>
        )}

        {target.kind === "empty" && (
          <EmptyWorkbenchHero
            lang={lang}
            projects={projects}
            sessions={sessions}
            botGroups={botGroups}
            asks={asks}
            onlinePeersCount={onlinePeersCount}
            onSelectTarget={(next) => onSelectTarget(next)}
            onCreateSession={() => handleCreateSession()}
            onCreateGroup={handleCreateGroup}
            onAddProject={handleAddProject}
            onOpenWorkflows={onOpenWorkflows}
          />
        )}
      </div>
    </div>
  );
};
