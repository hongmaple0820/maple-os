/**
 * @fileoverview Comprehensive tests for @magpie-deck/plugin-t3-workbench (M2).
 * Uses real temporary Git repositories, real PluginHost lazy activation, and real child PTYs.
 */

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createPluginHost } from "@magpie-deck/core";
import {
  ByteRingBuffer,
  MANIFEST,
  PtyManager,
  computeGitDiff,
  createCheckpoint,
  createWorkbenchService,
  createWorktree,
  diffCheckpoint,
  launchManagedSession,
  listCheckpoints,
  listWorkspaceTree,
  listWorktrees,
  readWorkspaceFile,
  removeWorktree,
  rollbackCheckpoint,
} from "../src/index.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ENTRY_PATH = join(HERE, "..", "src", "index.mjs");

function makeGitRepo() {
  const dir = mkdtempSync(join(tmpdir(), "magpie-wb-git-"));
  execFileSync("git", ["init"], { cwd: dir, stdio: "ignore" });
  execFileSync("git", ["config", "user.name", "Tester"], { cwd: dir, stdio: "ignore" });
  execFileSync("git", ["config", "user.email", "tester@magpie-deck.local"], { cwd: dir, stdio: "ignore" });
  mkdirSync(join(dir, "src"), { recursive: true });
  writeFileSync(join(dir, "README.md"), "# Demo\nline2\n", "utf8");
  writeFileSync(join(dir, "src", "app.js"), "export const x = 1;\n", "utf8");
  execFileSync("git", ["add", "-A"], { cwd: dir, stdio: "ignore" });
  execFileSync("git", ["commit", "-m", "initial"], { cwd: dir, stdio: "ignore" });
  return dir;
}

