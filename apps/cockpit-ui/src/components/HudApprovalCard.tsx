import React, { useMemo, useState } from "react";
import type { ApprovalAsk, DecisionAction } from "../contracts/types";
import { riskBadgeClass } from "../lib/format";
import { t, type Lang } from "../lib/i18n";

export interface HudApprovalCardProps {
  ask: ApprovalAsk;
  index?: number;
  lang: Lang;
  highlighted?: boolean;
  compact?: boolean;
  draftValue?: string;
  onDraftChange?: (val: string) => void;
  onInputFocus?: () => void;
  onInputBlur?: () => void;
  onDecide: (
    askId: string,
    fenceToken: number,
    action: DecisionAction,
    answerText?: string
  ) => Promise<void> | void;
}

interface ParsedAskDetails {
  formattedArgs: string;
  commandLine?: string;
  planSteps: string[];
  questionChoices: string[];
}

function parseAskDetails(ask: ApprovalAsk): ParsedAskDetails {
  const raw = (ask.rawArgs || "").trim();
  const planSteps: string[] = [];
  const questionChoices: string[] = [];
  let commandLine: string | undefined;
  let formattedArgs = raw;

  if (raw) {
    try {
      const obj = JSON.parse(raw) as Record<string, unknown>;
      formattedArgs = JSON.stringify(obj, null, 2);
      const cmd = obj.command ?? obj.cmd ?? obj.path ?? obj.targetPath;
      if (typeof cmd === "string" && cmd.trim()) {
        commandLine = cmd.trim();
      }
      const stepsCandidate = obj.steps ?? obj.plan ?? obj.tasks;
      if (Array.isArray(stepsCandidate)) {
        for (const item of stepsCandidate) {
          if (typeof item === "string" && item.trim()) {
            planSteps.push(item.trim());
          } else if (item && typeof item === "object") {
            const title = (item as Record<string, unknown>).title ?? (item as Record<string, unknown>).summary;
            if (typeof title === "string" && title.trim()) {
              planSteps.push(title.trim());
            }
          }
        }
      }
      const choicesCandidate = obj.options ?? obj.choices;
      if (Array.isArray(choicesCandidate)) {
        for (const c of choicesCandidate) {
          if (typeof c === "string" && c.trim()) {
            questionChoices.push(c.trim());
          } else if (c && typeof c === "object") {
            const label = (c as Record<string, unknown>).label ?? (c as Record<string, unknown>).value;
            if (typeof label === "string" && label.trim()) {
              questionChoices.push(label.trim());
            }
          }
        }
      }
    } catch {
      // Plain text args: extract numbered/bulleted lines for plan-review
      if (ask.kind === "plan-review") {
        for (const line of raw.split(/\r?\n/)) {
          const clean = line.replace(/^(\s*[-*•]|\s*\d+[.)])\s*/, "").trim();
          if (clean) planSteps.push(clean);
        }
      }
    }
  }

  if (ask.kind === "plan-review" && planSteps.length === 0 && ask.summary.includes("\n")) {
    for (const line of ask.summary.split(/\r?\n/)) {
      const clean = line.replace(/^(\s*[-*•]|\s*\d+[.)])\s*/, "").trim();
      if (clean) planSteps.push(clean);
    }
  }

  return { formattedArgs, commandLine, planSteps, questionChoices };
}

/**
 * Three-state interactive approval card (Tool / Plan / Question) shared by the
 * floating HUD and the Cockpit right-hand Session Inspector.
 */
