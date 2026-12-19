import React, { useEffect, useMemo, useState } from "react";
import type { ChatToolCall } from "../contracts/types";
import type { Lang } from "../lib/i18n";

interface CollapsibleToolPillProps {
  toolCalls: ChatToolCall[];
  lang: Lang;
}

/**
 * Auto-collapsing single-line tool execution pill (inspired by DSH Go):
 * - Expands automatically while any tool is running / awaiting / errored.
 * - Automatically folds into a sleek single-line summary pill once all tools complete cleanly.
 */
export const CollapsibleToolPill: React.FC<CollapsibleToolPillProps> = ({ toolCalls, lang }) => {
  const zh = lang === "zh";
  const hasAttention = useMemo(
    () =>
      toolCalls.some(
        (tc) =>
          tc.status === "running" ||
          tc.status === "awaiting_approval" ||
          tc.status === "error" ||
          tc.status === "failed" ||
          tc.status === "denied"
      ),
    [toolCalls]
  );

  const [expanded, setExpanded] = useState<boolean>(hasAttention);

  useEffect(() => {
    setExpanded(hasAttention);
  }, [hasAttention]);

  if (!toolCalls || toolCalls.length === 0) return null;

  const failedCount = toolCalls.filter(
    (tc) => tc.status === "error" || tc.status === "failed" || tc.status === "denied"
  ).length;
  const runningCount = toolCalls.filter(
    (tc) => tc.status === "running" || tc.status === "awaiting_approval"
  ).length;

  const namesPreview = Array.from(new Set(toolCalls.map((tc) => tc.name)))
    .slice(0, 3)
    .join(" · ");
  const extraCount = Math.max(0, new Set(toolCalls.map((tc) => tc.name)).size - 3);

  const statusTone =
    failedCount > 0 ? "is-bad" : runningCount > 0 ? "is-live" : "is-ok";
  const icon = failedCount > 0 ? "✕" : runningCount > 0 ? "●" : "✓";

  return (
    <div className={`tool-pill-wrap ${statusTone}`} data-testid="collapsible-tool-pill">
      <button
        type="button"
        className="tool-pill-bar"
        aria-expanded={expanded}
        onClick={() => setExpanded((v) => !v)}
      >
        <span className="tool-pill-icon">{icon}</span>
        <span className="tool-pill-summary">
          {runningCount > 0
            ? zh
              ? `正在执行 ${runningCount}/${toolCalls.length} 项工具`
              : `Running ${runningCount}/${toolCalls.length} tool(s)`
            : failedCount > 0
              ? zh
                ? `执行 ${toolCalls.length} 项工具（${failedCount} 项异常）`
                : `${toolCalls.length} tool(s) (${failedCount} failed)`
              : zh
                ? `已完成 ${toolCalls.length} 项工具调用`
                : `Completed ${toolCalls.length} tool call(s)`}
        </span>
        <span className="tool-pill-names mono">
          {namesPreview}
          {extraCount > 0 ? ` +${extraCount}` : ""}
        </span>
        <span className="tool-pill-chevron">{expanded ? "▾" : "▸"}</span>
      </button>

      {expanded && (
        <div className="tool-pill-body">
          {toolCalls.map((tc) => {
            const isBad = tc.status === "error" || tc.status === "failed" || tc.status === "denied";
            const isLive = tc.status === "running" || tc.status === "awaiting_approval";
            return (
              <div key={tc.id} className="md-tool-card">
                <div className="row-between">
                  <strong className="mono" style={{ fontSize: 11.5 }}>
                    {tc.name}
                  </strong>
                  <span
                    className={
                      isBad ? "md-pill bad" : isLive ? "md-pill live" : "md-pill ok"
                    }
                  >
                    {tc.status}
                  </span>
                </div>
                {tc.input && <pre className="md-chat-pre">{tc.input}</pre>}
                {tc.output && <pre className="md-chat-pre muted">{tc.output}</pre>}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};
