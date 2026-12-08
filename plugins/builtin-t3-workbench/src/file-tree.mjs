/**
 * @fileoverview Safe workspace file tree traversal and bounded line-range reader.
 * Strictly prevents path traversal and symlink escapes outside `rootDir`.
 */

import { lstatSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import { isAbsolute, join, relative, resolve, sep } from "node:path";

const DEFAULT_IGNORED_DIRS = new Set([
  ".git",
  "node_modules",
  "target",
  ".magpie-worktrees",
  "dist",
  ".next",
]);

const MAX_READ_BYTES = 2 * 1024 * 1024; // 2 MiB hard cap

function ensureWithinRoot(rootReal, candidateReal) {
  const rel = relative(rootReal, candidateReal);
  if (rel === "") return true;
  if (rel.startsWith("..") || isAbsolute(rel)) {
    return false;
  }
  return true;
}

/**
 * List workspace tree entries bounded by depth and entry count.
 * @param {string} rootDir
 * @param {{ maxDepth?: number, maxEntries?: number, ignoredDirs?: Set<string> }} [options]
 */
export function listWorkspaceTree(
  rootDir,
  { maxDepth = 5, maxEntries = 500, ignoredDirs = DEFAULT_IGNORED_DIRS } = {},
) {
  if (typeof rootDir !== "string" || rootDir.trim().length === 0) {
    throw new TypeError("listWorkspaceTree requires a non-empty rootDir");
  }
  const rootReal = realpathSync(rootDir);
  const entries = [];
  let truncated = false;

  function walk(currentDir, depth) {
    if (entries.length >= maxEntries) {
      truncated = true;
      return;
    }
    if (depth > maxDepth) {
      return;
    }

    const dirItems = readdirSync(currentDir, { withFileTypes: true }).sort((a, b) => {
      if (a.isDirectory() !== b.isDirectory()) return a.isDirectory() ? -1 : 1;
      return a.name.localeCompare(b.name);
    });

    for (const item of dirItems) {
      if (entries.length >= maxEntries) {
        truncated = true;
        return;
      }
      if (item.isDirectory() && ignoredDirs.has(item.name)) {
        continue;
      }
      const fullPath = join(currentDir, item.name);
      let realItem;
      try {
        realItem = realpathSync(fullPath);
      } catch {
        continue;
      }
      if (!ensureWithinRoot(rootReal, realItem)) {
        continue;
      }

      const relPath = relative(rootReal, fullPath).split(sep).join("/");
      const stat = lstatSync(fullPath);
      const kind = item.isDirectory() ? "dir" : "file";
      entries.push({
        path: relPath,
        name: item.name,
        kind,
        depth,
        sizeBytes: kind === "file" ? stat.size : 0,
      });

      if (kind === "dir" && depth < maxDepth) {
        walk(fullPath, depth + 1);
      }
    }
  }

  walk(rootReal, 1);
  return {
    root: rootReal,
    entries,
    truncated,
    totalReturned: entries.length,
  };
}

/**
 * Safely read a bounded slice of lines from a workspace file.
 * @param {string} rootDir
 * @param {string} relPath
 * @param {{ startLine?: number, maxLines?: number }} [options]
 */
export function readWorkspaceFile(rootDir, relPath, { startLine = 1, maxLines = 200 } = {}) {
  if (typeof rootDir !== "string" || rootDir.trim().length === 0) {
    throw new TypeError("readWorkspaceFile requires rootDir");
  }
  if (typeof relPath !== "string" || relPath.trim().length === 0) {
    const err = new Error("Relative file path is required");
    err.code = "INVALID_PATH";
    throw err;
  }
  if (isAbsolute(relPath) || relPath.includes("\0")) {
    const err = new Error("Path traversal or absolute path is forbidden");
    err.code = "PATH_TRAVERSAL";
    throw err;
  }

  const rootReal = realpathSync(rootDir);
  const candidate = resolve(rootReal, relPath);
  if (!ensureWithinRoot(rootReal, candidate)) {
    const err = new Error(`Path escapes workspace root: ${relPath}`);
    err.code = "PATH_TRAVERSAL";
    throw err;
  }

  const targetReal = realpathSync(candidate);
  if (!ensureWithinRoot(rootReal, targetReal)) {
    const err = new Error(`Symlink escapes workspace root: ${relPath}`);
    err.code = "PATH_TRAVERSAL";
    throw err;
  }

  const stat = lstatSync(targetReal);
  if (!stat.isFile()) {
    const err = new Error(`Target is not a regular file: ${relPath}`);
    err.code = "NOT_A_FILE";
    throw err;
  }
  if (stat.size > MAX_READ_BYTES) {
    const err = new Error(`File exceeds ${MAX_READ_BYTES} bytes limit`);
    err.code = "FILE_TOO_LARGE";
    throw err;
  }

  const rawBuf = readFileSync(targetReal);
  const sampleLen = Math.min(rawBuf.length, 4096);
  for (let i = 0; i < sampleLen; i += 1) {
    if (rawBuf[i] === 0) {
      const err = new Error(`Binary file reading is not supported: ${relPath}`);
      err.code = "BINARY_FILE";
      throw err;
    }
  }

  const text = rawBuf.toString("utf8");
  const lines = text.split(/\r?\n/);
  const safeStart = Math.max(1, Math.floor(Number(startLine) || 1));
  const safeMax = Math.max(1, Math.min(500, Math.floor(Number(maxLines) || 200)));
  const slice = lines.slice(safeStart - 1, safeStart - 1 + safeMax);

  return {
    path: relative(rootReal, targetReal).split(sep).join("/"),
    startLine: safeStart,
    endLine: safeStart + slice.length - (slice.length > 0 ? 1 : 0),
    totalLines: lines.length,
    truncated: safeStart - 1 + slice.length < lines.length,
    content: slice.join("\n"),
  };
}
