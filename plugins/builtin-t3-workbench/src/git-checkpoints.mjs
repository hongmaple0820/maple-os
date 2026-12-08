/**
 * @fileoverview Zero-pollution Git hidden-ref checkpoints (`refs/magpie-deck/checkpoints/<session>/<turn>`).
 * Uses an isolated temporary `GIT_INDEX_FILE` so the user's `.git/index` staging area and branch
 * `HEAD` commit history are never touched when capturing workspace snapshots.
 */

import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { computeGitDiff } from "./diff-viewer.mjs";

const REF_PREFIX = "refs/magpie-deck/checkpoints";

function sanitizeSessionId(sessionId) {
  const cleaned = String(sessionId ?? "").replace(/[^a-zA-Z0-9_-]/g, "_");
  if (!cleaned || cleaned.length > 64) {
    throw new Error(`Invalid sessionId for checkpoint: ${String(sessionId)}`);
  }
  return cleaned;
}

function normalizeTurnSeq(turnSeq) {
  const n = Number(turnSeq);
  if (!Number.isInteger(n) || n < 0) {
    throw new Error(`Invalid turnSeq for checkpoint: ${String(turnSeq)}`);
  }
  return String(n).padStart(6, "0");
}

function runGit(repoDir, args, envExtra = {}) {
  return execFileSync("git", args, {
    cwd: repoDir,
    encoding: "utf8",
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: process.env.GIT_AUTHOR_NAME || "Magpie Deck Checkpoint",
      GIT_AUTHOR_EMAIL: process.env.GIT_AUTHOR_EMAIL || "checkpoint@magpie-deck.local",
      GIT_COMMITTER_NAME: process.env.GIT_COMMITTER_NAME || "Magpie Deck Checkpoint",
      GIT_COMMITTER_EMAIL: process.env.GIT_COMMITTER_EMAIL || "checkpoint@magpie-deck.local",
      ...envExtra,
    },
  }).trim();
}

