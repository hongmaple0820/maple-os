import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { appendFileSync, mkdtempSync, renameSync, rmSync, truncateSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  HonestyViolationError,
  TruthEngine,
  createStorage,
  createTruthEngine,
  normalizeMtimeSession,
  readIncrementalTail,
} from "@magpie-deck/core";

function makeSession(overrides = {}) {
  return {
    id: "sess-1",
    environmentId: "env_0123456789abcdef",
    hostLabel: "dev-rig",
    client: "claude",
    originMode: "attached-external",
    title: "Implement M0 core",
    projectPath: "/workspace/magpie-deck",
    phase: "running",
    presence: "online",
    source: {
      kind: "events",
      verified: true,
      seq: 1,
      observedAt: 1_700_000_000_000,
    },
    ...overrides,
  };
}

describe("TruthEngine honesty invariants & incremental tail", () => {
  it("persists verified sessions and rejects mtime claiming active phases", () => {
    const storage = createStorage(":memory:");
    try {
      const engine = createTruthEngine({ storage, ringCapacity: 16 });
      const res = engine.upsertSession(makeSession());
      assert.equal(res.ok, true);
      assert.equal(res.session.phase, "running");

      assert.throws(
        () =>
          engine.upsertSession(
            makeSession({
              id: "sess-fake-mtime",
              phase: "running",
              source: { kind: "mtime", verified: false, observedAt: 1_700_000_001_000 },
            }),
          ),
        (err) => err instanceof HonestyViolationError && err.code === "HONESTY_VIOLATION",
      );

      // normalizeMtimeSession forces phase="unknown" and reason="no-truth-source"
      const normalized = normalizeMtimeSession(
        makeSession({
          id: "sess-mtime-ok",
          phase: "waiting",
          source: { kind: "mtime", verified: false, observedAt: 1_700_000_002_000 },
        }),
      );
      assert.equal(normalized.phase, "unknown");
      assert.deepEqual(normalized.unknown, { reason: "no-truth-source" });
      engine.upsertSession(normalized);

      const listed = engine.listSessions();
      assert.equal(listed.length, 2);
      assert.equal(engine.auditHonesty().ok, true);
    } finally {
      storage.close();
    }
  });

  it("supports closed-set decode:* and seq-gap:* codes and rejects prose", () => {
    const storage = createStorage(":memory:");
    try {
      const engine = new TruthEngine({ storage });

      engine.upsertSession(
        makeSession({
          id: "sess-decode",
          phase: "unknown",
          source: { kind: "transcript", verified: true, observedAt: 1_700_000_000_000 },
          unknown: { reason: "decode:unexpected-eof" },
        }),
      );
      engine.upsertSession(
        makeSession({
          id: "sess-seq",
          phase: "unknown",
          source: { kind: "events", verified: true, observedAt: 1_700_000_000_001 },
          unknown: { reason: "seq-gap:expected=4:got=9" },
        }),
      );

      assert.throws(
        () =>
          engine.upsertSession(
            makeSession({
              id: "sess-prose",
              phase: "unknown",
              source: { kind: "events", verified: true, observedAt: 1_700_000_000_002 },
              unknown: { reason: "failed to parse log line" },
            }),
          ),
        HonestyViolationError,
      );

      const audit = engine.auditHonesty();
      assert.equal(audit.ok, true);
      assert.equal(audit.checked, 2);

      // Tamper DB row directly to ensure auditHonesty catches violations
      storage.db
        .prepare("UPDATE sessions SET phase = 'running', source_kind = 'mtime' WHERE session_id = 'sess-decode'")
        .run();
      const brokenAudit = engine.auditHonesty();
      assert.equal(brokenAudit.ok, false);
      assert.ok(brokenAudit.violations.some((v) => v.includes("[mtime-claims-phase]")));
    } finally {
      storage.close();
    }
  });

  it("reads incremental tail with partial-line preservation, truncation reset, and inode-change reset", () => {
    const tmp = mkdtempSync(join(tmpdir(), "magpie-core-tail-"));
    const logPath = join(tmp, "events.jsonl");

    try {
      writeFileSync(logPath, '{"seq":1}\n{"seq":2', "utf8");
      const r1 = readIncrementalTail(logPath, null);
      assert.deepEqual(r1.lines, ['{"seq":1}']);
      assert.equal(r1.cursor.partialLine, '{"seq":2');
      assert.equal(r1.reset, false);

      appendFileSync(logPath, '}\n{"seq":3}\n', "utf8");
      const r2 = readIncrementalTail(logPath, r1.cursor);
      assert.deepEqual(r2.lines, ['{"seq":2}', '{"seq":3}']);
      assert.equal(r2.cursor.partialLine, "");
      assert.equal(r2.reset, false);

      // No new bytes -> empty lines
      const r3 = readIncrementalTail(logPath, r2.cursor);
      assert.deepEqual(r3.lines, []);
      assert.equal(r3.reset, false);

      // Truncate file -> resets cursor
      truncateSync(logPath, 0);
      writeFileSync(logPath, '{"seq":10}\n', "utf8");
      const r4 = readIncrementalTail(logPath, r3.cursor);
      assert.equal(r4.reset, true);
      assert.deepEqual(r4.lines, ['{"seq":10}']);

      // Replace file via atomic rename (new inode, even if size >= previous offset)
      const replacementPath = join(tmp, "events.jsonl.next");
      writeFileSync(replacementPath, '{"seq":100,"pad":"aaaaaaaaaaaaaaaaaaaaaa"}\n', "utf8");
      renameSync(replacementPath, logPath);
      const r5 = readIncrementalTail(logPath, r4.cursor);
      assert.equal(r5.reset, true);
      assert.deepEqual(r5.lines, ['{"seq":100,"pad":"aaaaaaaaaaaaaaaaaaaaaa"}']);
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  });
});
