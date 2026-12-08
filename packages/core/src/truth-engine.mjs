/**
 * @fileoverview Cross-client Truth Engine for Magpie Deck (@magpie-deck/core).
 * Enforces strict truth honesty invariants and bounded incremental tail reads.
 */

import { closeSync, fstatSync, openSync, readSync } from "node:fs";
import { StringDecoder } from "node:string_decoder";
import {
  ORIGIN_MODES,
  PHASES,
  SOURCE_KINDS,
  isValidUnknownReason,
  validateUnifiedSession,
} from "@magpie-deck/contracts";
import { NumericRingBuffer, RingBuffer } from "./ring-buffer.mjs";

const TAIL_CHUNK_BYTES = 64 * 1024;

/**
 * Error thrown when a session update violates Truth Honesty invariants.
 */
export class HonestyViolationError extends Error {
  /**
   * @param {string[]} violations
   */
  constructor(violations) {
    const list = Array.isArray(violations) ? violations : [String(violations)];
    super(`Truth honesty violation: ${list.join("; ")}`);
    this.name = "HonestyViolationError";
    this.code = "HONESTY_VIOLATION";
    this.violations = list;
  }
}

/**
 * Force-normalize an mtime-only session so it never fabricates an active phase.
 * @param {object} session
 * @returns {object}
 */
export function normalizeMtimeSession(session) {
  const src = session && typeof session.source === "object" && session.source !== null
    ? session.source
    : {};
  return {
    ...session,
    phase: "unknown",
    source: {
      ...src,
      kind: "mtime",
      verified: false,
      observedAt: typeof src.observedAt === "number" && Number.isFinite(src.observedAt)
        ? src.observedAt
        : Date.now(),
    },
    unknown: { reason: "no-truth-source" },
  };
}

/**
 * Incrementally read newly appended lines from a file using a cursor bookmark
 * `{ inode, size, offset, partialLine }`. Never loads the full file into memory.
 * Resets cleanly if the file is truncated or its inode changes.
 *
 * @param {string} filePath
 * @param {{ inode?: number | null, size?: number, offset?: number, partialLine?: string } | null} [cursor]
 * @returns {{
 *   lines: string[],
 *   cursor: { inode: number, size: number, offset: number, partialLine: string },
 *   reset: boolean,
 * }}
 */
export function readIncrementalTail(filePath, cursor = null) {
  const fd = openSync(filePath, "r");
  try {
    const stat = fstatSync(fd);
    const inode = Number(stat.ino);
    const size = Number(stat.size);

    let offset = cursor && Number.isInteger(cursor.offset) && cursor.offset >= 0
      ? cursor.offset
      : 0;
    let partialLine = cursor && typeof cursor.partialLine === "string"
      ? cursor.partialLine
      : "";
    let reset = false;

    const inodeChanged =
      cursor !== null &&
      cursor !== undefined &&
      cursor.inode !== null &&
      cursor.inode !== undefined &&
      Number(cursor.inode) !== inode;
    const truncated = size < offset;

    if (inodeChanged || truncated) {
      offset = 0;
      partialLine = "";
      reset = true;
    }

    if (offset >= size) {
      return {
        lines: [],
        cursor: { inode, size, offset, partialLine },
        reset,
      };
    }

    const decoder = new StringDecoder("utf8");
    const chunkBuf = Buffer.allocUnsafe(Math.min(TAIL_CHUNK_BYTES, size - offset));
    let decoded = "";

    let pos = offset;
    while (pos < size) {
      const toRead = Math.min(chunkBuf.length, size - pos);
      const bytesRead = readSync(fd, chunkBuf, 0, toRead, pos);
      if (bytesRead <= 0) break;
      decoded += decoder.write(chunkBuf.subarray(0, bytesRead));
      pos += bytesRead;
    }
    decoded += decoder.end();

    const combined = partialLine + decoded;
    const parts = combined.split(/\r?\n/);
    const nextPartial = parts.pop() ?? "";

    return {
      lines: parts,
      cursor: {
        inode,
        size,
        offset: pos,
        partialLine: nextPartial,
      },
      reset,
    };
  } finally {
    closeSync(fd);
  }
}

