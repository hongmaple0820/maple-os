import React, { useState } from "react";
import type { ApprovalAsk, DecisionAction } from "../contracts/types";
import type { KernelAttentionEntry } from "../lib/apiTypes";
import { riskBadgeClass } from "../lib/format";
import type { Lang } from "../lib/i18n";

interface NeedsYouStripProps {
  lang: Lang;
  asks: ApprovalAsk[];
  attentionEntries?: KernelAttentionEntry[];
  onFocusAsk: (ask: ApprovalAsk) => void;
  onFocusSession?: (sessionId: string) => void;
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
}

export const NeedsYouStrip: React.FC<NeedsYouStripProps> = ({
  lang,
  asks,
  attentionEntries = [],
  onFocusAsk,
  onFocusSession,
  onDecideAsk,
  onAckAttention,
  onResolveAttention,
  onDismissAttention,
}) => {
  const zh = lang === "zh";
  const [collapsed, setCollapsed] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);

  const totalCount = asks.length + attentionEntries.length;

  if (totalCount === 0) {
    return (
      <div className="needs-you-clear" data-testid="needs-you-clear">
        <span className="needs-you-ok-dot" />
        <span>{zh ? "无待处理审批" : "All clear · 0 waiting"}</span>
      </div>
    );
  }

  const quickDecide = async (
    e: React.MouseEvent,
    ask: ApprovalAsk,
    action: DecisionAction
  ) => {
    e.stopPropagation();
    setBusyId(ask.askId);
    try {
      await onDecideAsk(ask.askId, ask.fenceToken, action);
    } finally {
      setBusyId(null);
    }
  };

  return (
    <section className="needs-you-strip" data-testid="needs-you-strip" aria-label="Needs You">
      <button
        type="button"
        className="needs-you-header"
        onClick={() => setCollapsed((v) => !v)}
      >
        <span className="needs-you-title">
          <span className="needs-you-pulse" />
          <span>{zh ? "待你确认" : "Needs You"}</span>
        </span>
        <span className="md-pill warn tabular-nums">
          {totalCount} {collapsed ? "▸" : "▾"}
        </span>
      </button>

      {!collapsed && (
        <div className="needs-you-list">
          {asks.slice(0, 6).map((ask) => {
            const isQuestion = ask.kind === "question";
            const busy = busyId === ask.askId;
            return (
              <div
                key={ask.askId}
                className="needs-you-item"
                role="button"
                tabIndex={0}
                onClick={() => onFocusAsk(ask)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") onFocusAsk(ask);
                }}
              >
                <div className="needs-you-row">
                  <span className="needs-you-tool mono">{ask.toolName || ask.kind}</span>
                  <span className={riskBadgeClass(ask.riskLevel)}>{ask.riskLevel}</span>
                </div>
                <div className="needs-you-summary" title={ask.summary}>
                  {ask.summary}
                </div>
                <div className="needs-you-actions">
                  {isQuestion ? (
                    <button
                      type="button"
                      className="md-btn sm primary"
                      onClick={(e) => {
                        e.stopPropagation();
                        onFocusAsk(ask);
                      }}
                    >
                      {zh ? "前往回复" : "Answer"}
                    </button>
                  ) : (
                    <>
                      <button
                        type="button"
                        className="md-btn sm primary"
                        disabled={busy}
                        onClick={(e) => void quickDecide(e, ask, "allow-once")}
                      >
                        {zh ? "允许" : "Allow"}
                      </button>
                      <button
                        type="button"
                        className="md-btn sm danger"
                        disabled={busy}
                        onClick={(e) => void quickDecide(e, ask, "deny")}
                      >
                        {zh ? "拒绝" : "Deny"}
                      </button>
                    </>
                  )}
                </div>
              </div>
            );
          })}

          {attentionEntries.slice(0, 4).map((entry) => {
            const busy = busyId === entry.id;
            const kindLabel =
              entry.kind === "approval"
                ? zh
                  ? "审批"
                  : "Approval"
                : entry.kind === "question"
                  ? zh
                    ? "提问"
                    : "Question"
                  : entry.kind === "failed"
                    ? zh
                      ? "异常"
                      : "Failed"
                    : zh
                      ? "完成"
                      : "Completed";
            const pillCls =
              entry.kind === "failed"
                ? "md-pill bad"
                : entry.kind === "completed"
                  ? "md-pill ok"
                  : entry.kind === "question"
                    ? "md-pill info"
                    : "md-pill warn";
            const runAtt = async (e: React.MouseEvent, task?: () => Promise<void>) => {
              e.stopPropagation();
              if (!task) return;
              setBusyId(entry.id);
              try {
                await task();
              } finally {
                setBusyId(null);
              }
            };
            return (
              <div
                key={entry.id}
                className="needs-you-item"
                data-testid={`needs-you-attention-${entry.id}`}
                role="button"
                tabIndex={0}
                onClick={() => onFocusSession?.(entry.sessionId)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") onFocusSession?.(entry.sessionId);
                }}
              >
                <div className="needs-you-row">
                  <span className="needs-you-tool">{entry.title}</span>
                  <span className={pillCls}>{kindLabel}</span>
                </div>
                {entry.summary && (
                  <div className="needs-you-summary" title={entry.summary}>
                    {entry.summary}
                  </div>
                )}
                <div className="needs-you-actions">
                  {entry.status === "pending" && onAckAttention && (
                    <button
                      type="button"
                      className="md-btn sm"
                      disabled={busy}
                      onClick={(e) =>
                        void runAtt(e, () => onAckAttention(entry.id, entry.revision))
                      }
                    >
                      {zh ? "已阅" : "Ack"}
                    </button>
                  )}
                  {entry.kind === "approval" && onResolveAttention ? (
                    <>
                      <button
                        type="button"
                        className="md-btn sm primary"
                        disabled={busy}
                        onClick={(e) =>
                          void runAtt(e, () =>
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
                        onClick={(e) =>
                          void runAtt(e, () =>
                            onResolveAttention(entry.id, { action: "deny" }, entry.revision)
                          )
                        }
                      >
                        {zh ? "拒绝" : "Deny"}
                      </button>
                    </>
                  ) : (
                    onResolveAttention && (
                      <button
                        type="button"
                        className="md-btn sm primary"
                        disabled={busy}
                        onClick={(e) =>
                          void runAtt(e, () =>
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
                    )
                  )}
                  {onDismissAttention && (
                    <button
                      type="button"
                      className="attention-ghost-btn"
                      disabled={busy}
                      onClick={(e) =>
                        void runAtt(e, () => onDismissAttention(entry.id, entry.revision))
                      }
                    >
                      {zh ? "忽略" : "Dismiss"}
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
};
