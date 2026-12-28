import React, { useEffect, useRef, useState } from "react";
import type { ApprovalAsk, DecisionAction, SessionTranscriptPayload } from "../contracts/types";
import type {
  KernelAttentionEntry,
  ScannedSessionItem,
  SessionAttachmentRecord,
  SessionLineageInfo,
} from "../lib/apiTypes";
import { fmtClientLabel } from "../lib/format";
import type { Lang } from "../lib/i18n";
import { HudApprovalCard } from "./HudApprovalCard";

export interface SessionInspectorDrawerProps {
  lang: Lang;
  session: ScannedSessionItem;
  transcript: SessionTranscriptPayload | null;
  lineage: SessionLineageInfo | null;
  attachments: SessionAttachmentRecord[];
  sessionAsks: ApprovalAsk[];
  sessionAttention?: KernelAttentionEntry[];
  busyAction: boolean;
  onSelectSession: (id: string) => void;
  onRenameSession: (newTitle: string, worktreePath: string) => Promise<void>;
  onToggleArchive: (archived: boolean) => Promise<void>;
  onForkSession: (title?: string, fromTurnId?: string) => Promise<void>;
  onDeleteSession: () => Promise<void>;
  onUploadAttachmentFile: (file: File) => Promise<void>;
  onDeleteAttachment: (attachmentId: string) => Promise<void>;
  onInjectAttachmentToDraft: (path: string) => void;
  onDecideAsk: (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => Promise<void>;
  onAckAttention?: (id: string, expectedRevision?: number) => Promise<void>;
  onResolveAttention?: (
    id: string,
    resolution?: unknown,
    expectedRevision?: number
  ) => Promise<void>;
  onDismissAttention?: (id: string, expectedRevision?: number) => Promise<void>;
  onClose: () => void;
}

function fmtBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

/**
 * Right-hand Inspector Drawer completing the 3-column Orca-style workspace:
 * - Session Lineage & Lifecycle (Rename, Worktree Bind, Fork, Archive, Delete)
 * - Three-State Pending Approvals
 * - SQLite-persisted Attachments (Base64 upload with .env protection & delete)
 */
export const SessionInspectorDrawer: React.FC<SessionInspectorDrawerProps> = ({
  lang,
  session,
  transcript,
  lineage,
  attachments,
  sessionAsks,
  sessionAttention = [],
  busyAction,
  onSelectSession,
  onRenameSession,
  onToggleArchive,
  onForkSession,
  onDeleteSession,
  onUploadAttachmentFile,
  onDeleteAttachment,
  onInjectAttachmentToDraft,
  onDecideAsk,
  onAckAttention,
  onResolveAttention,
  onDismissAttention,
  onClose,
}) => {
  const zh = lang === "zh";
  const [titleDraft, setTitleDraft] = useState(session.title);
  const [wtDraft, setWtDraft] = useState(session.worktreePath ?? "");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [uploading, setUploading] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    setTitleDraft(session.title);
    setWtDraft(session.worktreePath ?? "");
    setConfirmDelete(false);
  }, [session.id, session.title, session.worktreePath]);

  const isManaged = session.originMode === "managed-deck";
  const archived = Boolean(lineage?.archived);

  const handleFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setUploading(true);
    try {
      await onUploadAttachmentFile(file);
    } finally {
      setUploading(false);
    }
  };

  return (
    <aside className="card session-inspector" aria-label={zh ? "会话检查器" : "Session Inspector"}>
      <div className="inspector-head">
        <div>
          <div className="inspector-title">{zh ? "工作区检查器" : "Workspace Inspector"}</div>
          <div className="muted mono" style={{ fontSize: 10.5 }}>
            {fmtClientLabel(session.client)} · {session.id.slice(0, 14)}
          </div>
        </div>
        <button
          type="button"
          className="md-btn sm"
          onClick={onClose}
          title={zh ? "收起右侧检查器" : "Collapse inspector"}
        >
          ×
        </button>
      </div>

      {/* Section 1: Pending Approvals & Durable Attention Ledger */}
      <div className="inspector-section">
        <div className="inspector-sec-head">
          <span>{zh ? "待审批与注意力台账" : "Approvals & Attention"}</span>
          <span
            className={`md-pill tabular-nums ${
              sessionAsks.length + sessionAttention.length > 0 ? "warn" : ""
            }`}
          >
            {sessionAsks.length + sessionAttention.length}
          </span>
        </div>
        {sessionAsks.length === 0 && sessionAttention.length === 0 ? (
          <div className="muted" style={{ fontSize: 11.5 }}>
            {zh ? "当前会话无阻塞审批或待确认台账。" : "No blocking approvals or attention items."}
          </div>
        ) : (
          <div style={{ display: "grid", gap: 8 }}>
            {sessionAsks.map((ask, idx) => (
              <HudApprovalCard
                key={ask.askId}
                ask={ask}
                index={idx}
                lang={lang}
                compact
                onDecide={onDecideAsk}
              />
            ))}
            {sessionAttention.map((entry) => (
              <div
                key={entry.id}
                className={`attention-ledger-card is-${entry.kind}`}
                data-testid={`inspector-attention-${entry.id}`}
              >
                <div className="attention-ledger-head">
                  <div className="attention-badges">
                    <span
                      className={`md-pill ${
                        entry.kind === "failed"
                          ? "bad"
                          : entry.kind === "completed"
                            ? "ok"
                            : entry.kind === "question"
                              ? "info"
                              : "warn"
                      }`}
                    >
                      {entry.kind}
                    </span>
                    <span className="muted mono" style={{ fontSize: 10 }}>
                      rev #{entry.revision}
                    </span>
                  </div>
                </div>
                <div className="attention-ledger-title">{entry.title}</div>
                {entry.summary && (
                  <div className="attention-ledger-summary">{entry.summary}</div>
                )}
                <div className="attention-ledger-actions">
                  {entry.status === "pending" && onAckAttention && (
                    <button
                      type="button"
                      className="md-btn sm"
                      disabled={busyAction}
                      onClick={() => void onAckAttention(entry.id, entry.revision)}
                    >
                      {zh ? "已阅" : "Ack"}
                    </button>
                  )}
                  {onResolveAttention && (
                    <button
                      type="button"
                      className="md-btn sm primary"
                      disabled={busyAction}
                      onClick={() =>
                        void onResolveAttention(
                          entry.id,
                          entry.kind === "approval"
                            ? { action: "allow-once" }
                            : { action: "resolved" },
                          entry.revision
                        )
                      }
                    >
                      {entry.kind === "approval"
                        ? zh
                          ? "允许"
                          : "Allow"
                        : zh
                          ? "解决"
                          : "Resolve"}
                    </button>
                  )}
                  {onDismissAttention && (
                    <button
                      type="button"
                      className="attention-ghost-btn"
                      disabled={busyAction}
                      onClick={() => void onDismissAttention(entry.id, entry.revision)}
                    >
                      {zh ? "忽略" : "Dismiss"}
                    </button>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Section 2: Lineage & Session Lifecycle */}
      <div className="inspector-section">
        <div className="inspector-sec-head">
          <span>{zh ? "会话谱系与生命周期" : "Lineage & Lifecycle"}</span>
          {archived && <span className="md-pill warn">{zh ? "已归档" : "Archived"}</span>}
        </div>

        {lineage?.parentSessionId && (
          <div className="inspector-lineage-chip">
            <span className="muted">{zh ? "分叉自" : "Forked from"}</span>
            <button
              type="button"
              className="hud-approval-toggle mono"
              onClick={() => onSelectSession(lineage.parentSessionId!)}
            >
              {lineage.parentSessionId}
            </button>
            {lineage.forkFromTurnId && (
              <span className="muted mono" style={{ fontSize: 10 }}>
                @{lineage.forkFromTurnId.slice(0, 12)}
              </span>
            )}
          </div>
        )}

        <label className="md-field">
          <span>{zh ? "会话标题" : "Session Title"}</span>
          <input
            className="input"
            value={titleDraft}
            disabled={!isManaged || busyAction}
            onChange={(e) => setTitleDraft(e.target.value)}
            placeholder={zh ? "输入新标题…" : "Rename session…"}
          />
        </label>

        <label className="md-field">
          <span>{zh ? "隔离 Worktree 路径" : "Isolated Worktree Path"}</span>
          <input
            className="input mono"
            style={{ fontSize: 11 }}
            value={wtDraft}
            disabled={!isManaged || busyAction}
            onChange={(e) => setWtDraft(e.target.value)}
            placeholder={session.projectPath || "E:\\path\\to\\worktree"}
          />
        </label>

        <div className="inspector-btn-grid">
          <button
            type="button"
            className="md-btn sm primary"
            disabled={!isManaged || busyAction || !titleDraft.trim()}
            onClick={() => void onRenameSession(titleDraft.trim(), wtDraft.trim())}
          >
            {zh ? "保存元数据" : "Save Meta"}
          </button>
          <button
            type="button"
            className="md-btn sm"
            disabled={busyAction}
            onClick={() => void onForkSession(`${session.title} (Fork)`)}
          >
            {zh ? "⑂ 分叉会话" : "⑂ Fork"}
          </button>
          <button
            type="button"
            className="md-btn sm"
            disabled={!isManaged || busyAction}
            onClick={() => void onToggleArchive(!archived)}
          >
            {archived ? (zh ? "取消归档" : "Unarchive") : zh ? "归档会话" : "Archive"}
          </button>
          {!confirmDelete ? (
            <button
              type="button"
              className="md-btn sm danger"
              disabled={!isManaged || busyAction}
              onClick={() => setConfirmDelete(true)}
            >
              {zh ? "删除会话" : "Delete"}
            </button>
          ) : (
            <button
              type="button"
              className="md-btn sm danger"
              disabled={busyAction}
              onClick={() => {
                setConfirmDelete(false);
                void onDeleteSession();
              }}
            >
              {zh ? "确认删除?" : "Confirm?"}
            </button>
          )}
        </div>

        {!isManaged && (
          <div className="muted" style={{ fontSize: 10.5 }}>
            {zh
              ? "外部挂载会话为只读元数据；点击「分叉会话」可派生成本地托管会话并完整编辑。"
              : "External sessions are read-only; click Fork to branch into a managed MapleOS session."}
          </div>
        )}
      </div>

      {/* Section 3: Persistent Session Attachments */}
      <div className="inspector-section">
        <div className="inspector-sec-head">
          <span>{zh ? "持久化附件" : "Session Attachments"}</span>
          <span className="md-pill tabular-nums">{attachments.length}</span>
        </div>

        <input
          ref={fileInputRef}
          type="file"
          style={{ display: "none" }}
          onChange={(e) => void handleFileChange(e)}
        />
        <button
          type="button"
          className="md-btn sm"
          style={{ width: "100%" }}
          disabled={uploading}
          onClick={() => fileInputRef.current?.click()}
        >
          {uploading
            ? zh
              ? "上传中…"
              : "Uploading…"
            : zh
              ? "+ 上传本地文件到会话 (≤4MB)"
              : "+ Upload File to Session (<=4MB)"}
        </button>

        {attachments.length === 0 ? (
          <div className="muted" style={{ fontSize: 11.5 }}>
            {zh
              ? "暂无持久化附件（自动拦截 .env / .pem / 私钥文件）。"
              : "No stored attachments (.env / .pem / keys are blocked)."}
          </div>
        ) : (
          <div className="inspector-att-list">
            {attachments.map((att) => (
              <div key={att.id} className="inspector-att-item">
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div className="inspector-att-name" title={att.path}>
                    {att.name}
                  </div>
                  <div className="muted mono" style={{ fontSize: 10 }}>
                    {att.kind} · {fmtBytes(att.byteSize)}
                  </div>
                </div>
                <div style={{ display: "flex", gap: 4 }}>
                  <button
                    type="button"
                    className="md-btn sm"
                    title={zh ? "插入到输入框引用" : "Attach to chat composer"}
                    onClick={() => onInjectAttachmentToDraft(att.path)}
                  >
                    +
                  </button>
                  <button
                    type="button"
                    className="md-btn sm danger"
                    title={zh ? "移除附件" : "Remove attachment"}
                    onClick={() => void onDeleteAttachment(att.id)}
                  >
                    ×
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Section 4: Runtime Telemetry Summary */}
      <div className="inspector-section">
        <div className="inspector-sec-head">
          <span>{zh ? "运行时上下文" : "Runtime Context"}</span>
        </div>
        <div className="inspector-kv">
          <span className="muted">{zh ? "模型" : "Model"}</span>
          <span className="mono">{transcript?.model ?? "default"}</span>
          <span className="muted">{zh ? "回合数" : "Turns"}</span>
          <span className="tabular-nums">{transcript?.turns.length ?? 0}</span>
          <span className="muted">{zh ? "真值来源" : "Source"}</span>
          <span className="mono">{session.source.kind}</span>
          <span className="muted">{zh ? "终端 PTY" : "PTY"}</span>
          <span className="mono">{transcript?.ptyId ?? "—"}</span>
        </div>
      </div>
    </aside>
  );
};
