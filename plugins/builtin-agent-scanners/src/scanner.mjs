/**
 * @fileoverview Read-only incremental session artifact scanner (strict honesty + zero provider config touch).
 */

import { existsSync, readdirSync, statSync } from "node:fs";
import { basename, join } from "node:path";
import { PHASES, validateUnifiedSession } from "@magpie-deck/contracts";
import { normalizeMtimeSession, readIncrementalTail } from "@magpie-deck/core";
import { getClientDescriptor } from "./catalog.mjs";

const FORBIDDEN_CONFIG_FILES = new Set([
  ".env",
  "settings.json",
  "settings.local.json",
  "auth.json",
  "config.toml",
  "providers.json",
  "credentials.json",
  "mcp.json",
]);

export function isForbiddenConfigArtifact(filePath) {
  const base = basename(String(filePath ?? "")).toLowerCase();
  return FORBIDDEN_CONFIG_FILES.has(base) || base.startsWith(".env.") || base.endsWith(".pem");
}

function parseLatestTranscriptPhase(lines, descriptor) {
  let phase = "idle";
  let title = descriptor.label;
  let projectPath = process.cwd();
  let seq;

  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    try {
      const obj = JSON.parse(trimmed);
      if (typeof obj.title === "string" && obj.title.trim()) title = obj.title.trim();
      if (typeof obj.projectPath === "string" && obj.projectPath.trim()) projectPath = obj.projectPath.trim();
      if (Number.isInteger(obj.seq) && obj.seq >= 0) seq = obj.seq;
      if (typeof obj.phase === "string" && PHASES.includes(obj.phase)) {
        phase = obj.phase;
      } else if (obj.type === "tool_use" || obj.type === "turn_start" || obj.event === "turn_start") {
        phase = "running";
      } else if (obj.type === "approval_request" || obj.type === "waiting_user" || obj.event === "waiting_user") {
        phase = "waiting";
      } else if (obj.type === "turn_end" || obj.event === "turn_end" || obj.event === "idle") {
        phase = "idle";
      }
    } catch {
      // Ignore partial or non-JSON log lines without crashing
    }
  }

  return { phase, title, projectPath, seq };
}

/**
 * Scan session artifacts in a directory read-only, maintaining incremental file cursors
 * and skipping all provider/credential configuration files.
 *
 * @param {{
 *   clientId: string,
 *   rootDir: string,
 *   environmentId: string,
 *   hostLabel?: string,
 *   cursors?: Map<string, object>,
 * }} opts
 */
export function scanClientDirectory({
  clientId,
  rootDir,
  environmentId,
  hostLabel = "local",
  cursors = new Map(),
}) {
  const descriptor = getClientDescriptor(clientId);
  if (!descriptor) {
    throw new Error(`Unknown client descriptor: ${clientId}`);
  }
  if (!rootDir || !existsSync(rootDir)) {
    return { sessions: [], skippedConfigFiles: [], cursors };
  }

  const sessions = [];
  const skippedConfigFiles = [];

  for (const entry of readdirSync(rootDir, { withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const fullPath = join(rootDir, entry.name);
    if (isForbiddenConfigArtifact(fullPath)) {
      skippedConfigFiles.push(entry.name);
      continue;
    }

    const stat = statSync(fullPath);
    const observedAt = Math.round(stat.mtimeMs || Date.now());
    const sessionId = `${clientId}:${entry.name}`;

    if (descriptor.stateSource === "mtime") {
      const mtimeSession = normalizeMtimeSession({
        id: sessionId,
        environmentId,
        hostLabel,
        client: descriptor.id,
        originMode: "attached-external",
        title: `${descriptor.label} (${entry.name})`,
        projectPath: rootDir,
        source: {
          kind: "mtime",
          verified: false,
          observedAt,
          rule: "mtime-fallback",
        },
      });
      const check = validateUnifiedSession(mtimeSession);
      if (check.ok) sessions.push(check.value);
      continue;
    }

    const prevCursor = cursors.get(fullPath) ?? null;
    const tail = readIncrementalTail(fullPath, prevCursor);
    cursors.set(fullPath, tail.cursor);

    const parsed = parseLatestTranscriptPhase(tail.lines, descriptor);
    const candidate = {
      id: sessionId,
      environmentId,
      hostLabel,
      client: descriptor.id,
      originMode: "attached-external",
      title: parsed.title,
      projectPath: parsed.projectPath,
      phase: parsed.phase,
      source: {
        kind: descriptor.stateSource,
        verified: descriptor.verified,
        observedAt,
        ...(parsed.seq !== undefined ? { seq: parsed.seq } : {}),
        rule: `${descriptor.id}-tail`,
      },
    };
    const checked = validateUnifiedSession(candidate);
    if (checked.ok) {
      sessions.push(checked.value);
    }
  }

  return { sessions, skippedConfigFiles, cursors };
}
