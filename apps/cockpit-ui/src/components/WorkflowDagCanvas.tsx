import React, { useMemo, useState } from "react";
import type {
  CoreWorkflowDefinition,
  CoreWorkflowStep,
  WorkflowGateVerification,
} from "../lib/apiTypes";
import type { Lang } from "../lib/i18n";

interface WorkflowDagCanvasProps {
  workflow: CoreWorkflowDefinition;
  verification?: WorkflowGateVerification | null;
  runStatus?: string | null;
  lang: Lang;
  canRecordGate?: boolean;
  recording?: boolean;
  onRecordGate?: (gate: string, passed: boolean, summary: string) => void;
}

interface PositionedNode {
  step: CoreWorkflowStep;
  layer: number;
  row: number;
  x: number;
  y: number;
  status: "passed" | "failed" | "missing" | "idle";
}

const NODE_W = 196;
const NODE_H = 74;
const COL_GAP = 56;
const ROW_GAP = 22;
const PAD_X = 24;
const PAD_Y = 24;

function stepGateStatus(
  step: CoreWorkflowStep,
  verification?: WorkflowGateVerification | null
): "passed" | "failed" | "missing" | "idle" {
  if (!verification || step.gateStages.length === 0) return "idle";
  const matching = verification.items.filter((it) =>
    step.gateStages.some((g) => g.toUpperCase() === it.gate.toUpperCase())
  );
  if (matching.length === 0) return "idle";
  if (matching.some((m) => m.status === "failed")) return "failed";
  if (matching.every((m) => m.status === "passed")) return "passed";
  return "missing";
}

