import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { appendFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  AGENT_CLIENT_CATALOG,
  MANIFEST,
  isForbiddenConfigArtifact,
  scanClientDirectory,
} from "../src/index.mjs";

describe("@magpie-deck/plugin-agent-scanners", () => {
  it("declares 29 Coding Agent clients with PerOs discovery roots", () => {
    assert.equal(MANIFEST.id, "@builtin/agent-scanners");
    assert.equal(AGENT_CLIENT_CATALOG.length, 29);
    const ids = new Set(AGENT_CLIENT_CATALOG.map((c) => c.id));
    assert.equal(ids.size, 29);
    for (const c of AGENT_CLIENT_CATALOG) {
      assert.ok(c.perOs.win32.length > 0 && c.perOs.darwin.length > 0 && c.perOs.linux.length > 0);
    }
  });

  it("skips provider/credential config files, reads incrementally via cursor, and forces mtime => unknown", () => {
    const dir = mkdtempSync(join(tmpdir(), "magpie-scan-"));
    try {
      // Provider configs must be skipped without reading
      writeFileSync(join(dir, "settings.json"), '{"apiKey":"sk-secret"}', "utf8");
      writeFileSync(join(dir, "auth.json"), '{"token":"secret"}', "utf8");
      writeFileSync(join(dir, ".env.local"), "ANTHROPIC_API_KEY=bad", "utf8");
      assert.equal(isForbiddenConfigArtifact("settings.json"), true);

      // Transcript client reads incrementally via cursor
      const logFile = join(dir, "session-1.jsonl");
      writeFileSync(
        logFile,
        `${JSON.stringify({ type: "turn_start", title: "Fix auth", projectPath: "E:/repo/a", seq: 1 })}\n`,
        "utf8",
      );

      const cursors = new Map();
      const first = scanClientDirectory({
        clientId: "claude-code",
        rootDir: dir,
        environmentId: "env_test_scan",
        hostLabel: "Dev-PC",
        cursors,
      });
      assert.deepEqual(first.skippedConfigFiles.sort(), [".env.local", "auth.json", "settings.json"]);
      assert.equal(first.sessions.length, 1);
      assert.equal(first.sessions[0].phase, "running");
      const firstOffset = cursors.get(logFile).offset;
      assert.ok(firstOffset > 0);

      appendFileSync(logFile, `${JSON.stringify({ type: "approval_request", seq: 2 })}\n`, "utf8");
      const second = scanClientDirectory({
        clientId: "claude-code",
        rootDir: dir,
        environmentId: "env_test_scan",
        hostLabel: "Dev-PC",
        cursors,
      });
      assert.equal(second.sessions[0].phase, "waiting");
      assert.ok(cursors.get(logFile).offset > firstOffset);

      // mtime-only client strictly projects phase: "unknown" + reason: "no-truth-source"
      const mtimeScan = scanClientDirectory({
        clientId: "aider",
        rootDir: dir,
        environmentId: "env_test_scan",
        hostLabel: "Dev-PC",
      });
      assert.equal(mtimeScan.sessions.length, 1);
      assert.equal(mtimeScan.sessions[0].phase, "unknown");
      assert.equal(mtimeScan.sessions[0].source.kind, "mtime");
      assert.equal(mtimeScan.sessions[0].source.verified, false);
      assert.equal(mtimeScan.sessions[0].unknown.reason, "no-truth-source");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
