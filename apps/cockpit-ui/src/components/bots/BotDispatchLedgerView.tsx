import React from "react";
import type { TurnDispatchRecord } from "../../contracts/types";
import { fmtRelativeTime } from "../../lib/format";
import type { Lang } from "../../lib/i18n";

interface BotDispatchLedgerViewProps {
  lang: Lang;
  dispatches: TurnDispatchRecord[];
  busy: boolean;
  onRefresh: () => void;
}

export const BotDispatchLedgerView: React.FC<BotDispatchLedgerViewProps> = ({
  lang,
  dispatches,
  busy,
  onRefresh,
}) => {
  const zh = lang === "zh";

  return (
    <div style={{ display: "grid", gap: 10 }} data-testid="bot-dispatch-ledger">
      <div className="card-head">
        <div>
          <strong style={{ fontSize: 13 }}>
            {zh ? "多 Bot 调度账本 (Turn Dispatch Ledger)" : "Turn Dispatch Ledger"}
          </strong>
          <div className="muted" style={{ fontSize: 11 }}>
            {zh
              ? "完整记录每轮 @Bot 触发来源、绑定平台、Worktree、耗时、Token 与交接去向。"
              : "Audit log of per-round @Bot turns, platform bindings, worktrees, latency, tokens, and handoffs."}
          </div>
        </div>
        <button
          type="button"
          className="md-btn sm"
          disabled={busy}
          onClick={onRefresh}
        >
          {zh ? "刷新账本" : "Refresh"}
        </button>
      </div>

      {dispatches.length === 0 ? (
        <div className="empty-box">
          {zh
            ? "该群组暂无调度记录。在讨论室发送 @Bot 协作消息后将实时记录在此。"
            : "No turn dispatches recorded for this group yet."}
        </div>
      ) : (
        <div className="bot-dispatch-table">
          {dispatches.map((d) => {
            const statusCls =
              d.status === "completed"
                ? "ok"
                : d.status === "failed" || d.status === "cancelled"
                  ? "bad"
                  : "warn";
            return (
              <div key={d.operationId} className="bot-dispatch-row">
                <div className="session-top">
                  <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
                    <span className="md-pill">R{d.roundNo}</span>
                    <strong className="mono" style={{ fontSize: 12 }}>
                      @{d.botId}
                    </strong>
                    <span className="md-pill mono">{d.platform}</span>
                    <span className={`md-pill ${statusCls}`}>{d.status}</span>
                    {d.modelUsed && <span className="md-pill mono">{d.modelUsed}</span>}
                  </div>
                  <span className="muted mono tabular-nums" style={{ fontSize: 11 }}>
                    {d.durationMs != null ? `${d.durationMs}ms · ` : ""}
                    {fmtRelativeTime(d.createdAt, lang)}
                  </span>
                </div>
                <div className="session-meta mono">
                  <span>op:{d.operationId}</span>
                  <span>· by:{d.triggeredByActor}</span>
                  <span>· thr:{d.threadId}</span>
                  {d.tokensOut != null && (
                    <span>
                      · {d.tokensIn ?? "?"}→{d.tokensOut} tok
                    </span>
                  )}
                  {d.handedOffBotIds.length > 0 && (
                    <span>
                      · handoff→{d.handedOffBotIds.map((x) => `@${x}`).join(",")}
                    </span>
                  )}
                </div>
                {d.worktreePath && (
                  <div className="muted mono" style={{ fontSize: 11 }}>
                    worktree: {d.worktreePath}
                  </div>
                )}
                {d.errorMessage && (
                  <div style={{ color: "var(--bad)", fontSize: 11 }} className="mono">
                    {d.errorCode ? `[${d.errorCode}] ` : ""}
                    {d.errorMessage}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};
