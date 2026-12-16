import React, { useEffect, useMemo, useRef, useState } from "react";
import type { ProviderQuotaEntry, UsageSummaryPayload } from "../lib/apiTypes";
import { t } from "../lib/i18n";

interface Receipt3DProps {
  hostLabel: string;
  usage: UsageSummaryPayload;
  quotas: ProviderQuotaEntry[];
  sessionsTotal: number;
  sessionsRunning: number;
  theme: "thermal" | "cyber";
  currency?: "USD" | "CNY";
  cnyRate?: number;
  lang: string;
  onThemeChange?: (next: "thermal" | "cyber") => void;
  onExportPng?: (dataUrl: string) => void;
}

function fmtTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

function fmtCurrency(usd: number | null, currency: "USD" | "CNY", cnyRate: number): string {
  if (usd === null || !Number.isFinite(usd)) return "—";
  if (currency === "CNY") {
    return `¥${(usd * cnyRate).toFixed(4)}`;
  }
  return `$${usd.toFixed(4)}`;
}

export const Receipt3D: React.FC<Receipt3DProps> = ({
  hostLabel,
  usage,
  quotas,
  sessionsTotal,
  sessionsRunning,
  theme,
  currency = "USD",
  cnyRate = 7.25,
  lang,
  onThemeChange,
  onExportPng,
}) => {
  const zh = lang !== "en";
  const paperRef = useRef<HTMLDivElement | null>(null);
  const [paperTheme, setPaperTheme] = useState<"thermal" | "cyber">(theme);
  const [copied, setCopied] = useState(false);
  const [exported, setExported] = useState(false);

  useEffect(() => {
    setPaperTheme(theme);
  }, [theme]);

  const printedAt = useMemo(
    () => new Date().toLocaleString(),
    [usage.period, usage.totals.total]
  );

  const topModels = useMemo(() => usage.byModel.slice(0, 5), [usage.byModel]);

  const rows = useMemo(() => {
    const costStr = fmtCurrency(usage.cost.usd, currency, cnyRate);
    const savedStr =
      usage.cost.cacheSavedUsd > 0
        ? `-${fmtCurrency(usage.cost.cacheSavedUsd, currency, cnyRate)}`
        : "—";
    const out: { left: string; right: string; emphasis?: boolean }[] = [
      { left: zh ? "节点 / HOST" : "HOST / NODE", right: hostLabel || "local" },
      {
        left: zh ? "会话状态" : "SESSIONS",
        right: zh
          ? `${sessionsRunning} 活跃 / ${sessionsTotal} 总计`
          : `${sessionsRunning} LIVE / ${sessionsTotal} TOTAL`,
      },
      {
        left: zh ? `请求数 (${usage.period.toUpperCase()})` : `REQUESTS (${usage.period.toUpperCase()})`,
        right: `${usage.totals.requests}`,
      },
      {
        left: zh ? "输入 / 输出 TOKEN" : "TOKENS IN / OUT",
        right: `${fmtTokens(usage.totals.input)} / ${fmtTokens(usage.totals.output)}`,
      },
      { left: zh ? "缓存命中 READ" : "CACHE READ", right: fmtTokens(usage.totals.cacheRead) },
      { left: zh ? "缓存节省" : "CACHE SAVED", right: savedStr },
      {
        left: zh ? "估算账单" : "ESTIMATED COST",
        right:
          usage.cost.unpriced > 0
            ? `${costStr} (+${usage.cost.unpriced} ${zh ? "未定价" : "unpriced"})`
            : costStr,
        emphasis: true,
      },
      { left: zh ? "已追踪额度源" : "QUOTAS TRACKED", right: `${quotas.length}` },
    ];
    return out;
  }, [hostLabel, quotas.length, sessionsRunning, sessionsTotal, usage, currency, cnyRate, zh]);

  const buildCanvasDataUrl = (): string => {
    const isCyber = paperTheme === "cyber";
    const scale = 2;
    const W = 380;
    const lineH = 22;
    const headerLines = 3;
    const totalLines =
      headerLines + rows.length + (topModels.length > 0 ? topModels.length + 2 : 0) + 5;
    const H = 74 + totalLines * lineH;

    const canvas = document.createElement("canvas");
    canvas.width = W * scale;
    canvas.height = H * scale;
    const ctx = canvas.getContext("2d");
    if (!ctx) return "";
    ctx.scale(scale, scale);

    ctx.fillStyle = isCyber ? "#070b14" : "#0f131b";
    ctx.fillRect(0, 0, W, H);

    const px = 14;
    const py = 14;
    const pw = W - 28;
    const ph = H - 28;

    ctx.fillStyle = isCyber ? "#111827" : "#faf7f0";
    ctx.fillRect(px, py, pw, ph);

    let y = py + 28;
    ctx.textAlign = "center";
    ctx.font = "700 13px monospace";
    ctx.fillStyle = isCyber ? "#f8fafc" : "#111827";
    ctx.fillText(
      zh ? "MAGPIE DECK · 鹊枢算力交接单" : "MAGPIE DECK · COMPUTE RECEIPT",
      W / 2,
      y
    );
    y += 18;
    ctx.font = "400 10px monospace";
    ctx.fillStyle = isCyber ? "#94a3b8" : "#6b7280";
    ctx.fillText(printedAt, W / 2, y);
    y += 16;

    const drawDash = () => {
      ctx.strokeStyle = isCyber ? "#334155" : "#cbd5e1";
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.moveTo(px + 14, y);
      ctx.lineTo(px + pw - 14, y);
      ctx.stroke();
      ctx.setLineDash([]);
      y += 16;
    };
    drawDash();

    for (const r of rows) {
      ctx.font = r.emphasis ? "700 11.5px monospace" : "400 11px monospace";
      ctx.fillStyle = isCyber ? "#e2e8f0" : "#111827";
      ctx.textAlign = "left";
      ctx.fillText(r.left, px + 14, y);
      ctx.textAlign = "right";
      ctx.fillText(r.right, px + pw - 14, y);
      y += lineH;
    }

    if (topModels.length > 0) {
      drawDash();
      ctx.font = "700 10.5px monospace";
      ctx.textAlign = "left";
      ctx.fillStyle = isCyber ? "#94a3b8" : "#4b5563";
      ctx.fillText(zh ? "模型消耗明细 TOP MODELS" : "TOP MODELS", px + 14, y);
      y += lineH;
      ctx.font = "400 10.5px monospace";
      ctx.fillStyle = isCyber ? "#e2e8f0" : "#111827";
      for (const m of topModels) {
        ctx.textAlign = "left";
        ctx.fillText(m.model.slice(0, 22), px + 14, y);
        ctx.textAlign = "right";
        ctx.fillText(
          `${fmtTokens(m.totalTokens)} · ${fmtCurrency(m.costUsd, currency, cnyRate)}`,
          px + pw - 14,
          y
        );
        y += lineH;
      }
    }

    drawDash();
    // Draw matching barcode strip on PNG canvas for 100% DOM/PNG parity
    const barStartX = px + 26;
    const barW = pw - 52;
    const step = barW / 36;
    for (let idx = 0; idx < 36; idx++) {
      const bw = ((idx * 7) % 3) + 1.2;
      ctx.fillStyle = isCyber
        ? idx % 3 === 0 ? "rgba(203,213,225,0.45)" : "rgba(203,213,225,0.88)"
        : idx % 3 === 0 ? "rgba(17,24,39,0.45)" : "rgba(17,24,39,0.88)";
      ctx.fillRect(barStartX + idx * step, y - 6, bw, 20);
    }
    y += 28;

    ctx.textAlign = "center";
    ctx.font = "700 10.5px monospace";
    ctx.fillStyle = isCyber ? "#34d399" : "#059669";
    ctx.fillText(
      zh ? "[ 诚实账本 · 零虚报定价 ]" : "[ HONEST LEDGER · ZERO FAKE PRICING ]",
      W / 2,
      y
    );

    return canvas.toDataURL("image/png");
  };

  const handleDownloadPng = () => {
    const dataUrl = buildCanvasDataUrl();
    if (!dataUrl) return;
    onExportPng?.(dataUrl);
    const a = document.createElement("a");
    a.href = dataUrl;
    a.download = `magpie-deck-receipt-${usage.period}.png`;
    a.click();
    setExported(true);
    setTimeout(() => setExported(false), 2000);
  };

  const handleCopyText = async () => {
    const title = zh ? "MAGPIE DECK · 鹊枢算力交接单" : "MAGPIE DECK · COMPUTE RECEIPT";
    const lines = [
      `${title} (${printedAt})`,
      "----------------------------------------",
      ...rows.map((r) => `${r.left}: ${r.right}`),
      ...(topModels.length > 0
        ? [
            "----------------------------------------",
            ...topModels.map(
              (m) =>
                `${m.model}: ${fmtTokens(m.totalTokens)} · ${fmtCurrency(m.costUsd, currency, cnyRate)}`
            ),
          ]
        : []),
    ];
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard blocked in headless mode
    }
  };

  const applyTilt = (rx: number, ry: number, px: number, py: number) => {
    const el = paperRef.current;
    if (!el) return;
    el.style.transform = `rotateX(${rx.toFixed(2)}deg) rotateY(${ry.toFixed(2)}deg)`;
    el.style.backgroundImage = `radial-gradient(circle at ${px.toFixed(1)}% ${py.toFixed(1)}%, rgba(255,255,255,0.14), transparent 55%)`;
  };

  return (
    <div className="card">
      <div className="card-head">
        <h3 className="card-title">{t(lang, "receiptTitle")}</h3>
        <div style={{ display: "flex", gap: 6 }}>
          <button
            type="button"
            className="md-btn sm"
            onClick={() => {
              const next = paperTheme === "thermal" ? "cyber" : "thermal";
              setPaperTheme(next);
              onThemeChange?.(next);
            }}
          >
            {paperTheme === "thermal" ? (zh ? "热敏纸" : "Thermal") : (zh ? "赛博暗纹" : "Cyber")}
          </button>
          <button type="button" className="md-btn sm" onClick={handleCopyText}>
            {copied ? t(lang, "copied") : t(lang, "copyText")}
          </button>
          <button type="button" className="md-btn sm primary" onClick={handleDownloadPng}>
            {exported ? (zh ? "已导出 PNG" : "Exported") : t(lang, "exportPng")}
          </button>
        </div>
      </div>

      <div
        className="receipt-stage"
        onMouseMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const x = ((e.clientX - rect.left) / rect.width) * 100;
          const y = ((e.clientY - rect.top) / rect.height) * 100;
          applyTilt(((y - 50) / 50) * -8, ((x - 50) / 50) * 10, x, y);
        }}
        onMouseLeave={() => applyTilt(0, 0, 50, 35)}
      >
        <div ref={paperRef} className={`receipt-paper ${paperTheme}`}>
          <div style={{ textAlign: "center", fontWeight: 700, fontSize: 12.5 }}>
            {zh ? "MAGPIE DECK · 鹊枢算力交接单" : "MAGPIE DECK · COMPUTE RECEIPT"}
          </div>
          <div style={{ textAlign: "center", opacity: 0.65, fontSize: 10 }}>{printedAt}</div>
          <div className="receipt-dash" />
          {rows.map((r) => (
            <div
              key={r.left}
              className="receipt-kv tabular"
              style={r.emphasis ? { fontWeight: 700, marginTop: 3 } : undefined}
            >
              <span>{r.left}</span>
              <span>{r.right}</span>
            </div>
          ))}
          {topModels.length > 0 && (
            <>
              <div className="receipt-dash" />
              <div style={{ fontSize: 10, fontWeight: 700, opacity: 0.7, marginBottom: 3 }}>
                {zh ? "模型消耗明细" : "TOP MODELS"}
              </div>
              {topModels.map((m) => (
                <div key={m.model} className="receipt-kv tabular" style={{ fontSize: 10.5 }}>
                  <span style={{ overflow: "hidden", textOverflow: "ellipsis", maxWidth: 160 }}>
                    {m.model}
                  </span>
                  <span>
                    {fmtTokens(m.totalTokens)} · {fmtCurrency(m.costUsd, currency, cnyRate)}
                  </span>
                </div>
              ))}
            </>
          )}
          {usage.cost.unpriced > 0 && (
            <div style={{ marginTop: 6, fontSize: 10, color: "#d97706" }}>
              * {t(lang, "unpricedNote")}
            </div>
          )}
          <div className="receipt-dash" />
          <svg viewBox="0 0 220 24" width="100%" height={24} aria-hidden="true">
            {Array.from({ length: 34 }, (_, idx) => {
              const x = 6 + idx * 6.2;
              const w = ((idx * 7) % 3) + 1.2;
              return (
                <rect
                  key={idx}
                  x={x}
                  y={2}
                  width={w}
                  height={20}
                  fill={paperTheme === "cyber" ? "#cbd5e1" : "#111827"}
                  opacity={idx % 3 === 0 ? 0.45 : 0.85}
                />
              );
            })}
          </svg>
        </div>
      </div>
    </div>
  );
};
