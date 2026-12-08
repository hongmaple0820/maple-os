import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  NumericRingBuffer,
  RingBuffer,
  createStorage,
} from "@magpie-deck/core";
import { SQLITE_INDEXES, SQLITE_TABLES } from "@magpie-deck/contracts";

describe("RingBuffer and NumericRingBuffer", () => {
  it("overwrites oldest elements at fixed capacity without unbounded growth", () => {
    const rb = new RingBuffer(4);
    for (let i = 1; i <= 10; i += 1) {
      rb.push(`evt-${i}`);
    }
    assert.equal(rb.capacity, 4);
    assert.equal(rb.size, 4);
    assert.equal(rb.totalPushed, 10);
    assert.deepEqual(rb.snapshot(), ["evt-7", "evt-8", "evt-9", "evt-10"]);
    assert.deepEqual(rb.latest(2), ["evt-9", "evt-10"]);

    rb.clear();
    assert.equal(rb.size, 0);
    assert.deepEqual(rb.snapshot(), []);
  });

  it("maintains Float64Array bounds and stats in NumericRingBuffer", () => {
    const nrb = new NumericRingBuffer(5);
    for (let i = 1; i <= 100; i += 1) {
      nrb.push(i);
    }
    assert.equal(nrb.size, 5);
    assert.equal(nrb.totalPushed, 100);
    assert.deepEqual(Array.from(nrb.snapshot()), [96, 97, 98, 99, 100]);

    const stats = nrb.stats();
    assert.equal(stats.count, 5);
    assert.equal(stats.min, 96);
    assert.equal(stats.max, 100);
    assert.equal(stats.avg, 98);
    assert.equal(stats.p95, 100);
  });
});

describe("SQLite WAL Storage", () => {
  it("creates 5 tables + 3 indexes in WAL mode, truncates WAL, and prunes old records", () => {
    const tmp = mkdtempSync(join(tmpdir(), "magpie-core-storage-"));
    const dbPath = join(tmp, "magpie-deck.sqlite");
    const storage = createStorage(dbPath);

    try {
      const modeRow = storage.db.prepare("PRAGMA journal_mode").get();
      assert.equal(String(modeRow.journal_mode).toLowerCase(), "wal");

      const tables = storage.db
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .all()
        .map((r) => r.name);
      for (const tbl of SQLITE_TABLES) {
        assert.ok(tables.includes(tbl), `missing table ${tbl}`);
      }

      const indexes = storage.db
        .prepare("SELECT name FROM sqlite_master WHERE type='index'")
        .all()
        .map((r) => r.name);
      for (const idx of SQLITE_INDEXES) {
        assert.ok(indexes.includes(idx), `missing index ${idx}`);
      }

      const now = 1_700_000_000_000;
      const oldTs = now - 10 * 24 * 60 * 60 * 1000;

      // Insert active + old records and test rollback
      assert.throws(() => {
        storage.transaction((db) => {
          db.prepare(
            `INSERT INTO sessions (
              session_id, environment_id, client, origin_mode, title, project_path,
              worktree_path, phase, source_kind, verified, unknown_reason, last_seq, updated_at
            ) VALUES ('s-rollback', 'env_1', 'claude', 'managed-deck', 'Rollback', '/tmp', NULL, 'running', 'events', 1, NULL, 1, ?)`,
          ).run(now);
          throw new Error("force rollback");
        });
      }, /force rollback/);

      const rolledBack = storage.db
        .prepare("SELECT * FROM sessions WHERE session_id = 's-rollback'")
        .get();
      assert.equal(rolledBack, undefined);

      storage.transaction((db) => {
        db.prepare(
          `INSERT INTO sessions (
            session_id, environment_id, client, origin_mode, title, project_path,
            worktree_path, phase, source_kind, verified, unknown_reason, last_seq, updated_at
          ) VALUES
            ('s-old-ended', 'env_1', 'claude', 'managed-deck', 'Old', '/tmp', NULL, 'ended', 'events', 1, NULL, 1, ?),
            ('s-active', 'env_1', 'claude', 'managed-deck', 'Active', '/tmp', NULL, 'running', 'events', 1, NULL, 2, ?)`,
        ).run(oldTs, now);

        db.prepare(
          `INSERT INTO approval_asks (
            ask_id, session_id, environment_id, kind, fence_token, tool_name,
            summary, raw_args, risk_level, status, decision_json, created_at, expires_at, resolved_at
          ) VALUES
            ('a-old', 's-old-ended', 'env_1', 'approval', 1, 'bash', 'old ask', '{}', 'low', 'resolved', '{}', ?, ?, ?),
            ('a-pending', 's-active', 'env_1', 'approval', 2, 'bash', 'active ask', '{}', 'low', 'pending', NULL, ?, ?, NULL)`,
        ).run(oldTs, oldTs + 1000, oldTs + 500, now, now + 600_000);

        db.prepare(
          `INSERT INTO usage_ledger (
            entry_id, session_id, provider, model, tokens_in, tokens_out,
            cache_read, cache_write, cost_usd, cost_quality, price_snap_at, observed_at
          ) VALUES
            ('u-old', 's-old-ended', 'anthropic', 'claude-sonnet', 100, 50, 0, 0, NULL, 'unknown', NULL, ?),
            ('u-new', 's-active', 'anthropic', 'claude-sonnet', 100, 50, 0, 0, NULL, 'unknown', NULL, ?)`,
        ).run(oldTs, now);
      });

      const walFile = `${dbPath}-wal`;
      const cp = storage.walCheckpointTruncate();
      assert.ok(cp !== null);
      assert.equal(cp.busy, 0);
      assert.equal(statSync(walFile).size, 0);

      const pruned = storage.pruneOldRecords({
        maxAgeMs: 5 * 24 * 60 * 60 * 1000,
        now,
      });
      assert.equal(pruned.asksDeleted, 1);
      assert.equal(pruned.sessionsDeleted, 1);
      assert.equal(pruned.usageDeleted, 1);

      const remainingSessions = storage.db.prepare("SELECT session_id FROM sessions").all();
      assert.deepEqual(remainingSessions.map((r) => r.session_id), ["s-active"]);
    } finally {
      storage.close();
      rmSync(tmp, { recursive: true, force: true });
    }
  });
});