function hasHead(repoDir) {
  try {
    execFileSync("git", ["rev-parse", "--verify", "HEAD"], { cwd: repoDir, stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

/**
 * Capture full workspace state (including staged, unstaged, and untracked files)
 * into a hidden Git ref without mutating `.git/index` or `HEAD`.
 */
export function createCheckpoint(repoDir, { sessionId, turnSeq, message = "" } = {}) {
  const safeSession = sanitizeSessionId(sessionId);
  const seqStr = normalizeTurnSeq(turnSeq);
  const refName = `${REF_PREFIX}/${safeSession}/${seqStr}`;
  const tmpIndex = join(tmpdir(), `magpie-deck-idx-${process.pid}-${randomBytes(6).toString("hex")}`);

  try {
    const headPresent = hasHead(repoDir);
    if (headPresent) {
      runGit(repoDir, ["read-tree", "HEAD"], { GIT_INDEX_FILE: tmpIndex });
    }
    // Exclude .magpie-worktrees from snapshots if present
    runGit(repoDir, ["add", "-A", "--", ".", ":!.magpie-worktrees"], {
      GIT_INDEX_FILE: tmpIndex,
    });
    const treeOid = runGit(repoDir, ["write-tree"], { GIT_INDEX_FILE: tmpIndex });

    const commitMsg =
      message && String(message).trim().length > 0
        ? String(message).trim()
        : `magpie-deck checkpoint ${safeSession}#${Number(turnSeq)}`;
    const commitArgs = ["commit-tree", treeOid];
    if (headPresent) {
      const headOid = runGit(repoDir, ["rev-parse", "HEAD"]);
      commitArgs.push("-p", headOid);
    }
    commitArgs.push("-m", commitMsg);
    const commitOid = runGit(repoDir, commitArgs);

    runGit(repoDir, ["update-ref", refName, commitOid]);

    return {
      ok: true,
      refName,
      sessionId: safeSession,
      turnSeq: Number(turnSeq),
      treeOid,
      commitOid,
      createdAt: Date.now(),
    };
  } finally {
    try {
      if (existsSync(tmpIndex)) rmSync(tmpIndex, { force: true });
    } catch {
      /* best-effort temp index cleanup */
    }
  }
}

/**
 * List hidden-ref checkpoints for a session sorted by turnSeq ascending.
 */
export function listCheckpoints(repoDir, sessionId) {
  const safeSession = sanitizeSessionId(sessionId);
  const prefix = `${REF_PREFIX}/${safeSession}/`;
  const raw = runGit(repoDir, [
    "for-each-ref",
    "--format=%(refname)%09%(objectname)%09%(committerdate:unix)%09%(subject)",
    prefix,
  ]);
  if (!raw) return [];

  return raw
    .split(/\r?\n/)
    .filter(Boolean)
    .map((line) => {
      const [refName, commitOid, unixSec, subject] = line.split("\t");
      const seqPart = refName.slice(prefix.length);
      return {
        refName,
        sessionId: safeSession,
        turnSeq: Number.parseInt(seqPart, 10),
        commitOid,
        createdAt: Number(unixSec || 0) * 1000,
        subject: subject ?? "",
      };
    })
    .sort((a, b) => a.turnSeq - b.turnSeq);
}

/**
 * Compare a checkpoint ref against current working tree (or another ref).
 */
export function diffCheckpoint(repoDir, { sessionId, turnSeq, againstRef, maxFrameBytes = 16384, cursor = 0 } = {}) {
  const safeSession = sanitizeSessionId(sessionId);
  const seqStr = normalizeTurnSeq(turnSeq);
  const refName = `${REF_PREFIX}/${safeSession}/${seqStr}`;
  return computeGitDiff(repoDir, {
    baseRef: refName,
    targetRef: againstRef,
    maxFrameBytes,
    cursor,
  });
}

/**
 * Safely roll back workspace files to a hidden-ref checkpoint without rewriting user `HEAD`.
 */
export function rollbackCheckpoint(
  repoDir,
  {
    sessionId,
    turnSeq,
    sessionPhase = "idle",
    providerSupportsConversationRollback = false,
    forceFilesOnly = false,
  } = {},
) {
  if (sessionPhase === "running") {
    return {
      ok: false,
      status: 409,
      code: "SESSION_BUSY",
      error: "Cannot roll back checkpoint while agent session is actively running.",
    };
  }

  if (!providerSupportsConversationRollback && !forceFilesOnly) {
    return {
      ok: false,
      status: 409,
      code: "CONVERSATION_ROLLBACK_UNSUPPORTED",
      error: "Agent provider cannot roll back conversation history; pass forceFilesOnly:true to restore workspace files only.",
    };
  }

  const safeSession = sanitizeSessionId(sessionId);
  const seqStr = normalizeTurnSeq(turnSeq);
  const refName = `${REF_PREFIX}/${safeSession}/${seqStr}`;
  const commitOid = runGit(repoDir, ["rev-parse", "--verify", refName]);

  // 1. Collect all files in target checkpoint tree
  const treeListRaw = execFileSync("git", ["ls-tree", "-r", "-z", "--name-only", commitOid], {
    cwd: repoDir,
    encoding: "utf8",
  });
  const targetFiles = new Set(treeListRaw.split("\0").filter(Boolean));

  // 2. Collect all current tracked + untracked files (excluding .magpie-worktrees)
  const currentRaw = execFileSync(
    "git",
    ["ls-files", "-z", "--cached", "--others", "--exclude=.magpie-worktrees"],
    { cwd: repoDir, encoding: "utf8" },
  );
  const currentFiles = new Set(currentRaw.split("\0").filter(Boolean));

  // 3. Remove files that did not exist in the snapshot
  let removedCount = 0;
  for (const rel of currentFiles) {
    if (!targetFiles.has(rel)) {
      const full = join(repoDir, rel);
      if (existsSync(full)) {
        rmSync(full, { force: true });
        removedCount += 1;
      }
    }
  }

  // 4. Restore every file from the snapshot commit without touching .git/index
  let restoredCount = 0;
  for (const rel of targetFiles) {
    const blob = execFileSync("git", ["show", `${commitOid}:${rel}`], {
      cwd: repoDir,
      maxBuffer: 32 * 1024 * 1024,
    });
    const full = join(repoDir, rel);
    mkdirSync(dirname(full), { recursive: true });
    const existing = existsSync(full) ? readFileSync(full) : null;
    if (!existing || !existing.equals(blob)) {
      writeFileSync(full, blob);
      restoredCount += 1;
    }
  }

  return {
    ok: true,
    status: 200,
    refName,
    commitOid,
    filesOnly: !providerSupportsConversationRollback,
    restoredCount,
    removedCount,
  };
}
