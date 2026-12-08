/**
 * @fileoverview Atomic daemon.lock & daemon.token lifecycle management for @magpie-deck/daemon.
 */

import { createHash, randomBytes } from "node:crypto";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import { validateDaemonLock } from "@magpie-deck/contracts";

export const DEFAULT_DAEMON_CAPABILITIES = Object.freeze([
  "truth-v2",
  "approval-fence",
  "usage-ledger",
  "mesh-p2p",
  "plugin-host",
  "mcp-proxy-10",
]);

/**
 * Error thrown when an active Magpie Deck daemon already holds `daemon.lock`.
 */
export class DaemonAlreadyRunningError extends Error {
  /**
   * @param {object} lock
   */
  constructor(lock) {
    super(`Magpie Deck daemon is already running (pid=${lock?.pid}, httpPort=${lock?.httpPort})`);
    this.name = "DaemonAlreadyRunningError";
    this.code = "DAEMON_ALREADY_RUNNING";
    this.lock = lock;
  }
}

/**
 * Resolve isolated Magpie Deck home directory.
 * Precedence: `homeDirOverride` -> `process.env.MAGPIE_DECK_HOME` -> `~/.magpie-deck`.
 * @param {string} [homeDirOverride]
 * @returns {string}
 */
export function resolveDeckHome(homeDirOverride) {
  if (typeof homeDirOverride === "string" && homeDirOverride.trim().length > 0) {
    return path.resolve(homeDirOverride.trim());
  }
  const envHome = process.env.MAGPIE_DECK_HOME;
  if (typeof envHome === "string" && envHome.trim().length > 0) {
    return path.resolve(envHome.trim());
  }
  return path.join(os.homedir(), ".magpie-deck");
}

/**
 * Compute lowercase hex SHA-256 digest of a UTF-8 string.
 * @param {string} value
 * @returns {string}
 */
export function sha256Hex(value) {
  return createHash("sha256").update(String(value), "utf8").digest("hex");
}

/**
 * Check whether a process ID is currently alive using signal 0.
 * Handles `ESRCH` -> `false`, `EPERM` -> `true`.
 * @param {unknown} pid
 * @returns {boolean}
 */
export function isPidAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    if (err && err.code === "EPERM") return true;
    if (err && err.code === "ESRCH") return false;
    return false;
  }
}

function getLockPaths(homeDir) {
  const resolved = resolveDeckHome(homeDir);
  return {
    homeDir: resolved,
    lockPath: path.join(resolved, "daemon.lock"),
    tokenPath: path.join(resolved, "daemon.token"),
  };
}

function atomicWriteFile(targetPath, content, mode = 0o600) {
  const dir = path.dirname(targetPath);
  mkdirSync(dir, { recursive: true });
  const tmpPath = `${targetPath}.tmp-${process.pid}-${randomBytes(4).toString("hex")}`;
  writeFileSync(tmpPath, content, { encoding: "utf8", mode });
  try {
    chmodSync(tmpPath, mode);
  } catch {
    /* chmod best-effort on Windows */
  }
  renameSync(tmpPath, targetPath);
  try {
    chmodSync(targetPath, mode);
  } catch {
    /* chmod best-effort on Windows */
  }
}

/**
 * Read and validate `daemon.lock` from `homeDir` (or null if missing/corrupt/invalid).
 * @param {string} [homeDir]
 * @returns {object | null}
 */
export function readDaemonLock(homeDir) {
  const { lockPath } = getLockPaths(homeDir);
  if (!existsSync(lockPath)) return null;
  try {
    const raw = readFileSync(lockPath, "utf8");
    const parsed = JSON.parse(raw);
    const check = validateDaemonLock(parsed);
    return check.ok ? check.value : null;
  } catch {
    return null;
  }
}

/**
 * Read local IPC bearer token from `daemon.token` (or null if absent).
 * @param {string} [homeDir]
 * @returns {string | null}
 */
export function readDaemonToken(homeDir) {
  const { tokenPath } = getLockPaths(homeDir);
  if (!existsSync(tokenPath)) return null;
  try {
    const token = readFileSync(tokenPath, "utf8").trim();
    return token.length > 0 ? token : null;
  } catch {
    return null;
  }
}