function checkHonestyInvariants(session) {
  const violations = [];
  if (!session || typeof session !== "object") {
    return ["session must be an object"];
  }
  const kind = session?.source?.kind;
  const phase = session?.phase;

  if (!kind || !SOURCE_KINDS.includes(kind)) {
    violations.push(`missing or invalid source.kind (${String(kind)})`);
  }
  if (!phase || !PHASES.includes(phase)) {
    violations.push(`missing or invalid phase (${String(phase)})`);
  }
  if (kind === "mtime" && phase !== "unknown") {
    violations.push(`source.kind === "mtime" requires phase === "unknown" (got "${phase}")`);
  }
  if (kind === "none" && (phase === "running" || phase === "waiting")) {
    violations.push(`source.kind === "none" cannot claim phase "${phase}"`);
  }
  if (phase === "unknown" && kind !== "mtime" && kind !== "none") {
    const reason = session?.unknown?.reason;
    if (!reason) {
      violations.push(`phase === "unknown" with source.kind === "${kind}" requires unknown.reason`);
    } else if (!isValidUnknownReason(reason)) {
      violations.push(`unknown.reason "${String(reason)}" is not a valid closed-set code`);
    }
  }
  if (session.unknown !== undefined) {
    if (!session.unknown || typeof session.unknown !== "object" || !isValidUnknownReason(session.unknown.reason)) {
      violations.push(`unknown.reason "${String(session?.unknown?.reason)}" must be a closed-set code without whitespace`);
    }
  }
  return violations;
}

/**
 * TruthEngine class managing verified session state projection in SQLite
 * with bounded RingBuffer event/latency tracking.
 */
export class TruthEngine {
  #storage;
  #eventRing;
  #latencyRing;
  #hostLabels = new Map();

  /**
   * @param {{ storage: ReturnType<import("./storage.mjs").createStorage>, ringCapacity?: number }} options
   */
  constructor({ storage, ringCapacity = 256 }) {
    if (!storage || !storage.db || typeof storage.transaction !== "function") {
      throw new TypeError("TruthEngine requires a valid storage instance");
    }
    this.#storage = storage;
    this.#eventRing = new RingBuffer(ringCapacity);
    this.#latencyRing = new NumericRingBuffer(ringCapacity);
  }

