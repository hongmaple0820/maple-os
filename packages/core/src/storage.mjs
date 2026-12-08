/**
 * @fileoverview SQLite WAL storage engine for Magpie Deck (@magpie-deck/core).
 * Uses Node.js built-in `node:sqlite` (`DatabaseSync`) with zero external dependencies.
 */

import { mkdirSync } from "node:fs";
import { dirname } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { SQLITE_PRAGMAS_SQL, SQLITE_SCHEMA_DDL } from "@magpie-deck/contracts";

/**
 * Create and initialize the SQLite WAL database storage.
 * @param {string} dbPath - File path or `":memory:"`
 * @returns {{
 *   db: DatabaseSync,
 *   dbPath: string,
 *   transaction: <T>(fn: (db: DatabaseSync) => T) => T,
 *   walCheckpointTruncate: () => { busy: number, log: number, checkpointed: number } | null,
 *   pruneOldRecords: (options?: { maxAgeMs?: number, now?: number }) => { asksDeleted: number, sessionsDeleted: number, usageDeleted: number },
 *   close: () => void,
 * }}
 */
export function createStorage(dbPath) {
  if (typeof dbPath !== "string" || dbPath.trim().length === 0) {
    throw new TypeError("createStorage(dbPath) requires a non-empty dbPath or ':memory:'");
  }

  if (dbPath !== ":memory:" && !dbPath.startsWith("file:")) {
    mkdirSync(dirname(dbPath), { recursive: true });
  }

  const db = new DatabaseSync(dbPath);
  db.exec(SQLITE_PRAGMAS_SQL);
  db.exec(SQLITE_SCHEMA_DDL);

  let closed = false;
  let txDepth = 0;

  /**
   * Execute `fn(db)` inside an immediate transaction (supports re-entrant savepoints).
   * @template T
   * @param {(db: DatabaseSync) => T} fn
   * @returns {T}
   */
  function transaction(fn) {
    if (typeof fn !== "function") {
      throw new TypeError("storage.transaction(fn) requires a function");
    }
    if (closed) {
      throw new Error("Storage database is closed");
    }

    const isOuter = txDepth === 0;
    const spName = isOuter ? null : `sp_${txDepth}`;
    txDepth += 1;

    if (isOuter) {
      db.exec("BEGIN IMMEDIATE");
    } else {
      db.exec(`SAVEPOINT ${spName}`);
    }

    try {
      const result = fn(db);
      if (isOuter) {
        db.exec("COMMIT");
      } else {
        db.exec(`RELEASE SAVEPOINT ${spName}`);
      }
      return result;
    } catch (err) {
      try {
        if (isOuter) {
          db.exec("ROLLBACK");
        } else {
          db.exec(`ROLLBACK TO SAVEPOINT ${spName}`);
          db.exec(`RELEASE SAVEPOINT ${spName}`);
        }
      } catch {
        /* ignore rollback failure */
      }
      throw err;
    } finally {
      txDepth -= 1;
    }
  }

  /**
   * Truncate the SQLite WAL file back to zero length when possible.
   * @returns {{ busy: number, log: number, checkpointed: number } | null}
   */
  function walCheckpointTruncate() {
    if (closed) return null;
    const row = db.prepare("PRAGMA wal_checkpoint(TRUNCATE)").get();
    if (!row) return null;
    return {
      busy: Number(row.busy ?? 0),
      log: Number(row.log ?? 0),
      checkpointed: Number(row.checkpointed ?? 0),
    };
  }

  /**
   * Prune expired/resolved approval asks, old ended sessions, and old usage entries
   * older than `maxAgeMs` relative to `now`.
   * @param {{ maxAgeMs?: number, now?: number }} [options]
   */
  function pruneOldRecords({ maxAgeMs = 90 * 24 * 60 * 60 * 1000, now = Date.now() } = {}) {
    if (!Number.isFinite(maxAgeMs) || maxAgeMs < 0) {
      throw new RangeError("maxAgeMs must be a non-negative finite number");
    }
    const cutoff = now - maxAgeMs;

    return transaction(() => {
      const askInfo = db
        .prepare(
          `DELETE FROM approval_asks
           WHERE status IN ('resolved', 'expired')
             AND COALESCE(resolved_at, expires_at, created_at) < ?`,
        )
        .run(cutoff);

      const sessionInfo = db
        .prepare(
          `DELETE FROM sessions
           WHERE phase = 'ended'
             AND updated_at < ?
             AND NOT EXISTS (
               SELECT 1 FROM approval_asks a
               WHERE a.session_id = sessions.session_id AND a.status = 'pending'
             )`,
        )
        .run(cutoff);

      const usageInfo = db
        .prepare(`DELETE FROM usage_ledger WHERE observed_at < ?`)
        .run(cutoff);

      return {
        asksDeleted: Number(askInfo.changes ?? 0),
        sessionsDeleted: Number(sessionInfo.changes ?? 0),
        usageDeleted: Number(usageInfo.changes ?? 0),
      };
    });
  }

  function close() {
    if (closed) return;
    closed = true;
    db.close();
  }

  return Object.freeze({
    db,
    dbPath,
    transaction,
    walCheckpointTruncate,
    pruneOldRecords,
    close,
  });
}
