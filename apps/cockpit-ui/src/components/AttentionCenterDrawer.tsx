import React, { useMemo, useState } from "react";
import type { ApprovalAsk, DecisionAction } from "../contracts/types";
import type { KernelAttentionEntry, KernelAttentionKind } from "../lib/apiTypes";
import { fmtRelativeTime } from "../lib/format";
import type { Lang } from "../lib/i18n";
import { HudApprovalCard } from "./HudApprovalCard";
import { SlideDrawer } from "./SlideDrawer";

export interface AttentionCenterDrawerProps {
  open: boolean;
  lang: Lang;
  asks: ApprovalAsk[];
  attentionEntries: KernelAttentionEntry[];
  onClose: () => void;
  onRefresh: () => Promise<void>;
  onFocusSession: (sessionId: string, askId?: string | null) => void;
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
}

function kindMeta(kind: KernelAttentionKind, zh: boolean): { label: string; pill: string } {
  switch (kind) {
    case "approval":
      return { label: zh ? "审批" : "Approval", pill: "md-pill warn" };
    case "question":
      return { label: zh ? "提问" : "Question", pill: "md-pill info" };
    case "failed":
      return { label: zh ? "异常" : "Failed", pill: "md-pill bad" };
    case "completed":
      return { label: zh ? "完成" : "Completed", pill: "md-pill ok" };
  }
}

