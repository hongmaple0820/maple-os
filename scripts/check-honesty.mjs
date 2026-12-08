/**
 * Truth Honesty Invariant Gate for Magpie Deck.
 * Validates:
 *   1. `validateUnifiedSession` enforces `source.kind` required,
 *      `source.kind === "mtime" => phase === "unknown"`,
 *      and `phase === "unknown"` on non-mtime/none requires closed-set `unknown.reason` code.
 *   2. `TruthEngine` (when @magpie-deck/core is present) enforces honesty downgrades
 *      and `auditHonesty()` reports 0 violations.
 *   3. Any live/fixture sessions in MAGPIE_DECK_HOME SQLite DB (if present) have 0 violations.
 *
 * Usage: node scripts/check-honesty.mjs
 */
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

const UNKNOWN_ROOTS = new Set([
  "no-truth-source",
  "no-evidence",
  "unread",
  "tap-mismatch",
  "decode",
  "seq-gap",
]);

function isClosedReasonCode(reason) {
  if (typeof reason !== "string" || reason.length === 0) return false;
  if (/\s/.test(reason) || /[\u0000-\u001f\u007f]/.test(reason)) return false;
  if (UNKNOWN_ROOTS.has(reason)) return true;
  if (reason.startsWith("decode:") && reason.length > "decode:".length) return true;
  if (reason.startsWith("seq-gap:") && reason.length > "seq-gap:".length) return true;
  return false;
}

function checkSessionRow(row) {
  const violations = [];
  const id = `${row?.client ?? "?"}/${row?.id ?? "?"}`;
  const kind = row?.source?.kind ?? row?.source_kind;
  const phase = row?.phase;

  if (!kind) {
    violations.push(`[no-source] ${id}: missing source.kind`);
  }
  if (kind === "mtime" && phase && phase !== "unknown") {
    violations.push(`[mtime-claims-phase] ${id}: source.kind === "mtime" but phase === "${phase}"`);
  }
  if (kind === "none" && (phase === "running" || phase === "waiting")) {
    violations.push(`[none-claims-active] ${id}: source.kind === "none" cannot claim phase === "${phase}"`);
  }
  if (phase === "unknown") {
    const reason = row?.unknown?.reason ?? row?.unknown_reason ?? null;
    if (!reason) {
      if (kind !== "mtime" && kind !== "none") {
        violations.push(`[unknown-without-reason] ${id}: phase=unknown with source=${kind} requires unknown.reason`);
      }
    } else if (!isClosedReasonCode(reason)) {
      violations.push(`[reason-not-a-code] ${id}: unknown.reason=${JSON.stringify(reason)} is not a closed-set code`);
    }
  }
  return violations;
}

const failures = [];

// 1. Validate @magpie-deck/contracts `validateUnifiedSession`
const contractsEntry = join(root, "packages", "contracts", "src", "index.mjs");
if (!existsSync(contractsEntry)) {
  failures.push(`Missing contracts entrypoint: ${contractsEntry}`);
} else {
  const contracts = await import(pathToFileURL(contractsEntry).href);
  if (typeof contracts.validateUnifiedSession !== "function") {
    failures.push("@magpie-deck/contracts must export validateUnifiedSession");
  } else {
    const base = {
      id: "sess-honesty-1",
      environmentId: "env_0123456789abcdef",
      hostLabel: "dev-rig",
      client: "claude-code",
      title: "Honesty Gate Probe",
      projectPath: "/workspace/magpie-deck",
      originMode: "attached-external",
    };

    const missingSource = contracts.validateUnifiedSession({ ...base, phase: "running" });
    if (missingSource.ok) {
      failures.push("validateUnifiedSession failed to reject session missing source.kind");
    }

    const mtimeActive = contracts.validateUnifiedSession({
      ...base,
      phase: "running",
      source: { kind: "mtime", verified: false, observedAt: Date.now() },
    });
    if (mtimeActive.ok) {
      failures.push('validateUnifiedSession failed to reject source.kind==="mtime" with phase==="running"');
    }

    const mtimeUnknown = contracts.validateUnifiedSession({
      ...base,
      phase: "unknown",
      source: { kind: "mtime", verified: false, observedAt: Date.now() },
    });
    if (!mtimeUnknown.ok) {
      failures.push(`validateUnifiedSession rejected valid mtime+unknown session: ${mtimeUnknown.errors.join("; ")}`);
    }

    const unknownMissingReason = contracts.validateUnifiedSession({
      ...base,
      phase: "unknown",
      source: { kind: "events", verified: true, observedAt: Date.now() },
    });
    if (unknownMissingReason.ok) {
      failures.push('validateUnifiedSession failed to reject phase==="unknown" on source==="events" without unknown.reason');
    }

    const unknownProse = contracts.validateUnifiedSession({
      ...base,
      phase: "unknown",
      source: { kind: "events", verified: true, observedAt: Date.now() },
      unknown: { reason: "cannot read session log" },
    });
    if (unknownProse.ok) {
      failures.push("validateUnifiedSession failed to reject whitespace prose in unknown.reason");
    }

    const unknownValidCode = contracts.validateUnifiedSession({
      ...base,
      phase: "unknown",
      source: { kind: "events", verified: true, observedAt: Date.now() },
      unknown: { reason: "seq-gap:expected:5:got:7" },
    });
    if (!unknownValidCode.ok) {
      failures.push(`validateUnifiedSession rejected valid closed-set code: ${unknownValidCode.errors.join("; ")}`);
    }
  }
}

