/**
 * @fileoverview Git Worktree isolation pods under `.magpie-worktrees/<slug>`.
 */

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";

const SLUG_RE = /^[a-z0-9][a-z0-9_-]{0,47}$/i;

function assertSlug(slug) {
  if (typeof slug !== "string" || !SLUG_RE.test(slug)) {
    const err = new Error(`Invalid worktree slug "${String(slug)}": must match /^[a-z0-9][a-z0-9_-]{0,47}$/i`);
    err.code = "INVALID_WORKTREE_SLUG";
    throw err;
  }
  return slug;
}

/**
 * Create an isolated Git worktree pod under `<repoDir>/.magpie-worktrees/<slug>`.
 */
export function createWorktree(repoDir, { slug, branchName, baseRef = "HEAD" } = {}) {
  const safeSlug = assertSlug(slug);
  const worktreesRoot = join(repoDir, ".magpie-worktrees");
  mkdirSync(worktreesRoot, { recursive: true });

  const worktreePath = resolve(worktreesRoot, safeSlug);
  const branch =
    typeof branchName === "string" && branchName.trim().length > 0
      ? branchName.trim()
      : `magpie-wt/${safeSlug}`;

  execFileSync("git", ["worktree", "add", "-b", branch, worktreePath, baseRef], {
    cwd: repoDir,
    encoding: "utf8",
  });

  return {
    ok: true,
    slug: safeSlug,
    branch,
    worktreePath,
  };
}

/**
 * List active Git worktrees for `repoDir`.
 */
export function listWorktrees(repoDir) {
  const raw = execFileSync("git", ["worktree", "list", "--porcelain"], {
    cwd: repoDir,
    encoding: "utf8",
  });
  const blocks = raw.trim().split(/\r?\n\r?\n/).filter(Boolean);
  return blocks.map((block) => {
    const entry = { path: "", head: "", branch: null, managed: false, slug: null };
    for (const line of block.split(/\r?\n/)) {
      if (line.startsWith("worktree ")) entry.path = line.slice("worktree ".length);
      else if (line.startsWith("HEAD ")) entry.head = line.slice("HEAD ".length);
      else if (line.startsWith("branch ")) entry.branch = line.slice("branch ".length).replace(/^refs\/heads\//, "");
    }
    const normPath = entry.path.replace(/\\/g, "/");
    const marker = "/.magpie-worktrees/";
    const idx = normPath.indexOf(marker);
    if (idx !== -1) {
      entry.managed = true;
      entry.slug = normPath.slice(idx + marker.length);
    }
    return entry;
  });
}

/**
 * Remove a managed Git worktree pod under `.magpie-worktrees/<slug>`.
 */
export function removeWorktree(repoDir, { slug, force = false } = {}) {
  const safeSlug = assertSlug(slug);
  const worktreePath = resolve(repoDir, ".magpie-worktrees", safeSlug);
  const args = ["worktree", "remove"];
  if (force) args.push("--force");
  args.push(worktreePath);
  execFileSync("git", args, { cwd: repoDir, encoding: "utf8" });
  if (existsSync(worktreePath)) {
    rmSync(worktreePath, { recursive: true, force: true });
  }
  return { ok: true, slug: safeSlug, removedPath: worktreePath };
}
