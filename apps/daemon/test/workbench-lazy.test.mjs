/**
 * @fileoverview Integration test verifying lazy initialization and full HTTP endpoints
 * for M2 T3 Workbench inside @magpie-deck/daemon.
 */

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startDaemon } from "../src/index.mjs";

describe("daemon lazy workbench routes", () => {
  it("stays uninitialized until /api/workbench/* is invoked and executes tree/checkpoint/pty cleanly", async () => {
    const homeDir = mkdtempSync(join(tmpdir(), "magpie-d-wb-home-"));
    const repoDir = mkdtempSync(join(tmpdir(), "magpie-d-wb-repo-"));
    execFileSync("git", ["init"], { cwd: repoDir, stdio: "ignore" });
    execFileSync("git", ["config", "user.name", "Tester"], { cwd: repoDir, stdio: "ignore" });
    execFileSync("git", ["config", "user.email", "tester@magpie-deck.local"], { cwd: repoDir, stdio: "ignore" });
    writeFileSync(join(repoDir, "hello.txt"), "v1\n", "utf8");
    execFileSync("git", ["add", "-A"], { cwd: repoDir, stdio: "ignore" });
    execFileSync("git", ["commit", "-m", "init"], { cwd: repoDir, stdio: "ignore" });

    const daemon = await startDaemon({ homeDir, walCheckpointIntervalMs: 0 });
    const headers = {
      Authorization: `Bearer ${daemon.token}`,
      "Content-Type": "application/json",
    };

    try {
      // Lazy check: not initialized yet
      assert.equal(daemon.isWorkbenchInitialized(), false);
      const st0 = await fetch(`${daemon.baseUrl}/api/workbench/status`, { headers }).then((r) => r.json());
      assert.equal(st0.activated, false);

      // Invoke tree -> lazily initializes
      const treeRes = await fetch(`${daemon.baseUrl}/api/workbench/tree`, {
        method: "POST",
        headers,
        body: JSON.stringify({ rootDir: repoDir }),
      }).then((r) => r.json());
      assert.equal(treeRes.ok, true);
      assert.equal(daemon.isWorkbenchInitialized(), true);

      // Checkpoint + mutate + rollback
      writeFileSync(join(repoDir, "hello.txt"), "v2\n", "utf8");
      const cpRes = await fetch(`${daemon.baseUrl}/api/workbench/checkpoints`, {
        method: "POST",
        headers,
        body: JSON.stringify({ repoDir, sessionId: "wb-sess-1", turnSeq: 1 }),
      });
      assert.equal(cpRes.status, 201);

      writeFileSync(join(repoDir, "hello.txt"), "v3-broken\n", "utf8");
      const rbRes = await fetch(`${daemon.baseUrl}/api/workbench/checkpoints/rollback`, {
        method: "POST",
        headers,
        body: JSON.stringify({ repoDir, sessionId: "wb-sess-1", turnSeq: 1, forceFilesOnly: true }),
      }).then((r) => r.json());
      assert.equal(rbRes.ok, true);

      // Spawn PTY and close cleanly
      const ptyRes = await fetch(`${daemon.baseUrl}/api/workbench/pty`, {
        method: "POST",
        headers,
        body: JSON.stringify({
          cwd: repoDir,
          command: process.execPath,
          args: ["-e", "process.stdout.write('PTY_OK\\n'); setTimeout(() => {}, 2000);"],
        }),
      }).then((r) => r.json());
      assert.equal(ptyRes.ok, true);
      assert.ok(ptyRes.pty.id.startsWith("pty_"));
    } finally {
      await daemon.stop();
      rmSync(homeDir, { recursive: true, force: true });
      rmSync(repoDir, { recursive: true, force: true });
    }
  });
});
