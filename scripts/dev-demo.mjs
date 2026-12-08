#!/usr/bin/env node
/**
 * @fileoverview Interactive local trial launcher for Magpie Deck (鹊枢).
 * Starts magpie-deckd with honest multi-agent telemetry, pending low+critical asks,
 * quotas, PaperPlane stage collaboration, Mesh QR pairing URL, and IM bind code.
 *
 * Usage:
 *   node scripts/dev-demo.mjs [--port 3477] [--locale zh] [--home <dir>] [--launch-stage] [--write-info <file>]
 */

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import os, { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { startDaemon } from "../apps/daemon/src/index.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(HERE, "..");

function parseArgs(argv = process.argv.slice(2)) {
  const opts = {
    host: "127.0.0.1",
    port: 3477,
    locale: "zh",
    homeDir: "",
    launchStage: false,
    openCockpit: false,
    writeInfo: "",
  };
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === "--host" && argv[i + 1]) opts.host = argv[++i];
    else if (a.startsWith("--host=")) opts.host = a.slice(7);
    else if (a === "--port" && argv[i + 1]) opts.port = Number(argv[++i]);
    else if (a.startsWith("--port=")) opts.port = Number(a.slice(7));
    else if (a === "--locale" && argv[i + 1]) opts.locale = argv[++i];
    else if (a.startsWith("--locale=")) opts.locale = a.slice(9);
    else if (a === "--home" && argv[i + 1]) opts.homeDir = argv[++i];
    else if (a.startsWith("--home=")) opts.homeDir = a.slice(7);
    else if (a === "--launch-stage") opts.launchStage = true;
    else if (a === "--open-cockpit" || a === "--cockpit") opts.openCockpit = true;
    else if (a === "--write-info" && argv[i + 1]) opts.writeInfo = argv[++i];
    else if (a.startsWith("--write-info=")) opts.writeInfo = a.slice(13);
  }
  return opts;
}

function collectMobileConnectUrls(port, token, boundHost) {
  const urls = [];
  const seen = new Set();
  if (boundHost === "0.0.0.0" || boundHost === "::") {
    for (const [iface, entries] of Object.entries(os.networkInterfaces())) {
      if (!Array.isArray(entries)) continue;
      for (const entry of entries) {
        if (!entry || entry.internal) continue;
        if (entry.family !== "IPv4" && entry.family !== 4) continue;
        const ip = entry.address;
        if (!ip || ip.startsWith("127.") || ip.startsWith("169.254.") || seen.has(ip)) continue;
        seen.add(ip);
        const parts = ip.split(".").map(Number);
        const isTs = parts[0] === 100 && parts[1] >= 64 && parts[1] <= 127;
        urls.push({
          kind: isTs ? "tailscale" : "lan",
          iface,
          ip,
          cockpitUrl: `http://${ip}:${port}/#token=${token}`,
        });
      }
    }
    urls.sort((a, b) => (a.kind === b.kind ? a.ip.localeCompare(b.ip) : a.kind === "tailscale" ? -1 : 1));
  }
  urls.push({
    kind: "adb",
    iface: "loopback",
    ip: "127.0.0.1",
    cockpitUrl: `http://127.0.0.1:${port}/#token=${token}`,
  });
  return urls;
}

const opts = parseArgs();
const ephemeralHome = !opts.homeDir;
const homeDir = resolve(opts.homeDir || join(tmpdir(), `magpie-deck-demo-${process.pid}`));
mkdirSync(homeDir, { recursive: true });

const now = Date.now();
writeFileSync(
  join(homeDir, "quotas.json"),
  JSON.stringify([
    { provider: "claude", accountId: "demo-main", sourceKind: "local-direct", observedAt: now, remainingPct: 72, label: "Claude Pro" },
    { provider: "codex", accountId: "demo-work", sourceKind: "local-direct", observedAt: now, remainingPct: 18, label: "Codex Plus" },
    { provider: "gemini", accountId: "demo-dev", sourceKind: "local-direct", observedAt: now, remainingPct: 91, label: "Gemini AI Ultra" },
  ], null, 2),
  "utf8",
);

