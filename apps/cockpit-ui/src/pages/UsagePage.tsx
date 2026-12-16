import React, { useEffect, useMemo, useState } from "react";
import { Receipt3D } from "../components/Receipt3D";
import type { HudSettings } from "../contracts/types";
import type {
  HudSnapshotPayload,
  IntelBriefingPayload,
  IntelDealsPayload,
  IntelResetsPayload,
  UsageSeriesBucket,
} from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import { fmtTokens } from "../lib/format";
import { t, type Lang } from "../lib/i18n";

interface UsagePageProps {
  client: DeckClient | null;
  lang: Lang;
  period: "24h" | "7d" | "30d";
  onChangePeriod: (p: "24h" | "7d" | "30d") => void;
  snapshot: HudSnapshotPayload | null;
  settings: HudSettings | undefined;
  intelResets: IntelResetsPayload | null;
  intelBriefing: IntelBriefingPayload | null;
  intelDeals: IntelDealsPayload | null;
  onUpdateSettings?: (patch: Partial<HudSettings>) => Promise<void>;
  onRefresh: () => Promise<void>;
  onNotice?: (msg: string) => void;
}

function fmtMoney(usd: number | null, currency: "USD" | "CNY", cnyRate: number): string {
  if (usd === null || !Number.isFinite(usd)) return "—";
  if (currency === "CNY") return `¥${(usd * cnyRate).toFixed(4)}`;
  return `$${usd.toFixed(4)}`;
}

