import React, { useState } from "react";
import type { ApprovalAsk, DecisionAction } from "../contracts/types";
import { riskBadgeClass } from "../lib/format";
import type { Lang } from "../lib/i18n";

interface NeedsYouStripProps {
  lang: Lang;
  asks: ApprovalAsk[];
  onFocusAsk: (ask: ApprovalAsk) => void;
  onDecideAsk: (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => Promise<void>;
}

export const NeedsYouStrip: React.FC<NeedsYouStripProps> = ({
  lang,
  asks,
  onFocusAsk,
  onDecideAsk,
}) => {
  const zh = lang === "zh";
  const [collapsed, setCollapsed] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);

  if (asks.length === 0) {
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
          {asks.length} {collapsed ? "▸" : "▾"}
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
        </div>
      )}
    </section>
  );
};