/**
 * Default local IPC pipe/socket identifier for lock metadata.
 * @param {string} homeDir
 * @param {number} [pid=process.pid]
 * @returns {string}
 */
export function defaultIpcPipe(homeDir, pid = process.pid) {
  if (process.platform === "win32") {
    const tag = sha256Hex(resolveDeckHome(homeDir)).slice(0, 12);
    return `\\\\.\\pipe\\magpie-deck-${tag}-${pid}`;
  }
  return path.join(resolveDeckHome(homeDir), "daemon.sock");
}

/**
 * Acquire `daemon.lock` atomically, recovering stale locks from dead PIDs or corrupt JSON
 * and rejecting dual-start when a live daemon already owns the lock.
 *
 * @param {{
 *   homeDir?: string,
 *   lockData: {
 *     pid?: number,
 *     environmentId: string,
 *     hostName?: string,
 *     httpPort: number,
 *     wsPort?: number,
 *     ipcPipe?: string,
 *     capabilities?: string[],
 *     startedAt?: number,
 *   },
 *   token?: string,
 * }} options
 */
export function acquireDaemonLock({ homeDir, lockData, token } = {}) {
  const paths = getLockPaths(homeDir);
  mkdirSync(paths.homeDir, { recursive: true });

  let staleCleaned = false;
  if (existsSync(paths.lockPath)) {
    let existing = null;
    try {
      const parsed = JSON.parse(readFileSync(paths.lockPath, "utf8"));
      const valid = validateDaemonLock(parsed);
      if (valid.ok) existing = valid.value;
    } catch {
      existing = null;
    }

    if (existing && isPidAlive(existing.pid)) {
      throw new DaemonAlreadyRunningError(existing);
    }

    // Stale lock (dead PID or corrupt/invalid JSON) -> clean up
    try {
      unlinkSync(paths.lockPath);
      staleCleaned = true;
    } catch {
      /* ignore if concurrently unlinked */
    }
  }

  const effectiveToken =
    typeof token === "string" && token.trim().length > 0
      ? token.trim()
      : randomBytes(32).toString("hex");

  const pid = lockData?.pid ?? process.pid;
  const payload = {
    version: 1,
    pid,
    environmentId: lockData?.environmentId,
    hostName: lockData?.hostName ?? (os.hostname() || "localhost"),
    httpPort: lockData?.httpPort ?? 0,
    wsPort: lockData?.wsPort ?? 0,
    ipcPipe: lockData?.ipcPipe ?? defaultIpcPipe(paths.homeDir, pid),
    tokenHash: `sha256:${sha256Hex(effectiveToken)}`,
    capabilities: Array.isArray(lockData?.capabilities)
      ? [...lockData.capabilities]
      : [...DEFAULT_DAEMON_CAPABILITIES],
    startedAt: lockData?.startedAt ?? Date.now(),
  };

  const validated = validateDaemonLock(payload);
  if (!validated.ok) {
    throw new Error(`Invalid daemon.lock payload: ${validated.errors.join("; ")}`);
  }

  // Write token first so readers observing daemon.lock always find matching daemon.token
  atomicWriteFile(paths.tokenPath, `${effectiveToken}\n`, 0o600);
  atomicWriteFile(paths.lockPath, `${JSON.stringify(validated.value, null, 2)}\n`, 0o600);

  return {
    homeDir: paths.homeDir,
    lockPath: paths.lockPath,
    tokenPath: paths.tokenPath,
    token: effectiveToken,
    lock: validated.value,
    staleCleaned,
  };
}

/**
 * Release `daemon.lock` cleanly if owned by `pid` (or unconditionally when `pid` is omitted).
 * @param {string} [homeDir]
 * @param {number} [pid]
 * @returns {boolean}
 */
export function releaseDaemonLock(homeDir, pid) {
  const paths = getLockPaths(homeDir);
  if (!existsSync(paths.lockPath)) return false;

  if (pid !== undefined) {
    const existing = readDaemonLock(paths.homeDir);
    if (existing && existing.pid !== pid) {
      return false;
    }
  }

  let removed = false;
  try {
    unlinkSync(paths.lockPath);
    removed = true;
  } catch {
    removed = false;
  }
  return removed;
}
