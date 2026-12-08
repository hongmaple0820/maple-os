/**
 * @fileoverview Chunked unified Git diff parser and frame slicer (<= 16 KB/frame default).
 */

import { execFileSync } from "node:child_process";

const DEFAULT_MAX_FRAME_BYTES = 16 * 1024;

/**
 * Parse unified diff text into structured file blocks with collapsed hunks.
 * @param {string} rawDiff
 */
export function parseUnifiedDiff(rawDiff) {
  if (!rawDiff || typeof rawDiff !== "string") return [];
  const lines = rawDiff.split(/\r?\n/);
  const files = [];
  let currentFile = null;
  let currentHunk = null;

  for (const line of lines) {
    if (line.startsWith("diff --git ")) {
      if (currentFile) files.push(currentFile);
      const match = /^diff --git a\/(.+?) b\/(.+)$/.exec(line);
      currentFile = {
        path: match ? match[2] : line.slice("diff --git ".length),
        oldPath: match ? match[1] : null,
        additions: 0,
        deletions: 0,
        hunks: [],
      };
      currentHunk = null;
      continue;
    }

    if (!currentFile) continue;

    if (line.startsWith("@@ ")) {
      currentHunk = { header: line, lines: [] };
      currentFile.hunks.push(currentHunk);
      continue;
    }

    if (line.startsWith("+++ ") || line.startsWith("--- ") || line.startsWith("index ")) {
      continue;
    }

    if (currentHunk) {
      currentHunk.lines.push(line);
      if (line.startsWith("+") && !line.startsWith("+++")) {
        currentFile.additions += 1;
      } else if (line.startsWith("-") && !line.startsWith("---")) {
        currentFile.deletions += 1;
      }
    }
  }

  if (currentFile) files.push(currentFile);
  return files;
}

/**
 * Slice structured diff files into bounded byte frames for low-bandwidth streaming.
 * @param {Array<object>} files
 * @param {{ maxFrameBytes?: number, cursor?: number }} [options]
 */
export function sliceDiffFrames(files, { maxFrameBytes = DEFAULT_MAX_FRAME_BYTES, cursor = 0 } = {}) {
  const safeLimit = Math.max(512, Math.floor(Number(maxFrameBytes) || DEFAULT_MAX_FRAME_BYTES));
  const startIdx = Math.max(0, Math.floor(Number(cursor) || 0));

  const chunks = [];
  let usedBytes = 2; // []
  let idx = startIdx;

  while (idx < files.length) {
    const item = files[idx];
    const encoded = JSON.stringify(item);
    let itemBytes = Buffer.byteLength(encoded, "utf8");

    // If a single file exceeds the frame cap, collapse its hunk lines so frame stays <= maxFrameBytes
    if (itemBytes > safeLimit) {
      const collapsed = {
        path: item.path,
        oldPath: item.oldPath,
        additions: item.additions,
        deletions: item.deletions,
        collapsed: true,
        hunks: item.hunks.map((h) => ({
          header: h.header,
          lines: h.lines.slice(0, 8),
          truncatedLines: Math.max(0, h.lines.length - 8),
        })),
      };
      const collapsedJson = JSON.stringify(collapsed);
      itemBytes = Buffer.byteLength(collapsedJson, "utf8");
      if (chunks.length > 0 && usedBytes + itemBytes + 1 > safeLimit) {
        break;
      }
      chunks.push(collapsed);
      usedBytes += itemBytes + 1;
      idx += 1;
      if (usedBytes >= safeLimit) break;
      continue;
    }

    if (chunks.length > 0 && usedBytes + itemBytes + 1 > safeLimit) {
      break;
    }

    chunks.push(item);
    usedBytes += itemBytes + 1;
    idx += 1;
  }

  const nextCursor = idx < files.length ? idx : null;
  return {
    chunks,
    nextCursor,
    truncated: nextCursor !== null,
    totalFiles: files.length,
    frameBytes: usedBytes,
  };
}

/**
 * Compute Git unified diff and slice into bounded frames.
 * @param {string} repoDir
 * @param {{ baseRef?: string, targetRef?: string, maxFrameBytes?: number, cursor?: number }} [options]
 */
export function computeGitDiff(
  repoDir,
  { baseRef = "HEAD", targetRef, maxFrameBytes = DEFAULT_MAX_FRAME_BYTES, cursor = 0 } = {},
) {
  const args = ["diff", "--unified=3", "--no-color", baseRef];
  if (targetRef) args.push(targetRef);

  const rawDiff = execFileSync("git", args, {
    cwd: repoDir,
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  });

  const files = parseUnifiedDiff(rawDiff);
  return sliceDiffFrames(files, { maxFrameBytes, cursor });
}