describe("@magpie-deck/plugin-t3-workbench", () => {
  it("stays unregistered/inactive in PluginHost until activationEvent fires", async () => {
    const host = createPluginHost();
    const reg = host.register(MANIFEST, ENTRY_PATH);
    assert.equal(reg.state, "registered");
    assert.equal(host.getPluginState(MANIFEST.id).state, "registered");

    await host.triggerEvent("onStartup");
    assert.equal(host.getPluginState(MANIFEST.id).state, "registered");

    await host.triggerEvent("onView:workbench");
    assert.equal(host.getPluginState(MANIFEST.id).state, "active");

    const st = await host.callPlugin(MANIFEST.id, "workbench.status");
    assert.equal(st.activated, true);
    await host.shutdown();
  });

  it("traverses workspace tree safely and blocks path traversal", () => {
    const repo = makeGitRepo();
    try {
      const tree = listWorkspaceTree(repo);
      const paths = tree.entries.map((e) => e.path);
      assert.ok(paths.includes("README.md"));
      assert.ok(paths.includes("src/app.js"));
      assert.ok(!paths.some((p) => p.startsWith(".git")));

      const slice = readWorkspaceFile(repo, "src/app.js", { startLine: 1, maxLines: 10 });
      assert.match(slice.content, /export const x = 1;/);

      assert.throws(() => readWorkspaceFile(repo, "../outside.txt"), { code: "PATH_TRAVERSAL" });
      assert.throws(() => readWorkspaceFile(repo, "/etc/passwd"), { code: "PATH_TRAVERSAL" });
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  });

  it("creates zero-pollution hidden-ref checkpoints and rolls back safely", () => {
    const repo = makeGitRepo();
    try {
      // Dirty repo: staged change + unstaged change + untracked file
      writeFileSync(join(repo, "README.md"), "# Staged\n", "utf8");
      execFileSync("git", ["add", "README.md"], { cwd: repo, stdio: "ignore" });
      writeFileSync(join(repo, "src", "app.js"), "export const x = 2;\n", "utf8");
      writeFileSync(join(repo, "untracked.txt"), "keep-me-at-turn-1\n", "utf8");

      const statusBefore = execFileSync("git", ["status", "--porcelain"], { cwd: repo, encoding: "utf8" });
      const cachedBefore = execFileSync("git", ["diff", "--cached"], { cwd: repo, encoding: "utf8" });
      const logBefore = execFileSync("git", ["rev-list", "--count", "HEAD"], { cwd: repo, encoding: "utf8" }).trim();

      const cp = createCheckpoint(repo, { sessionId: "sess/alpha:1", turnSeq: 1, message: "turn 1" });
      assert.equal(cp.ok, true);
      assert.equal(cp.refName, "refs/magpie-deck/checkpoints/sess_alpha_1/000001");

      // Zero pollution verified: .git/index, status, and HEAD history untouched
      assert.equal(execFileSync("git", ["status", "--porcelain"], { cwd: repo, encoding: "utf8" }), statusBefore);
      assert.equal(execFileSync("git", ["diff", "--cached"], { cwd: repo, encoding: "utf8" }), cachedBefore);
      assert.equal(execFileSync("git", ["rev-list", "--count", "HEAD"], { cwd: repo, encoding: "utf8" }).trim(), logBefore);

      const listed = listCheckpoints(repo, "sess/alpha:1");
      assert.equal(listed.length, 1);
      assert.equal(listed[0].turnSeq, 1);

      // Mutate files and add extra junk file
      writeFileSync(join(repo, "src", "app.js"), "export const x = 999;\n", "utf8");
      writeFileSync(join(repo, "junk.tmp"), "remove-on-rollback\n", "utf8");

      const diffVsSnap = diffCheckpoint(repo, { sessionId: "sess/alpha:1", turnSeq: 1 });
      assert.ok(diffVsSnap.chunks.some((c) => c.path === "src/app.js"));

      // Busy session guard
      const busyRes = rollbackCheckpoint(repo, {
        sessionId: "sess/alpha:1",
        turnSeq: 1,
        sessionPhase: "running",
        forceFilesOnly: true,
      });
      assert.equal(busyRes.ok, false);
      assert.equal(busyRes.code, "SESSION_BUSY");

      // Provider rollback mismatch guard
      const mismatchRes = rollbackCheckpoint(repo, {
        sessionId: "sess/alpha:1",
        turnSeq: 1,
        sessionPhase: "idle",
        providerSupportsConversationRollback: false,
        forceFilesOnly: false,
      });
      assert.equal(mismatchRes.ok, false);
      assert.equal(mismatchRes.code, "CONVERSATION_ROLLBACK_UNSUPPORTED");

      // Confirmed files-only rollback
      const okRes = rollbackCheckpoint(repo, {
        sessionId: "sess/alpha:1",
        turnSeq: 1,
        sessionPhase: "idle",
        providerSupportsConversationRollback: false,
        forceFilesOnly: true,
      });
      assert.equal(okRes.ok, true);
      assert.equal(readFileSync(join(repo, "src", "app.js"), "utf8"), "export const x = 2;\n");
      assert.equal(readFileSync(join(repo, "untracked.txt"), "utf8"), "keep-me-at-turn-1\n");
      assert.equal(existsSync(join(repo, "junk.tmp")), false);
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  });

  it("slices large diffs into bounded <= 16 KB frames", () => {
    const repo = makeGitRepo();
    try {
      for (let i = 0; i < 12; i += 1) {
        writeFileSync(join(repo, `file_${i}.txt`), `line_${i}_`.repeat(400) + "\n", "utf8");
      }
      execFileSync("git", ["add", "-A"], { cwd: repo, stdio: "ignore" });
      const frame1 = computeGitDiff(repo, { baseRef: "HEAD", maxFrameBytes: 4096, cursor: 0 });
      assert.ok(frame1.chunks.length > 0);
      assert.ok(frame1.frameBytes <= 4096 || frame1.chunks[0].collapsed);
      if (frame1.truncated) {
        const frame2 = computeGitDiff(repo, { baseRef: "HEAD", maxFrameBytes: 4096, cursor: frame1.nextCursor });
        assert.ok(frame2.chunks.length > 0);
      }
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  });

  it("creates, lists, and removes isolated Git worktrees", () => {
    const repo = makeGitRepo();
    try {
      const created = createWorktree(repo, { slug: "agent-fix-1" });
      assert.equal(created.ok, true);
      assert.ok(existsSync(created.worktreePath));

      const listed = listWorktrees(repo);
      const pod = listed.find((w) => w.slug === "agent-fix-1");
      assert.ok(pod);
      assert.equal(pod.managed, true);
      assert.equal(pod.branch, "magpie-wt/agent-fix-1");

      const removed = removeWorktree(repo, { slug: "agent-fix-1", force: true });
      assert.equal(removed.ok, true);
      assert.equal(existsSync(created.worktreePath), false);
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  });

  it("maintains bounded 2 MiB ByteRingBuffer cursor and real isolated PTY I/O", async () => {
    const ring = new ByteRingBuffer(64);
    ring.write("A".repeat(40));
    ring.write("B".repeat(50)); // overflows 64 bytes -> total 90, earliest 26
    const r1 = ring.readSince(0);
    assert.equal(r1.droppedBytes, 26);
    assert.equal(r1.data.length, 64);
    assert.equal(r1.nextOffset, 90);
    const r2 = ring.readSince(r1.nextOffset);
    assert.equal(r2.data, "");
    assert.equal(r2.droppedBytes, 0);

    const pty = new PtyManager({ bufferBytes: 65536 });
    try {
      const proc = pty.spawn({
        command: process.execPath,
        args: ["-e", "process.stdin.on('data', d => { process.stdout.write('ECHO:' + d.toString().trim() + '\\n'); if (d.toString().includes('quit')) process.exit(0); });"],
      });
      assert.ok(proc.id.startsWith("pty_"));
      pty.write(proc.id, "hello-magpie\n");

      let output = "";
      let offset = 0;
      const deadline = Date.now() + 3000;
      while (Date.now() < deadline && !output.includes("ECHO:hello-magpie")) {
        const chunk = pty.read(proc.id, offset);
        output += chunk.data;
        offset = chunk.nextOffset;
        await new Promise((r) => setTimeout(r, 40));
      }
      assert.match(output, /ECHO:hello-magpie/);
      pty.write(proc.id, "quit\n");
    } finally {
      await pty.closeAll();
    }
  });

  it("enforces double-zero provider non-interference in launchManagedSession", () => {
    const repo = makeGitRepo();
    try {
      let seenEnv = null;
      const res = launchManagedSession({
        client: "claude",
        projectPath: repo,
        prompt: "inspect tests",
        runner: (bin, args, opts) => {
          seenEnv = opts.envOverrides;
          return { pid: 4242, bin, args };
        },
      });
      assert.equal(res.ok, true);
      assert.equal(res.touchesProviderConfig, false);
      assert.deepEqual(seenEnv, {});

      const svc = createWorkbenchService();
      assert.equal(svc.status().activated, true);
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  });
});