export const HudApprovalCard: React.FC<HudApprovalCardProps> = ({
  ask,
  index,
  lang,
  highlighted = false,
  compact = false,
  draftValue,
  onDraftChange,
  onInputFocus,
  onInputBlur,
  onDecide,
}) => {
  const zh = lang === "zh";
  const [localDraft, setLocalDraft] = useState("");
  const [showArgs, setShowArgs] = useState(false);
  const [denyNoteOpen, setDenyNoteOpen] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  const draft = draftValue !== undefined ? draftValue : localDraft;
  const setDraft = (next: string) => {
    if (onDraftChange) onDraftChange(next);
    else setLocalDraft(next);
  };

  const details = useMemo(() => parseAskDetails(ask), [ask]);
  const isHighRisk = ask.riskLevel === "high" || ask.riskLevel === "critical";

  const kindMeta = useMemo(() => {
    if (ask.kind === "plan-review") {
      return {
        cls: "kind-plan",
        badge: zh ? "计划审批" : "Plan Review",
      };
    }
    if (ask.kind === "question") {
      return {
        cls: "kind-question",
        badge: zh ? "交互提问" : "Question",
      };
    }
    return {
      cls: "kind-tool",
      badge: zh ? "工具授权" : "Tool Approval",
    };
  }, [ask.kind, zh]);

  const submitDecision = async (action: DecisionAction, text?: string) => {
    if (submitting) return;
    setSubmitting(true);
    try {
      await onDecide(ask.askId, ask.fenceToken, action, text);
      if (action === "answer" || action === "deny") {
        setDraft("");
        setDenyNoteOpen(false);
      }
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      className={`hud-approval-card ${kindMeta.cls}${highlighted ? " highlighted" : ""}${
        isHighRisk ? " is-high-risk" : ""
      }${compact ? " is-compact" : ""}`}
    >
      <div className="hud-approval-head">
        <div className="hud-approval-badges">
          {index !== undefined && <span className="md-pill mono">#{index + 1}</span>}
          <span className={`md-pill ${ask.kind === "plan-review" ? "purple" : ask.kind === "question" ? "live" : ""}`}>
            {kindMeta.badge}
          </span>
          <span className={riskBadgeClass(ask.riskLevel)}>{ask.riskLevel}</span>
          {ask.toolName && <span className="hud-approval-tool mono">{ask.toolName}</span>}
        </div>
        <span className="md-pill mono tabular-nums" title="Monotonic fenceToken">
          f:{ask.fenceToken}
        </span>
      </div>

      <div className="hud-approval-summary" title={ask.summary}>
        {ask.summary || ask.toolName}
      </div>

      {isHighRisk && (
        <div className="hud-approval-guard-note">
          {zh
            ? "高风险操作受单调 fenceToken 保护，需明确点击确认。"
            : "High-risk action guarded by monotonic fenceToken — explicit confirmation required."}
        </div>
      )}

      {/* STATE 1: Tool Approval — command line + collapsible args preview */}
      {ask.kind === "approval" && details.commandLine && (
        <div className="hud-approval-cmd mono">{details.commandLine}</div>
      )}

      {/* STATE 2: Plan Review — structured step preview */}
      {ask.kind === "plan-review" && details.planSteps.length > 0 && (
        <ol className="hud-approval-plan-list">
          {details.planSteps.slice(0, compact ? 4 : 8).map((step, i) => (
            <li key={i}>{step}</li>
          ))}
        </ol>
      )}

      {details.formattedArgs && ask.kind !== "question" && (
        <div>
          <button
            type="button"
            className="hud-approval-toggle"
            onClick={() => setShowArgs((v) => !v)}
          >
            {showArgs
              ? zh
                ? "▾ 收起参数详情"
                : "▾ Hide parameters"
              : zh
                ? "▸ 查看参数 / Diff 详情"
                : "▸ Inspect parameters / args"}
          </button>
          {showArgs && <pre className="hud-approval-args mono">{details.formattedArgs}</pre>}
        </div>
      )}

      {/* STATE 3: Question Card — quick choice chips + text answer */}
      {ask.kind === "question" ? (
        <div className="hud-approval-question-box">
          {details.questionChoices.length > 0 && (
            <div className="hud-approval-choices">
              {details.questionChoices.slice(0, 5).map((choice) => (
                <button
                  key={choice}
                  type="button"
                  className="md-btn sm"
                  disabled={submitting}
                  onClick={() => void submitDecision("answer", choice)}
                >
                  {choice}
                </button>
              ))}
            </div>
          )}
          <div className="reply-row">
            <input
              className="md-input"
              style={{ height: compact ? 26 : 30, fontSize: compact ? 11 : 12 }}
              placeholder={zh ? "输入回复内容，回车提交…" : "Type your answer and press Enter…"}
              value={draft}
              onFocus={onInputFocus}
              onBlur={onInputBlur}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && draft.trim()) {
                  e.preventDefault();
                  void submitDecision("answer", draft.trim());
                }
              }}
            />
            <button
              type="button"
              className="md-btn sm primary"
              disabled={submitting || !draft.trim()}
              onClick={() => void submitDecision("answer", draft.trim())}
            >
              {submitting ? "…" : t(lang, "answer")}
            </button>
          </div>
        </div>
      ) : (
        <>
          <div className="hud-approval-actions">
            <button
              type="button"
              className="md-btn sm ok"
              disabled={submitting}
              onClick={() => void submitDecision("allow-once")}
            >
              {ask.kind === "plan-review"
                ? zh
                  ? "批准计划"
                  : "Approve Plan"
                : t(lang, "allowOnce")}
            </button>
            <button
              type="button"
              className="md-btn sm"
              disabled={submitting}
              onClick={() => void submitDecision("allow-always")}
            >
              {ask.kind === "plan-review"
                ? zh
                  ? "信任此类计划"
                  : "Always Allow"
                : t(lang, "allowAlways")}
            </button>
            <button
              type="button"
              className="md-btn sm danger"
              disabled={submitting}
              onClick={() => void submitDecision("deny", draft.trim() || undefined)}
            >
              {ask.kind === "plan-review"
                ? zh
                  ? "退回修改"
                  : "Reject"
                : t(lang, "deny")}
            </button>
            <button
              type="button"
              className="hud-approval-toggle"
              style={{ marginLeft: "auto" }}
              onClick={() => setDenyNoteOpen((v) => !v)}
            >
              {zh ? "附带说明" : "With note"}
            </button>
          </div>

          {denyNoteOpen && (
            <div className="reply-row" style={{ marginTop: 4 }}>
              <input
                className="md-input"
                style={{ height: compact ? 26 : 28, fontSize: compact ? 11 : 12 }}
                placeholder={
                  zh ? "拒绝理由或给 Agent 的修正指令…" : "Optional rejection reason or instruction…"
                }
                value={draft}
                onFocus={onInputFocus}
                onBlur={onInputBlur}
                onChange={(e) => setDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void submitDecision("deny", draft.trim() || undefined);
                  }
                }}
              />
              <button
                type="button"
                className="md-btn sm danger"
                disabled={submitting}
                onClick={() => void submitDecision("deny", draft.trim() || undefined)}
              >
                {zh ? "附指令拒绝" : "Deny"}
              </button>
            </div>
          )}
        </>
      )}
    </div>
  );
};