// 2. Validate @magpie-deck/core `TruthEngine` if present
const coreEntry = join(root, "packages", "core", "src", "index.mjs");
if (existsSync(coreEntry)) {
  const core = await import(pathToFileURL(coreEntry).href);
  if (typeof core.createStorage === "function" && core.TruthEngine) {
    const tmp = mkdtempSync(join(tmpdir(), "magpie-deck-honesty-"));
    let storage;
    try {
      storage = core.createStorage(join(tmp, "honesty.sqlite"));
      const engine =
        typeof core.TruthEngine === "function"
          ? (() => {
              try {
                return new core.TruthEngine({ storage });
              } catch {
                return core.TruthEngine({ storage });
              }
            })()
          : null;

      if (engine && typeof engine.upsertSession === "function") {
        // Probe mtime honesty downgrade / rejection
        let threw = false;
        let result;
        try {
          result = engine.upsertSession({
            id: "probe-mtime",
            environmentId: "env_0123456789abcdef",
            hostLabel: "dev-rig",
            client: "codex",
            title: "Mtime Probe",
            projectPath: "/workspace/magpie-deck",
            originMode: "attached-external",
            phase: "running",
            source: { kind: "mtime", verified: false, observedAt: Date.now() },
          });
        } catch {
          threw = true;
        }

        if (!threw && result) {
          const persisted = result.session ?? result;
          if (persisted.phase && persisted.phase !== "unknown") {
            failures.push(`TruthEngine allowed mtime source with phase=${persisted.phase}`);
          }
        }

        if (typeof engine.listSessions === "function") {
          const rows = engine.listSessions();
          for (const row of Array.isArray(rows) ? rows : rows?.sessions ?? []) {
            failures.push(...checkSessionRow(row));
          }
        }
        if (typeof engine.auditHonesty === "function") {
          const audit = engine.auditHonesty();
          if (audit && audit.ok === false) {
            failures.push(`TruthEngine.auditHonesty() reported failure: ${JSON.stringify(audit.violations ?? audit)}`);
          }
        }
      }
    } finally {
      try {
        storage?.close?.();
      } catch {
        /* ignore */
      }
      rmSync(tmp, { recursive: true, force: true });
    }
  }
} else {
  console.log("Note: packages/core not yet present; verified @magpie-deck/contracts honesty invariants.");
}

// 3. Scan live MAGPIE_DECK_HOME sqlite database if present
const deckHome = process.env.MAGPIE_DECK_HOME;
if (deckHome && existsSync(deckHome)) {
  for (const candidate of ["magpie-deck.sqlite", "deck.sqlite", "state.sqlite"]) {
    const dbFile = join(deckHome, candidate);
    if (!existsSync(dbFile)) continue;
    const { DatabaseSync } = await import("node:sqlite");
    const db = new DatabaseSync(dbFile, { readOnly: true });
    try {
      const hasTable = db
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name='sessions'")
        .get();
      if (hasTable) {
        const rows = db.prepare("SELECT * FROM sessions").all();
        console.log(`Scanned ${rows.length} live session(s) in ${dbFile}`);
        for (const row of rows) {
          failures.push(...checkSessionRow(row));
        }
      }
    } finally {
      db.close();
    }
  }
}

if (failures.length > 0) {
  console.error(`Honesty check failed with ${failures.length} violation(s):`);
  for (const f of failures) console.error(`  - ${f}`);
  process.exit(1);
}

console.log("Honesty check passed: 0 violations.");
