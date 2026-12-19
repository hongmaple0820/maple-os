import React, { useState } from "react";
import type {
  AutomationRule,
  AutomationRunLog,
  BotProfile,
  ProjectRecord,
} from "../../contracts/types";
import type { DeckClient } from "../../lib/client";
import { fmtRelativeTime } from "../../lib/format";
import type { Lang } from "../../lib/i18n";

interface BotAutomationsPanelProps {
  client: DeckClient | null;
  lang: Lang;
  selectedBot: BotProfile | null;
  projects: ProjectRecord[];
  rules: AutomationRule[];
  runs: AutomationRunLog[];
  busy: boolean;
  setBusy: (v: boolean) => void;
  onReload: () => Promise<void>;
  onNotice: (msg: string) => void;
}

export const BotAutomationsPanel: React.FC<BotAutomationsPanelProps> = ({
  client,
  lang,
  selectedBot,
  projects,
  rules,
  runs,
  busy,
  setBusy,
  onReload,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [ruleName, setRuleName] = useState("");
  const [ruleSchedule, setRuleSchedule] = useState("*/15 * * * *");
  const [rulePrecheck, setRulePrecheck] = useState("");
  const [ruleActionKind, setRuleActionKind] = useState("look_around_readonly");
  const [ruleProjectId, setRuleProjectId] = useState("");

  const handleCreateRule = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!client || !selectedBot || !ruleName.trim() || !ruleSchedule.trim()) return;
    setBusy(true);
    try {
      await client.createAutomation({
        botId: selectedBot.id,
        name: ruleName.trim(),
        schedule: ruleSchedule.trim(),
        precheckCmd: rulePrecheck.trim() || null,
        actionKind: ruleActionKind,
        targetProjectId: ruleProjectId || null,
        enabled: true,
      });
      setRuleName("");
      setRulePrecheck("");
      await onReload();
    } catch (err) {
      onNotice(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: "grid", gap: 12 }}>
      <form className="session-card" onSubmit={handleCreateRule}>
        <div className="card-head">
          <strong style={{ fontSize: 12 }}>
            {zh ? "新增 Cron / 周期自动化规则" : "New Cron / Interval Rule"}
          </strong>
          <button
            type="submit"
            className="md-btn sm primary"
            disabled={busy || !client || !selectedBot || !ruleName.trim()}
          >
            {zh ? "创建规则" : "Add Rule"}
          </button>
        </div>
        <input
          className="md-input"
          placeholder={zh ? "规则名称（如：每15分钟巡检记忆）" : "Rule name"}
          value={ruleName}
          onChange={(e) => setRuleName(e.target.value)}
        />
        <div className="form-grid">
          <input
            className="md-input mono"
            placeholder="*/15 * * * * or @every 300s"
            value={ruleSchedule}
            onChange={(e) => setRuleSchedule(e.target.value)}
          />
          <select
            className="md-select"
            value={ruleActionKind}
            onChange={(e) => setRuleActionKind(e.target.value)}
          >
            <option value="look_around_readonly">look_around_readonly</option>
            <option value="memory_consolidate">memory_consolidate</option>
            <option value="notify_digest">notify_digest</option>
          </select>
        </div>
        <input
          className="md-input mono"
          placeholder={
            zh
              ? "--precheck Shell 命令（非零退出则静默跳过，零 Token 消耗）"
              : "--precheck shell cmd (non-zero skips without LLM)"
          }
          value={rulePrecheck}
          onChange={(e) => setRulePrecheck(e.target.value)}
        />
        {projects.length > 0 && (
          <select
            className="md-select"
            value={ruleProjectId}
            onChange={(e) => setRuleProjectId(e.target.value)}
          >
            <option value="">{zh ? "目标项目 (可选)" : "Target project (optional)"}</option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        )}
      </form>

      <div className="quota-grid">
        {rules.length === 0 ? (
          <div className="empty-box">{zh ? "暂无自动化规则" : "No automation rules yet."}</div>
        ) : (
          rules.map((rule) => (
            <div key={rule.id} className="session-card">
              <div className="session-top">
                <strong style={{ fontSize: 12.5 }}>{rule.name}</strong>
                <div style={{ display: "flex", gap: 6 }}>
                  <span className="md-pill mono">{rule.schedule}</span>
                  {rule.lastStatus && (
                    <span
                      className={`md-pill ${
                        rule.lastStatus === "ok"
                          ? "ok"
                          : rule.lastStatus === "skipped_precheck"
                            ? "warn"
                            : "bad"
                      }`}
                    >
                      {rule.lastStatus}
                    </span>
                  )}
                </div>
              </div>
              <div className="session-meta mono">
                <span>{rule.actionKind}</span>
                {rule.precheckCmd && <span>· --precheck: {rule.precheckCmd}</span>}
              </div>
              {rule.lastOutput && (
                <div className="muted mono" style={{ fontSize: 11 }}>
                  {rule.lastOutput}
                </div>
              )}
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  type="button"
                  className="md-btn sm primary"
                  disabled={busy || !client}
                  onClick={async () => {
                    if (!client) return;
                    setBusy(true);
                    try {
                      const res = await client.runAutomationNow(rule.id);
                      onNotice(`Rule ${rule.name}: ${res.run.status}`);
                      await onReload();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  {zh ? "立即运行 (Run Now)" : "Run Now"}
                </button>
                <button
                  type="button"
                  className="md-btn sm danger"
                  disabled={busy || !client}
                  onClick={async () => {
                    if (!client) return;
                    setBusy(true);
                    try {
                      await client.deleteAutomation(rule.id);
                      await onReload();
                    } catch (err) {
                      onNotice(err instanceof Error ? err.message : String(err));
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  {zh ? "删除" : "Delete"}
                </button>
              </div>
            </div>
          ))
        )}
      </div>

      <div className="card-head" style={{ marginTop: 4 }}>
        <h3 className="card-title">{zh ? "最近执行日志" : "Run Logs"}</h3>
        <span className="md-pill tabular-nums">{runs.length}</span>
      </div>
      <div className="quota-grid" style={{ maxHeight: 190, overflowY: "auto" }}>
        {runs.length === 0 ? (
          <div className="empty-box">{zh ? "暂无执行记录" : "No run logs yet."}</div>
        ) : (
          runs.slice(0, 12).map((rl) => (
            <div key={rl.id} className="switch-row">
              <div style={{ minWidth: 0 }}>
                <div className="mono" style={{ fontSize: 11, fontWeight: 600 }}>
                  {rl.ruleId} · {rl.status}
                </div>
                <div className="muted mono" style={{ fontSize: 10.5 }}>
                  {rl.output}
                </div>
              </div>
              <span className="muted tabular-nums" style={{ fontSize: 10.5 }}>
                {fmtRelativeTime(rl.ranAt, lang)}
              </span>
            </div>
          ))
        )}
      </div>
    </div>
  );
};
