const SLOT_CSP_META = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'" />`;

export function injectStrictSlotCsp(html: string): string {
  if (/<head[^>]*>/i.test(html)) {
    return html.replace(/<head[^>]*>/i, (m) => `${m}\n${SLOT_CSP_META}`);
  }
  return `${SLOT_CSP_META}\n${html}`;
}

export function fmtTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

export function fmtUsd(usd: number | null | undefined): string {
  if (usd === null || usd === undefined || !Number.isFinite(usd)) return "—";
  return `$${usd.toFixed(4)}`;
}

export function phaseBadgeClass(phase: string): string {
  if (phase === "running") return "md-pill live";
  if (phase === "waiting") return "md-pill warn";
  if (phase === "idle") return "md-pill ok";
  return "md-pill";
}

export function riskBadgeClass(risk: string): string {
  if (risk === "high" || risk === "critical") return "md-pill bad";
  if (risk === "medium") return "md-pill warn";
  return "md-pill ok";
}

export function fmtClientLabel(client: string): string {
  const key = client.trim().toLowerCase();
  const map: Record<string, string> = {
    claude: "Claude",
    "claude-code": "Claude Code",
    codex: "Codex",
    dsh: "DeepSeek",
    deepseek: "DeepSeek",
    "deepseek-harness": "DeepSeek",
    antigravity: "Antigravity",
    opencode: "OpenCode",
    gemini: "Gemini",
    pip: "Pip",
  };
  if (map[key]) return map[key];
  if (!key) return "Agent";
  return key.charAt(0).toUpperCase() + key.slice(1);
}

export function fmtRelativeTime(tsMs: number, lang: string): string {
  if (!tsMs || !Number.isFinite(tsMs)) return "—";
  const diffSec = Math.max(0, Math.floor((Date.now() - tsMs) / 1000));
  if (diffSec < 60) return lang === "zh" ? `${diffSec}s 前` : `${diffSec}s ago`;
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return lang === "zh" ? `${diffMin}m 前` : `${diffMin}m ago`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return lang === "zh" ? `${diffHr}h 前` : `${diffHr}h ago`;
  const diffDay = Math.floor(diffHr / 24);
  return lang === "zh" ? `${diffDay}d 前` : `${diffDay}d ago`;
}