const daemon = await startDaemon({
  homeDir,
  host: opts.host,
  port: Number.isInteger(opts.port) && opts.port >= 0 ? opts.port : 3477,
  locale: opts.locale,
  priceBook: {
    "anthropic/claude-sonnet-4": { inputPer1M: 3.0, outputPer1M: 15.0, cacheReadPer1M: 0.3 },
    "openai/gpt-5-codex": { inputPer1M: 2.5, outputPer1M: 10.0, cacheReadPer1M: 0.25 },
  },
});

const localHttpBase = `http://127.0.0.1:${daemon.port}`;

const envId = daemon.environmentId;
const demoSessions = [
  {
    id: "demo-claude",
    environmentId: envId,
    hostLabel: "Dev-Win11",
    client: "claude-code",
    originMode: "managed-deck",
    title: "Refactor Mesh Auth Guard",
    projectPath: REPO_ROOT,
    phase: "running",
    source: { kind: "events", verified: true, seq: 12, observedAt: now },
  },
  {
    id: "demo-codex",
    environmentId: envId,
    hostLabel: "Dev-Win11",
    client: "codex",
    originMode: "attached-external",
    title: "Release Packaging Audit",
    projectPath: REPO_ROOT,
    phase: "waiting",
    source: { kind: "transcript", verified: true, seq: 8, observedAt: now - 1500 },
  },
  {
    id: "demo-antigravity",
    environmentId: envId,
    hostLabel: "MacBook-M4",
    client: "antigravity",
    originMode: "attached-external",
    title: "UI Visual Regression",
    projectPath: REPO_ROOT,
    phase: "running",
    source: { kind: "events", verified: true, seq: 19, observedAt: now - 3000 },
  },
  {
    id: "demo-opencode",
    environmentId: envId,
    hostLabel: "MacBook-M4",
    client: "opencode",
    originMode: "attached-external",
    title: "Android Bridge Docs",
    projectPath: REPO_ROOT,
    phase: "idle",
    source: { kind: "events", verified: true, seq: 5, observedAt: now - 8000 },
  },
  {
    id: "demo-aider-mtime",
    environmentId: envId,
    hostLabel: "Dev-Win11",
    client: "aider",
    originMode: "attached-external",
    title: "Legacy script helper",
    projectPath: REPO_ROOT,
    phase: "unknown",
    source: { kind: "mtime", verified: false, observedAt: now - 12000 },
    unknown: { reason: "no-truth-source" },
  },
];

const authHeaders = {
  Authorization: `Bearer ${daemon.token}`,
  "Content-Type": "application/json",
};

for (const s of demoSessions) {
  await fetch(`${localHttpBase}/api/sessions`, {
    method: "POST",
    headers: authHeaders,
    body: JSON.stringify(s),
  });
}

await fetch(`${localHttpBase}/api/usage`, {
  method: "POST",
  headers: authHeaders,
  body: JSON.stringify({
    sessionId: "demo-claude",
    provider: "anthropic",
    model: "claude-sonnet-4",
    tokensIn: 48_000,
    tokensOut: 12_500,
    cacheRead: 32_000,
    priceSnapAt: new Date(now).toISOString(),
    observedAt: now,
  }),
});
await fetch(`${localHttpBase}/api/usage`, {
  method: "POST",
  headers: authHeaders,
  body: JSON.stringify({
    sessionId: "demo-codex",
    provider: "openai",
    model: "gpt-5-codex",
    tokensIn: 24_000,
    tokensOut: 7_200,
    cacheRead: 10_000,
    priceSnapAt: new Date(now).toISOString(),
    observedAt: now,
  }),
});

const lowAskRes = await fetch(`${localHttpBase}/api/approvals`, {
  method: "POST",
  headers: authHeaders,
  body: JSON.stringify({
    askId: "ask_demo_low",
    sessionId: "demo-codex",
    environmentId: envId,
    kind: "approval",
    toolName: "run_command",
    summary: "npm test",
    rawArguments: "npm test",
    now: now - 1000,
  }),
}).then((r) => r.json());
const lowAsk = lowAskRes.ask;