  /**
   * Validate and persist a session update into SQLite `sessions`.
   * Rejects any honesty violation (e.g. `source.kind === "mtime"` with non-`unknown` phase).
   * @param {object} inputSession
   * @returns {{ ok: true, session: object }}
   */
  upsertSession(inputSession) {
    const t0 = performance.now();
    const honestyViolations = checkHonestyInvariants(inputSession);
    if (honestyViolations.length > 0) {
      throw new HonestyViolationError(honestyViolations);
    }

    const candidate = {
      ...inputSession,
      hostLabel: inputSession.hostLabel ?? inputSession.environmentId,
    };
    const checked = validateUnifiedSession(candidate);
    if (!checked.ok) {
      const hasHonestyMsg = checked.errors.some((e) => e.startsWith("Honesty violation:"));
      if (hasHonestyMsg) {
        throw new HonestyViolationError(checked.errors);
      }
      throw new Error(`Invalid UnifiedSession: ${checked.errors.join("; ")}`);
    }

    const session = checked.value;
    const unknownReason =
      session.phase === "unknown"
        ? (session.unknown?.reason ?? (session.source.kind === "mtime" ? "no-truth-source" : null))
        : null;
    const lastSeq = Number.isInteger(session.source.seq) ? session.source.seq : 0;
    const updatedAt = session.source.observedAt;

    if (session.hostLabel) {
      this.#hostLabels.set(session.environmentId, session.hostLabel);
      if (this.#hostLabels.size > 512) {
        const firstKey = this.#hostLabels.keys().next().value;
        this.#hostLabels.delete(firstKey);
      }
    }

    this.#storage.transaction((db) => {
      db.prepare(
        `INSERT INTO sessions (
          session_id, environment_id, client, origin_mode, title, project_path,
          worktree_path, phase, source_kind, verified, unknown_reason, last_seq, updated_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(session_id) DO UPDATE SET
          environment_id = excluded.environment_id,
          client = excluded.client,
          origin_mode = excluded.origin_mode,
          title = excluded.title,
          project_path = excluded.project_path,
          worktree_path = excluded.worktree_path,
          phase = excluded.phase,
          source_kind = excluded.source_kind,
          verified = excluded.verified,
          unknown_reason = excluded.unknown_reason,
          last_seq = excluded.last_seq,
          updated_at = excluded.updated_at`,
      ).run(
        session.id,
        session.environmentId,
        session.client,
        session.originMode,
        session.title,
        session.projectPath,
        session.worktreePath ?? null,
        session.phase,
        session.source.kind,
        session.source.verified ? 1 : 0,
        unknownReason,
        lastSeq,
        updatedAt,
      );
    });

    const normalizedSession = {
      ...session,
      ...(unknownReason ? { unknown: { reason: unknownReason } } : {}),
    };

    this.#eventRing.push({
      type: "session.upserted",
      sessionId: session.id,
      phase: session.phase,
      sourceKind: session.source.kind,
      at: updatedAt,
    });
    this.#latencyRing.push(performance.now() - t0);

    return { ok: true, session: normalizedSession };
  }

  #rowToSession(row) {
    const hostLabel = this.#hostLabels.get(row.environment_id) ?? row.environment_id;
    const session = {
      id: row.session_id,
      environmentId: row.environment_id,
      hostLabel,
      client: row.client,
      originMode: row.origin_mode,
      title: row.title,
      projectPath: row.project_path,
      ...(row.worktree_path ? { worktreePath: row.worktree_path } : {}),
      phase: row.phase,
      presence: row.phase === "ended" ? "offline" : row.phase === "unknown" ? null : "online",
      source: {
        kind: row.source_kind,
        verified: row.verified === 1,
        seq: Number(row.last_seq ?? 0),
        observedAt: Number(row.updated_at),
      },
      ...(row.unknown_reason ? { unknown: { reason: row.unknown_reason } } : {}),
    };
    return session;
  }

  /**
   * List sessions from SQLite with optional filters.
   * @param {{ phase?: string, client?: string, environmentId?: string }} [filters]
   * @returns {object[]}
   */
  listSessions(filters = {}) {
    const clauses = [];
    const params = [];

    if (filters.phase) {
      clauses.push("phase = ?");
      params.push(filters.phase);
    }
    if (filters.client) {
      clauses.push("client = ?");
      params.push(filters.client);
    }
    if (filters.environmentId) {
      clauses.push("environment_id = ?");
      params.push(filters.environmentId);
    }

    const whereSql = clauses.length > 0 ? `WHERE ${clauses.join(" AND ")}` : "";
    const rows = this.#storage.db
      .prepare(`SELECT * FROM sessions ${whereSql} ORDER BY updated_at DESC`)
      .all(...params);

    return rows.map((row) => this.#rowToSession(row));
  }

  /**
   * Fetch a single session by ID.
   * @param {string} sessionId
   * @returns {object | null}
   */
  getSession(sessionId) {
    const row = this.#storage.db
      .prepare("SELECT * FROM sessions WHERE session_id = ?")
      .get(sessionId);
    return row ? this.#rowToSession(row) : null;
  }

  /**
   * Audit every persisted session row for truth honesty compliance.
   * @returns {{ ok: boolean, checked: number, violations: string[] }}
   */
  auditHonesty() {
    const rows = this.#storage.db.prepare("SELECT * FROM sessions").all();
    const violations = [];

    for (const row of rows) {
      const id = `${row.client}/${row.session_id}`;
      if (!ORIGIN_MODES.includes(row.origin_mode)) {
        violations.push(`[invalid-origin] ${id}: ${row.origin_mode}`);
      }
      if (!SOURCE_KINDS.includes(row.source_kind)) {
        violations.push(`[invalid-source] ${id}: ${row.source_kind}`);
      }
      if (row.source_kind === "mtime" && row.phase !== "unknown") {
        violations.push(`[mtime-claims-phase] ${id}: source_kind=mtime with phase=${row.phase}`);
      }
      if (row.source_kind === "none" && (row.phase === "running" || row.phase === "waiting")) {
        violations.push(`[none-claims-active] ${id}: source_kind=none with phase=${row.phase}`);
      }
      if (row.phase === "unknown") {
        if (!row.unknown_reason) {
          if (row.source_kind !== "mtime" && row.source_kind !== "none") {
            violations.push(`[unknown-without-reason] ${id}: missing unknown_reason`);
          }
        } else if (!isValidUnknownReason(row.unknown_reason)) {
          violations.push(`[reason-not-a-code] ${id}: ${JSON.stringify(row.unknown_reason)}`);
        }
      }
    }

    return {
      ok: violations.length === 0,
      checked: rows.length,
      violations,
    };
  }

  /**
   * Return bounded ring buffer snapshots and latency stats.
   */
  getMetrics() {
    return {
      recentEvents: this.#eventRing.snapshot(),
      totalEvents: this.#eventRing.totalPushed,
      upsertLatencyMs: this.#latencyRing.stats(),
    };
  }
}

/**
 * Factory helper for creating a TruthEngine instance.
 * @param {{ storage: ReturnType<import("./storage.mjs").createStorage>, ringCapacity?: number }} options
 */
export function createTruthEngine(options) {
  return new TruthEngine(options);
}
