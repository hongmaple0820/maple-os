import React, { useMemo, useState } from "react";
import type { ProviderQuotaEntry, UsageSummaryPayload } from "../lib/apiTypes";
import { t } from "../lib/i18n";

interface Receipt3DProps {
  hostLabel: string;
  usage: UsageSummaryPayload;
  quotas: ProviderQuotaEntry[];
  sessionsTotal: number;
  sessionsRunning: number;
  theme: "thermal" | "cyber";
  lang: string;
  onExportPng?: (dataUrl: string) => void;
}

function fmtTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

function fmtUsd(usd: number | null): string {
  if (usd === null || !Number.isFinite(usd)) return "—";
  return `$${usd.toFixed(4)}`;
}

export const Receipt3D: React.FC<Receipt3DProps> = ({
  hostLabel,
  usage,
  quotas,
  sessionsTotal,
  sessionsRunning,
  theme,
  lang,
  onExportPng,
}) => {
  const [tilt, setTilt] = useState({ rx: 0, ry: 0, px: 50, py: 35 });
  const [paperTheme, setPaperTheme] = useState<"thermal" | "cyber">(theme);
  const [copied, setCopied] = useState(false);

  const printedAt = useMemo(() => new Date().toLocaleString(), [usage.period, usage.totals.total]);

  const rows = useMemo(() => {
    const out: { left: string; right: string; emphasis?: boolean }[] = [
      { left: `HOST / NODE`, right: hostLabel || "local" },
      { left: `SESSIONS`, right: `${sessionsRunning} LIVE / ${sessionsTotal} TOTAL` },
      { left: `REQUESTS (${usage.period.toUpperCase()})`, right: `${usage.totals.requests}` },
      { left: `TOKENS IN / OUT`, right: `${fmtTokens(usage.totals.input)} / ${fmtTokens(usage.totals.output)}` },
      { left: `CACHE READ`, right: fmtTokens(usage.totals.cacheRead) },
      { left: `CACHE SAVED`, right: usage.cost.cacheSavedUsd > 0 ? `-$${usage.cost.cacheSavedUsd.toFixed(4)}` : "—" },
      {
        left: `ESTIMATED COST`,
        right: usage.cost.unpriced > 0 ? `${fmtUsd(usage.cost.usd)} (+${usage.cost.unpriced} unpriced)` : fmtUsd(usage.cost.usd),
        emphasis: true,
      },
      { left: `QUOTAS TRACKED`, right: `${quotas.length}` },
    ];
    return out;
  }, [hostLabel, quotas.length, sessionsRunning, sessionsTotal, usage]);

  const buildCanvasDataUrl = (): string => {
    const isCyber = paperTheme === "cyber";
    const scale = 2;
    const W = 368;
    const lineH = 22;
    const headerLines = 3;
    const topModels = usage.byModel.slice(0, 5);
    const totalLines = headerLines + rows.length + (topModels.length > 0 ? topModels.length + 2 : 0) + 4;
    const H = 64 + totalLines * lineH;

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
    ctx.fillText("MAGPIE DECK · 鹊枢算力交接单", W / 2, y);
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
      ctx.fillText("TOP MODELS", px + 14, y);
      y += lineH;
      ctx.font = "400 10.5px monospace";
      for (const m of topModels) {
        ctx.textAlign = "left";
        ctx.fillText(m.model.slice(0, 22), px + 14, y);
        ctx.textAlign = "right";
        ctx.fillText(`${fmtTokens(m.totalTokens)} · ${fmtUsd(m.costUsd)}`, px + pw - 14, y);
        y += lineH;
      }
    }

    drawDash();
    ctx.textAlign = "center";
    ctx.font = "700 11px monospace";
    ctx.fillStyle = isCyber ? "#34d399" : "#059669";
    ctx.fillText("[ HONEST LEDGER · ZERO FAKE PRICING ]", W / 2, y + 6);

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
  };

  const handleCopyText = async () => {
    const lines = [
      `MAGPIE DECK · 鹊枢算力交接单 (${printedAt})`,
      "----------------------------------------",
      ...rows.map((r) => `${r.left}: ${r.right}`),
    ];
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard blocked in headless mode
    }
  };

  return (
    <div className="card">
      <div className="card-head">
        <h3 className="card-title">{t(lang, "receiptTitle")}</h3>
        <div style={{ display: "flex", gap: 6 }}>
          <button
            type="button"
            className="md-btn sm"
            onClick={() => setPaperTheme(paperTheme === "thermal" ? "cyber" : "thermal")}
          >
            {paperTheme === "thermal" ? "Thermal" : "Cyber"}
          </button>
          <button type="button" className="md-btn sm" onClick={handleCopyText}>
            {copied ? t(lang, "copied") : t(lang, "copyText")}
          </button>
          <button type="button" className="md-btn sm primary" onClick={handleDownloadPng}>
            {t(lang, "exportPng")}
          </button>
        </div>
      </div>

      <div
        className="receipt-stage"
        onMouseMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const x = ((e.clientX - rect.left) / rect.width) * 100;
          const y = ((e.clientY - rect.top) / rect.height) * 100;
          setTilt({
            rx: ((y - 50) / 50) * -8,
            ry: ((x - 50) / 50) * 10,
            px: x,
            py: y,
          });
        }}
        onMouseLeave={() => setTilt({ rx: 0, ry: 0, px: 50, py: 35 })}
      >
        <div
          className={`receipt-paper ${paperTheme}`}
          style={{
            transform: `rotateX(${tilt.rx}deg) rotateY(${tilt.ry}deg)`,
            backgroundImage: `radial-gradient(circle at ${tilt.px}% ${tilt.py}%, rgba(255,255,255,0.12), transparent 55%)`,
          }}
        >
          <div style={{ textAlign: "center", fontWeight: 700, fontSize: 12.5 }}>
            MAGPIE DECK · 鹊枢算力交接单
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