const critAskRes = await fetch(`${localHttpBase}/api/approvals`, {
  method: "POST",
  headers: authHeaders,
  body: JSON.stringify({
    askId: "ask_demo_crit",
    sessionId: "demo-codex",
    environmentId: envId,
    kind: "approval",
    toolName: "run_command",
    summary: "Clean dist & build cache",
    rawArguments: '{"command":"rm -rf dist"}',
    now,
  }),
}).then((r) => r.json());
const critAsk = critAskRes.ask;

await fetch(`${localHttpBase}/api/mcp/send_message`, {
  method: "POST",
  headers: authHeaders,
  body: JSON.stringify({
    to: "demo-antigravity",
    text: "Handing off multi-wearable verification checklist.",
  }),
});

const pairRes = await fetch(`${localHttpBase}/api/mesh/pair`, {
  method: "POST",
  headers: { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" },
  body: JSON.stringify({ baseUrl: localHttpBase, allowLoopback: true }),
}).then((r) => r.json());

const imCodeRes = await fetch(`${localHttpBase}/api/im/bind-code`, {
  method: "POST",
  headers: { Authorization: `Bearer ${daemon.token}`, "Content-Type": "application/json" },
  body: JSON.stringify({ channel: "wecom" }),
}).then((r) => r.json());

const mobileUrls = collectMobileConnectUrls(daemon.port, daemon.token, opts.host);
const info = {
  pid: process.pid,
  homeDir,
  environmentId: envId,
  host: opts.host,
  port: daemon.port,
  baseUrl: localHttpBase,
  token: daemon.token,
  cockpitUrl: `${localHttpBase}/#token=${daemon.token}`,
  stageUrl: `${localHttpBase}/stage.html#token=${daemon.token}`,
  obsUrl: `${localHttpBase}/stage/obs#token=${daemon.token}`,
  mobileUrls,
  pairingUrl: pairRes.pairingUrl,
  imBindCommand: imCodeRes.commandHint,
  asks: [
    { askId: lowAsk.askId, riskLevel: lowAsk.riskLevel, fenceToken: lowAsk.fenceToken },
    { askId: critAsk.askId, riskLevel: critAsk.riskLevel, fenceToken: critAsk.fenceToken },
  ],
};

if (opts.writeInfo) {
  const outPath = resolve(opts.writeInfo);
  mkdirSync(dirname(outPath), { recursive: true });
  writeFileSync(outPath, `${JSON.stringify(info, null, 2)}\n`, "utf8");
}

let stageProc = null;
if (opts.launchStage) {
  const exe = join(REPO_ROOT, "apps", "desktop-rust", "target", "release", process.platform === "win32" ? "magpie-deck-stage.exe" : "magpie-deck-stage");
  if (existsSync(exe)) {
    const stageArgs = ["--port", String(daemon.port), "--token", daemon.token];
    if (opts.openCockpit) stageArgs.push("--open-cockpit");
    stageProc = spawn(exe, stageArgs, {
      env: { ...process.env, MAGPIE_DECK_HOME: homeDir },
      stdio: "inherit",
    });
  }
}

console.log([
  "",
  "==============================================================",
  "  鹊枢 · Magpie Deck Live Demo Ready",
  "==============================================================",
  `  Bind Host    : ${opts.host}:${daemon.port}`,
  `  Cockpit UI   : ${info.cockpitUrl}`,
  `  Pet Stage    : ${info.stageUrl}`,
  `  OBS Theater  : ${info.obsUrl}`,
  ...mobileUrls.map((m) => `  Mobile (${m.kind.toUpperCase()}) : ${m.cockpitUrl}`),
  `  ADB Reverse  : adb reverse tcp:${daemon.port} tcp:${daemon.port}`,
  `  IM Bind Cmd  : ${info.imBindCommand} (WeCom / QQ / Bilibili DM)`,
  `  Mesh Pairing : ${info.pairingUrl}`,
  "==============================================================",
  "Press Ctrl+C to stop demo daemon.",
].join("\n"));

async function shutdown() {
  try {
    stageProc?.kill();
  } catch { /* ignore */ }
  await daemon.stop();
  if (ephemeralHome) {
    rmSync(homeDir, { recursive: true, force: true });
  }
  process.exit(0);
}

process.once("SIGINT", shutdown);
process.once("SIGTERM", shutdown);