export const AttentionCenterDrawer: React.FC<AttentionCenterDrawerProps> = ({
  open,
  lang,
  asks,
  attentionEntries,
  onClose,
  onRefresh,
  onFocusSession,
  onDecideAsk,
  onAckAttention,
  onResolveAttention,
  onDismissAttention,
}) => {
  const zh = lang === "zh";
  const [busyId, setBusyId] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [replyDrafts, setReplyDrafts] = useState<Record<string, string>>({});

  const askIdSet = useMemo(() => new Set(asks.map((a) => a.askId)), [asks]);
  const unmirroredAttention = useMemo(
    () => attentionEntries.filter((e) => !(e.kind === "approval" && askIdSet.has(e.sourceId))),
    [attentionEntries, askIdSet]
  );

  const totalCount = asks.length + unmirroredAttention.length;

  const runAction = async (id: string, task: () => Promise<void>) => {
    setBusyId(id);
    try {
      await task();
    } finally {
      setBusyId(null);
    }
  };

  const handleManualRefresh = async () => {
    setRefreshing(true);
    try {
      await onRefresh();
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <SlideDrawer
      open={open}
      width={540}
      testId="attention-center-drawer"
      title={zh ? "审批与注意力台账" : "Approvals & Attention Ledger"}
      subtitle={
        zh
          ? `实时审批 ${asks.length} · 持久台账 ${unmirroredAttention.length}`
          : `Live asks ${asks.length} · Durable ledger ${unmirroredAttention.length}`
      }
      onClose={onClose}
      headerActions={
        <button
          type="button"
          className="md-btn sm"
          disabled={refreshing}
          onClick={() => void handleManualRefresh()}
        >
          {refreshing ? (zh ? "刷新中" : "Syncing") : zh ? "刷新" : "Refresh"}
        </button>
      }
    >
      {totalCount === 0 ? (
        <div className="empty-box" data-testid="attention-drawer-empty">
          {zh ? "当前无待审批请求或未结注意力台账。" : "No pending approvals or active attention items."}
        </div>
      ) : (
        <div className="attention-drawer-stack">
          {asks.length > 0 && (
            <section className="attention-section" data-testid="attention-asks-section">
              <div className="attention-section-head">
                <span>{zh ? "待审批请求" : "Pending Approvals"}</span>
                <span className="md-pill warn tabular-nums">{asks.length}</span>
              </div>
              <div className="attention-card-list">
                {asks.map((ask, idx) => (
                  <div key={ask.askId} className="attention-ask-wrap">
                    <HudApprovalCard
                      ask={ask}
                      index={idx}
                      lang={lang}
                      compact
                      onDecide={onDecideAsk}
                    />
                    <div className="attention-card-foot">
                      <button
                        type="button"
                        className="attention-ghost-btn mono"
                        onClick={() => {
                          onFocusSession(ask.sessionId, ask.askId);
                          onClose();
                        }}
                      >
                        {zh ? "查看会话" : "Open session"} · {ask.sessionId.slice(0, 12)}
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            </section>
          )}

          {unmirroredAttention.length > 0 && (
            <section className="attention-section" data-testid="attention-ledger-section">
              <div className="attention-section-head">
                <span>{zh ? "Host 持久注意力台账" : "Durable Attention Ledger"}</span>
                <span className="md-pill info tabular-nums">{unmirroredAttention.length}</span>
              </div>
              <div className="attention-card-list">
                {unmirroredAttention.map((entry) => {
                  const meta = kindMeta(entry.kind, zh);
                  const busy = busyId === entry.id;
                  const draft = replyDrafts[entry.id] ?? "";
                  return (
                    <article
                      key={entry.id}
                      className={`attention-ledger-card is-${entry.kind}`}
                      data-testid={`attention-item-${entry.id}`}
                    >
                      <div className="attention-ledger-head">
                        <div className="attention-badges">
                          <span className={meta.pill}>{meta.label}</span>
                          <span
                            className={`md-pill ${
                              entry.status === "pending" ? "warn" : "info"
                            }`}
                          >
                            {entry.status === "pending"
                              ? zh
                                ? "待确认"
                                : "Pending"
                              : zh
                                ? "已阅"
                                : "Acked"}
                          </span>
                          <span className="muted mono" style={{ fontSize: 10.5 }}>
                            rev #{entry.revision}
                          </span>
                        </div>
                        <span className="muted mono" style={{ fontSize: 10.5 }}>
                          {fmtRelativeTime(entry.updatedAt, lang)}
                        </span>
                      </div>

                      <div className="attention-ledger-title">{entry.title}</div>
                      {entry.summary && (
                        <div className="attention-ledger-summary">{entry.summary}</div>
                      )}

                      {entry.kind === "question" && (
                        <input
                          className="md-input"
                          value={draft}
                          disabled={busy}
                          onChange={(e) =>
                            setReplyDrafts((prev) => ({
                              ...prev,
                              [entry.id]: e.target.value,
                            }))
                          }
                          placeholder={zh ? "输入回复内容…" : "Type reply…"}
                        />
                      )}

                      <div className="attention-ledger-actions">
                        {entry.status === "pending" && (
                          <button
                            type="button"
                            className="md-btn sm"
                            disabled={busy}
                            onClick={() =>
                              void runAction(entry.id, () =>
                                onAckAttention(entry.id, entry.revision)
                              )
                            }
                          >
                            {zh ? "已阅" : "Ack"}
                          </button>
                        )}

                        {entry.kind === "approval" ? (
                          <>
                            <button
                              type="button"
                              className="md-btn sm primary"
                              disabled={busy}
                              onClick={() =>
                                void runAction(entry.id, () =>
                                  onResolveAttention(
                                    entry.id,
                                    { action: "allow-once" },
                                    entry.revision
                                  )
                                )
                              }
                            >
                              {zh ? "允许" : "Allow"}
                            </button>
                            <button
                              type="button"
                              className="md-btn sm danger"
                              disabled={busy}
                              onClick={() =>
                                void runAction(entry.id, () =>
                                  onResolveAttention(
                                    entry.id,
                                    { action: "deny" },
                                    entry.revision
                                  )
                                )
                              }
                            >
                              {zh ? "拒绝" : "Deny"}
                            </button>
                          </>
                        ) : entry.kind === "question" ? (
                          <button
                            type="button"
                            className="md-btn sm primary"
                            disabled={busy || !draft.trim()}
                            onClick={() =>
                              void runAction(entry.id, async () => {
                                await onResolveAttention(
                                  entry.id,
                                  { action: "answer", answerText: draft.trim() },
                                  entry.revision
                                );
                                setReplyDrafts((prev) => {
                                  const next = { ...prev };
                                  delete next[entry.id];
                                  return next;
                                });
                              })
                            }
                          >
                            {zh ? "回复" : "Reply"}
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="md-btn sm primary"
                            disabled={busy}
                            onClick={() =>
                              void runAction(entry.id, () =>
                                onResolveAttention(
                                  entry.id,
                                  { action: "resolved" },
                                  entry.revision
                                )
                              )
                            }
                          >
                            {zh ? "解决" : "Resolve"}
                          </button>
                        )}

                        <button
                          type="button"
                          className="attention-ghost-btn"
                          disabled={busy}
                          onClick={() =>
                            void runAction(entry.id, () =>
                              onDismissAttention(entry.id, entry.revision)
                            )
                          }
                        >
                          {zh ? "忽略" : "Dismiss"}
                        </button>

                        <button
                          type="button"
                          className="attention-ghost-btn mono"
                          style={{ marginLeft: "auto" }}
                          onClick={() => {
                            onFocusSession(entry.sessionId, null);
                            onClose();
                          }}
                        >
                          {zh ? "查看" : "Open"} · {entry.sessionId.slice(0, 10)}
                        </button>
                      </div>
                    </article>
                  );
                })}
              </div>
            </section>
          )}
        </div>
      )}
    </SlideDrawer>
  );
};