export const UsagePage: React.FC<UsagePageProps> = ({
  client,
  lang,
  period,
  onChangePeriod,
  snapshot,
  settings,
  intelResets,
  intelBriefing,
  intelDeals,
  onUpdateSettings,
  onRefresh,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [series, setSeries] = useState<UsageSeriesBucket[]>([]);
  const [intelBusy, setIntelBusy] = useState(false);

  const currency: "USD" | "CNY" = settings?.currency === "CNY" ? "CNY" : "USD";
  const cnyRate = settings?.cnyRate && settings.cnyRate > 0 ? settings.cnyRate : 7.25;
  const quotas = snapshot?.quotas.providers ?? [];
  const limitNotices = snapshot?.quotas.limitNotices ?? [];
  const recommendations = snapshot?.recommendations.recommendations ?? [];
  const sessionsTotal = snapshot?.state.sessions.length ?? 0;
  const sessionsRunning = snapshot?.state.running ?? 0;
  const usage = snapshot?.tokens ?? {
    period,
    source: "none",
    totals: { requests: 0, input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 },
    cost: { usd: null, cacheSavedUsd: 0, priced: 0, unpriced: 0, unpricedModels: [] },
    health: { avgLatencyMs: null, avgTtftMs: null, errorCount: 0, errorRate: null },
    byProvider: {},
    byModel: [],
  };

  useEffect(() => {
    let alive = true;
    if (!client) {
      setSeries([]);
      return;
    }
    void client
      .getTokenSeries(period)
      .then((res) => {
        if (alive) setSeries(res.buckets ?? []);
      })
      .catch(() => {
        if (alive) setSeries([]);
      });
    return () => {
      alive = false;
    };
  }, [client, period, usage.totals.requests, usage.totals.total]);

  const maxBucketTokens = useMemo(
    () => Math.max(1, ...series.map((b) => b.totalTokens)),
    [series]
  );

  const providerRows = useMemo(
    () =>
      Object.entries(usage.byProvider)
        .map(([provider, stats]) => ({ provider, ...stats }))
        .sort((a, b) => b.total - a.total),
    [usage.byProvider]
  );

  const maxModelTokens = useMemo(
    () => Math.max(1, ...usage.byModel.map((m) => m.totalTokens)),
    [usage.byModel]
  );

  const maxProviderTokens = useMemo(
    () => Math.max(1, ...providerRows.map((p) => p.total)),
    [providerRows]
  );

  const hasSeriesData = series.some((b) => b.totalTokens > 0 || b.requests > 0);

  return (
    <div style={{ display: "grid", gap: 14 }}>
      {/* Gateway & Local Telemetry Health KPI Bar */}
      <div className="kpi-grid">
        <div className="card">
          <span className="kpi-sub">{zh ? `Token 总消耗 (${period})` : `Total Tokens (${period})`}</span>
          <div className="kpi-val tabular-nums">{fmtTokens(usage.totals.total)}</div>
          <span className="kpi-sub tabular-nums">
            {zh ? "请求" : "Reqs"}: {usage.totals.requests} · {zh ? "缓存读" : "Cache"}:{" "}
            {fmtTokens(usage.totals.cacheRead)}
          </span>
        </div>

        <div className="card">
          <span className="kpi-sub">{zh ? `诚实账单 (${currency})` : `Honest Cost (${currency})`}</span>
          <div className="kpi-val tabular-nums">
            {fmtMoney(usage.cost.usd, currency, cnyRate)}
          </div>
          <span className="kpi-sub tabular-nums">
            {usage.cost.unpriced > 0
              ? zh
                ? `含 ${usage.cost.unpriced} 条未定价（不伪造 $0）`
                : `${usage.cost.unpriced} unpriced (honestly null)`
              : zh
              ? `缓存节省 ${fmtMoney(usage.cost.cacheSavedUsd || null, currency, cnyRate)}`
              : `Cache saved ${fmtMoney(usage.cost.cacheSavedUsd || null, currency, cnyRate)}`}
          </span>
        </div>

        <div className="card">
          <span className="kpi-sub">{zh ? "平均延迟 / TTFT" : "Avg Latency / TTFT"}</span>
          <div className="kpi-val tabular-nums">
            {usage.health.avgLatencyMs !== null
              ? `${Math.round(usage.health.avgLatencyMs)}ms`
              : "—"}
          </div>
          <span className="kpi-sub tabular-nums">
            TTFT:{" "}
            {usage.health.avgTtftMs !== null
              ? `${Math.round(usage.health.avgTtftMs)}ms`
              : "—"}
          </span>
        </div>

        <div className="card">
          <span className="kpi-sub">{zh ? "错误率 / 健康度" : "Error Rate / Health"}</span>
          <div
            className="kpi-val tabular-nums"
            style={{
              color:
                usage.health.errorCount > 0 ? "var(--warn)" : "var(--ok)",
            }}
          >
            {usage.health.errorRate !== null
              ? `${(usage.health.errorRate * 100).toFixed(1)}%`
              : "—"}
          </div>
          <span className="kpi-sub tabular-nums">
            {zh ? "错误次数" : "Errors"}: {usage.health.errorCount} · {zh ? "来源" : "Source"}:{" "}
            {usage.source}
          </span>
        </div>
      </div>

      {/* Recommendations & Rate-Limit Notices */}
      {(recommendations.length > 0 || limitNotices.length > 0) && (
        <div className="security-surface">
          <div className="card-head">
            <h2 className="card-title">
              {zh ? "额度预警与智能路由建议" : "Quota Alerts & Routing Recommendations"}
            </h2>
            <span className="md-pill warn tabular-nums">
              {recommendations.length + limitNotices.length}
            </span>
          </div>
          <div className="quota-grid">
            {limitNotices.map((ln) => (
              <div key={ln.key} className="switch-row">
                <span>
                  <strong className="mono">{ln.key}</strong> · {ln.why}
                </span>
                <span className="md-pill bad">HTTP {ln.status ?? 429}</span>
              </div>
            ))}
            {recommendations.map((rec, idx) => (
              <div key={`${rec.provider}-${idx}`} className="switch-row">
                <span>
                  <strong>{rec.provider}</strong>: {rec.message}
                </span>
                <span className={`md-pill ${rec.kind === "backup" ? "ok" : "warn"}`}>
                  {rec.kind}
                </span>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Time-Series Token Telemetry Bar Chart */}
      <div className="card">
        <div className="card-head">
          <div>
            <h2 className="card-title">
              {zh ? "真实 Token 时序趋势（SQLite 本地账本 + 原生 LLM 遥测）" : "Real Token Activity Timeline (SQLite Ledger)"}
            </h2>
            <div className="muted" style={{ fontSize: 11 }}>
              {zh
                ? "汇总原生对话、Bot 讨论、协作节点及 ~/.config/magpie/usage.jsonl"
                : "Aggregates native chats, bot rooms, collab runs & ~/.config/magpie/usage.jsonl"}
            </div>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
            {(["24h", "7d", "30d"] as const).map((p) => (
              <button
                key={p}
                type="button"
                className={`md-btn sm ${period === p ? "primary" : ""}`}
                onClick={() => onChangePeriod(p)}
              >
                {p}
              </button>
            ))}
          </div>
        </div>

        {!hasSeriesData ? (
          <div className="empty-box">{t(lang, "noUsage")}</div>
        ) : (
          <div className="usage-chart-wrap">
            <svg
              viewBox={`0 0 ${Math.max(480, series.length * 24)} 136`}
              width="100%"
              height={136}
              className="usage-chart-svg"
              role="img"
              aria-label={zh ? "Token 消耗柱状图" : "Token consumption chart"}
            >
              {series.map((b, idx) => {
                const slotW = Math.max(480, series.length * 24) / Math.max(1, series.length);
                const barW = Math.max(6, slotW - 6);
                const hTotal = Math.round((b.totalTokens / maxBucketTokens) * 96);
                const hOut = b.totalTokens > 0 ? Math.round((b.outputTokens / b.totalTokens) * hTotal) : 0;
                const x = idx * slotW + 3;
                const showLabel =
                  series.length <= 12 || idx % Math.ceil(series.length / 8) === 0 || idx === series.length - 1;
                return (
                  <g key={b.tsMs}>
                    <title>
                      {`${b.label}: ${fmtTokens(b.totalTokens)} tok (${b.requests} req, cost ${fmtMoney(
                        b.costUsd,
                        currency,
                        cnyRate
                      )})`}
                    </title>
                    <rect
                      x={x}
                      y={108 - Math.max(2, hTotal)}
                      width={barW}
                      height={Math.max(2, hTotal)}
                      rx={3}
                      fill={b.totalTokens > 0 ? "var(--primary)" : "var(--track)"}
                      opacity={b.totalTokens > 0 ? 0.85 : 0.45}
                    />
                    {hOut > 0 && (
                      <rect
                        x={x}
                        y={108 - hOut}
                        width={barW}
                        height={hOut}
                        rx={3}
                        fill="var(--ok)"
                      />
                    )}
                    {showLabel && (
                      <text
                        x={x + barW / 2}
                        y={126}
                        textAnchor="middle"
                        fill="var(--muted)"
                        fontSize="9.5"
                        className="mono"
                      >
                        {b.label}
                      </text>
                    )}
                  </g>
                );
              })}
            </svg>
            <div className="usage-chart-legend">
              <span><i style={{ background: "var(--primary)" }} /> {zh ? "总 Token (含输入/缓存)" : "Total / Input"}</span>
              <span><i style={{ background: "var(--ok)" }} /> {zh ? "输出 Token" : "Output"}</span>
            </div>
          </div>
        )}
      </div>

      {/* Main Two-Column: Breakdown + Quotas | 3D Thermal Receipt */}
      <div className="two-col">
        <div className="card">
          <div className="card-head">
            <h2 className="card-title">{zh ? "供应商与模型消耗分布" : "Provider & Model Breakdown"}</h2>
            <span className="md-pill tabular-nums">{usage.byModel.length} {zh ? "模型" : "models"}</span>
          </div>

          {usage.cost.unpriced > 0 && (
            <div className="md-pill warn">{t(lang, "unpricedNote")}</div>
          )}

          {providerRows.length > 0 && (
            <div className="quota-grid">
              {providerRows.map((p) => (
                <div key={p.provider} style={{ display: "grid", gap: 4 }}>
                  <div className="host-row tabular-nums" style={{ fontSize: 11.5 }}>
                    <strong className="mono">{p.provider}</strong>
                    <span>
                      {fmtTokens(p.total)} · {p.requests} {zh ? "次" : "req"}
                    </span>
                  </div>
                  <div className="md-meter">
                    <i
                      className="ok"
                      style={{ width: `${Math.max(4, (p.total / maxProviderTokens) * 100)}%` }}
                    />
                  </div>
                </div>
              ))}
            </div>
          )}

          {usage.byModel.length === 0 ? (
            <div className="empty-box">{t(lang, "noUsage")}</div>
          ) : (
            <div className="quota-grid">
              {usage.byModel.slice(0, 8).map((m) => (
                <div key={m.model} style={{ display: "grid", gap: 4 }}>
                  <div className="host-row tabular-nums" style={{ fontSize: 11.5 }}>
                    <span className="mono">{m.model}</span>
                    <span>
                      {fmtTokens(m.totalTokens)} · {fmtMoney(m.costUsd, currency, cnyRate)}
                    </span>
                  </div>
                  <div className="md-meter">
                    <i
                      className="live"
                      style={{
                        background: "var(--primary)",
                        width: `${Math.max(4, (m.totalTokens / maxModelTokens) * 100)}%`,
                      }}
                    />
                  </div>
                </div>
              ))}
            </div>
          )}

          <div className="card-head" style={{ marginTop: 6 }}>
            <h3 className="card-title">{t(lang, "quotasTitle")}</h3>
            <span className="md-pill tabular-nums">{quotas.length}</span>
          </div>
          {quotas.length === 0 ? (
            <div className="empty-box">{t(lang, "noQuotas")}</div>
          ) : (
            <div className="quota-grid">
              {quotas.map((q) => (
                <div key={q.id} className="session-card">
                  <div className="session-top">
                    <strong>{q.name}</strong>
                    <span className="md-pill">{q.provider}</span>
                  </div>
                  {q.windows.map((w) => {
                    const pct = w.percent;
                    const cls =
                      pct === null
                        ? "off"
                        : pct >= 90
                        ? "bad"
                        : pct >= 70
                        ? "warn"
                        : "ok";
                    return (
                      <div key={w.name} style={{ display: "grid", gap: 4 }}>
                        <div className="host-row tabular-nums" style={{ fontSize: 11.5 }}>
                          <span>{w.name}</span>
                          <span>
                            {pct === null ? t(lang, "missingPct") : `${pct.toFixed(1)}%`}
                          </span>
                        </div>
                        <div className="md-meter">
                          <i className={cls} style={{ width: `${pct ?? 0}%` }} />
                        </div>
                      </div>
                    );
                  })}
                </div>
              ))}
            </div>
          )}
        </div>

        <Receipt3D
          hostLabel={snapshot?.state.hostLabel || "local"}
          usage={usage}
          quotas={quotas}
          sessionsTotal={sessionsTotal}
          sessionsRunning={sessionsRunning}
          theme={settings?.receiptTheme === "cyber" ? "cyber" : "thermal"}
          currency={currency}
          cnyRate={cnyRate}
          lang={lang}
          onThemeChange={(next) => {
            if (onUpdateSettings) void onUpdateSettings({ receiptTheme: next });
          }}
        />
      </div>

      {/* Intel Radar */}
      <div className="card">
        <div className="card-head">
          <h2 className="card-title">
            {zh ? "算力情报雷达（重置共识 · 简报 · 免费模型）" : "Intel Radar (Reset Consensus, Briefing & Free Deals)"}
          </h2>
          <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
            {intelResets?.offline && (
              <span className="md-pill warn">{zh ? "离线缓存" : "Offline Mode"}</span>
            )}
            <span className="md-pill tabular-nums">
              {zh ? "共识" : "Agreed"}: {intelResets?.agreedCount ?? 0} · {zh ? "免费" : "Free"}:{" "}
              {intelDeals?.freeCount ?? 0}
            </span>
            <button
              type="button"
              className="md-btn sm"
              disabled={!client || intelBusy}
              onClick={async () => {
                if (!client) return;
                setIntelBusy(true);
                try {
                  await client.refreshIntel();
                  await onRefresh();
                } catch (err) {
                  onNotice?.(err instanceof Error ? err.message : String(err));
                } finally {
                  setIntelBusy(false);
                }
              }}
            >
              {intelBusy ? "…" : t(lang, "refresh")}
            </button>
          </div>
        </div>
        <div className="settings-grid">
          {(intelResets?.providers ?? []).map((pr) => (
            <div key={pr.provider} className="switch-row">
              <div>
                <div style={{ fontWeight: 600 }}>{pr.label}</div>
                <div className="muted" style={{ fontSize: 11 }}>
                  {pr.latest?.title || pr.comparison?.note || pr.provider}
                </div>
              </div>
              <span className="md-pill">{pr.comparison?.consensus ?? "none"}</span>
            </div>
          ))}
        </div>
        {((intelBriefing?.hn.length ?? 0) > 0 || (intelDeals?.freeModels.length ?? 0) > 0) && (
          <div className="quota-grid">
            {(intelDeals?.freeModels ?? []).slice(0, 4).map((fm) => (
              <div key={fm.id} className="switch-row">
                <span className="mono">{fm.id}</span>
                <span className="md-pill ok">:free</span>
              </div>
            ))}
            {(intelBriefing?.hn ?? []).slice(0, 3).map((item) => (
              <div key={item.id} className="switch-row">
                <span>{item.title}</span>
                <span className="md-pill tabular-nums">
                  {item.points != null ? `${item.points} pts` : "—"}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