export const WorkflowDagCanvas: React.FC<WorkflowDagCanvasProps> = ({
  workflow,
  verification,
  runStatus,
  lang,
  canRecordGate = false,
  recording = false,
  onRecordGate,
}) => {
  const zh = lang === "zh";
  const [selectedKey, setSelectedKey] = useState<string>(workflow.steps[0]?.key ?? "");

  const layout = useMemo(() => {
    const byKey = new Map<string, CoreWorkflowStep>();
    for (const s of workflow.steps) byKey.set(s.key, s);

    const depthMemo = new Map<string, number>();
    const computeDepth = (key: string, visiting = new Set<string>()): number => {
      if (depthMemo.has(key)) return depthMemo.get(key)!;
      if (visiting.has(key)) return 0;
      visiting.add(key);
      const step = byKey.get(key);
      if (!step || step.deps.length === 0) {
        depthMemo.set(key, 0);
        return 0;
      }
      let best = 0;
      for (const dep of step.deps) {
        if (byKey.has(dep)) {
          best = Math.max(best, computeDepth(dep, visiting) + 1);
        }
      }
      depthMemo.set(key, best);
      return best;
    };

    const columns = new Map<number, CoreWorkflowStep[]>();
    let maxLayer = 0;
    for (const s of workflow.steps) {
      const d = computeDepth(s.key);
      maxLayer = Math.max(maxLayer, d);
      const list = columns.get(d) ?? [];
      list.push(s);
      columns.set(d, list);
    }

    let maxRows = 1;
    for (const list of columns.values()) {
      maxRows = Math.max(maxRows, list.length);
    }

    const totalHeight = PAD_Y * 2 + maxRows * NODE_H + Math.max(0, maxRows - 1) * ROW_GAP;
    const totalWidth =
      PAD_X * 2 + (maxLayer + 1) * NODE_W + Math.max(0, maxLayer) * COL_GAP;

    const nodes: PositionedNode[] = [];
    const nodeMap = new Map<string, PositionedNode>();

    for (let layer = 0; layer <= maxLayer; layer++) {
      const col = columns.get(layer) ?? [];
      const colHeight = col.length * NODE_H + Math.max(0, col.length - 1) * ROW_GAP;
      const startY = Math.round((totalHeight - colHeight) / 2);
      col.forEach((step, row) => {
        const x = PAD_X + layer * (NODE_W + COL_GAP);
        const y = startY + row * (NODE_H + ROW_GAP);
        const item: PositionedNode = {
          step,
          layer,
          row,
          x,
          y,
          status: stepGateStatus(step, verification),
        };
        nodes.push(item);
        nodeMap.set(step.key, item);
      });
    }

    const edges: { from: PositionedNode; to: PositionedNode }[] = [];
    for (const n of nodes) {
      for (const depKey of n.step.deps) {
        const src = nodeMap.get(depKey);
        if (src) edges.push({ from: src, to: n });
      }
    }

    return { nodes, edges, width: totalWidth, height: totalHeight };
  }, [workflow, verification]);

  const activeNode =
    layout.nodes.find((n) => n.step.key === selectedKey) ?? layout.nodes[0] ?? null;

  return (
    <div className="wf-dag-shell" data-testid="workflow-dag-canvas">
      <div className="wf-dag-head">
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          <strong style={{ fontSize: 12.5 }}>
            {zh ? "可视化 DAG 拓扑画布" : "Interactive DAG Topology"}
          </strong>
          <span className="md-pill mono">{workflow.steps.length} nodes</span>
          <span className="md-pill mono">{workflow.collabMode}</span>
          {runStatus && (
            <span className={`md-pill ${runStatus === "completed" ? "ok" : "live"}`}>
              {runStatus}
            </span>
          )}
        </div>
        <div className="wf-dag-legend">
          <span className="wf-legend-dot is-passed">{zh ? "通过" : "Passed"}</span>
          <span className="wf-legend-dot is-missing">{zh ? "待检" : "Pending"}</span>
          <span className="wf-legend-dot is-failed">{zh ? "阻塞" : "Failed"}</span>
        </div>
      </div>

      <div className="wf-dag-scroll">
        <svg
          className="wf-dag-svg"
          width={layout.width}
          height={layout.height}
          viewBox={`0 0 ${layout.width} ${layout.height}`}
          role="img"
          aria-label={zh ? `${workflow.nameZh} DAG 流程图` : `${workflow.name} DAG Graph`}
        >
          <defs>
            <marker
              id="dag-arrow"
              markerWidth="8"
              markerHeight="8"
              refX="7"
              refY="4"
              orient="auto"
            >
              <path d="M0,1 L7,4 L0,7 z" className="wf-dag-arrow-fill" />
            </marker>
            <marker
              id="dag-arrow-active"
              markerWidth="8"
              markerHeight="8"
              refX="7"
              refY="4"
              orient="auto"
            >
              <path d="M0,1 L7,4 L0,7 z" className="wf-dag-arrow-active-fill" />
            </marker>
          </defs>

          {layout.edges.map(({ from, to }) => {
            const x1 = from.x + NODE_W;
            const y1 = from.y + NODE_H / 2;
            const x2 = to.x;
            const y2 = to.y + NODE_H / 2;
            const mid = (x1 + x2) / 2;
            const highlighted =
              activeNode &&
              (activeNode.step.key === from.step.key || activeNode.step.key === to.step.key);
            return (
              <path
                key={`${from.step.key}->${to.step.key}`}
                d={`M ${x1} ${y1} C ${mid} ${y1}, ${mid} ${y2}, ${x2} ${y2}`}
                className={`wf-dag-edge${highlighted ? " is-active" : ""}`}
                markerEnd={highlighted ? "url(#dag-arrow-active)" : "url(#dag-arrow)"}
              />
            );
          })}

          {layout.nodes.map((node, idx) => {
            const isSelected = activeNode?.step.key === node.step.key;
            const titleText = (zh ? node.step.titleZh : node.step.title).slice(0, 18);
            const gatesText =
              node.step.gateStages.length > 0 ? node.step.gateStages.join(" · ") : "no-gate";
            return (
              <g
                key={node.step.key}
                transform={`translate(${node.x}, ${node.y})`}
                className={`wf-dag-node status-${node.status}${isSelected ? " is-selected" : ""}`}
                data-testid={`dag-node-${node.step.key}`}
                onClick={() => setSelectedKey(node.step.key)}
                style={{ cursor: "pointer" }}
              >
                <rect width={NODE_W} height={NODE_H} rx={10} ry={10} className="wf-dag-node-bg" />
                <rect width={4} height={NODE_H - 12} x={2} y={6} rx={2} className="wf-dag-node-stripe" />
                <text x={14} y={22} className="wf-dag-node-meta">
                  {idx + 1}. {node.step.role.toUpperCase()}
                  {node.step.requiresGate ? (zh ? " · 审批门" : " · GATE") : ""}
                </text>
                <text x={14} y={42} className="wf-dag-node-title">
                  {titleText}
                </text>
                <text x={14} y={60} className="wf-dag-node-gates">
                  {gatesText}
                </text>
              </g>
            );
          })}
        </svg>
      </div>

      {activeNode && (
        <div className="wf-dag-inspector" data-testid="workflow-dag-inspector">
          <div className="session-top">
            <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
              <strong style={{ fontSize: 12.5 }}>
                {zh ? activeNode.step.titleZh : activeNode.step.title}
              </strong>
              <span className="md-pill mono">{activeNode.step.role}</span>
              {activeNode.step.requiresGate && (
                <span className="md-pill warn">{zh ? "人工审批门" : "Human Gate"}</span>
              )}
            </div>
            <div style={{ display: "flex", gap: 5, flexWrap: "wrap" }}>
              {activeNode.step.gateStages.map((g) => {
                const match = verification?.items.find(
                  (it) => it.gate.toUpperCase() === g.toUpperCase()
                );
                const pillCls =
                  match?.status === "passed"
                    ? "md-pill ok"
                    : match?.status === "failed"
                      ? "md-pill bad"
                      : "md-pill warn";
                return (
                  <span key={g} className={`${pillCls} mono`}>
                    {g}
                    {match ? `:${match.status}` : ""}
                  </span>
                );
              })}
            </div>
          </div>
          <div className="muted" style={{ fontSize: 11.5, lineHeight: 1.5 }}>
            {activeNode.step.specMd}
          </div>
          {canRecordGate && onRecordGate && activeNode.step.gateStages.length > 0 && (
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 4 }}>
              {activeNode.step.gateStages.map((g) => (
                <button
                  key={g}
                  type="button"
                  className="md-btn sm ok"
                  disabled={recording}
                  onClick={() =>
                    onRecordGate(
                      g,
                      true,
                      zh
                        ? `DAG 节点「${activeNode.step.titleZh}」核验门禁 ${g} 通过`
                        : `DAG node ${activeNode.step.title} verified gate ${g}`
                    )
                  }
                >
                  {zh ? `标记 ${g} 通过 ✓` : `Pass ${g} ✓`}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
