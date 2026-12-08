/**
 * High-throughput compressed simulation soak test for Magpie Deck (@magpie-deck/core).
 * Exercises incremental log tailing, TruthEngine updates, ApprovalGate fence lifecycle,
 * UsageLedger pricing, RingBuffer/NumericRingBuffer bounds, SQLite WAL truncation,
 * record pruning, heap drift bounds, and truth honesty audit.
 *
 * Usage: node scripts/soak-compressed.mjs
 */
import assert from "node:assert/strict";
import { appendFileSync, existsSync, mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  NumericRingBuffer,
  RingBuffer,
  createApprovalGate,
  createStorage,
  createTruthEngine,
  createUsageLedger,
  readIncrementalTail,
} from "../packages/core/src/index.mjs";

const WARMUP_ITERATIONS = 500;
const SOAK_ITERATIONS = 5000;
const TOTAL_ITERATIONS = WARMUP_ITERATIONS + SOAK_ITERATIONS;
const RING_CAPACITY = 128;
const MAX_HEAP_GROWTH_BYTES = 10 * 1024 * 1024; // 10 MiB

const ENV_ID = "env_soak0123456789";
const PRICE_BOOK = {
  "anthropic/claude-sonnet-4-5": {
    inputPer1M: 3,
    outputPer1M: 15,
    cacheReadPer1M: 0.3,
    quality: "exact",
  },
  "openai/gpt-5": {
    inputPer1M: 2.5,
    outputPer1M: 10,
    quality: "exact",
  },
};

function mb(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

async function main() {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), "magpie-deck-soak-"));
  const dbPath = path.join(tmpDir, "soak.sqlite");
  const walPath = `${dbPath}-wal`;
  const logPath = path.join(tmpDir, "agent-events.jsonl");

  let storage = null;
  const startedAt = Date.now();

  try {
    writeFileSync(logPath, "", "utf8");

    storage = createStorage(dbPath);
    const truthEngine = createTruthEngine({ storage, ringCapacity: RING_CAPACITY });
    const approvalGate = createApprovalGate({ storage, defaultTimeoutMs: 60_000 });
    const usageLedger = createUsageLedger({ storage, priceBook: PRICE_BOOK });

    const objRing = new RingBuffer(RING_CAPACITY);
    const numRing = new NumericRingBuffer(RING_CAPACITY);

    let tailCursor = null;
    let totalTailLines = 0;
    let baselineHeapUsed = null;
    let maxObservedHeapUsed = 0;
    let lastTruncateResult = null;
    let totalPruned = { asksDeleted: 0, sessionsDeleted: 0, usageDeleted: 0 };

    const t0 = performance.now();

    for (let i = 0; i < TOTAL_ITERATIONS; i += 1) {
      const simNow = startedAt + i * 1000;
      const slot = i % 16;
      const sessionId = `sess-soak-${slot}`;
      const isMtimeSlot = slot === 15;

      // 1. Append simulated log event and read incrementally
      const logLine = JSON.stringify({ seq: i + 1, sessionId, phase: i % 3 === 0 ? "waiting" : "running", ts: simNow });
      appendFileSync(logPath, `${logLine}\n`, "utf8");
      const tail = readIncrementalTail(logPath, tailCursor);
      tailCursor = tail.cursor;
      totalTailLines += tail.lines.length;

      // Periodically rotate/truncate log file to prevent unbounded disk file growth & test reset
      if ((i + 1) % 1000 === 0) {
        writeFileSync(logPath, "", "utf8");
      }

      // 2. TruthEngine session update (honest mtime slot vs verified events slot)
      if (isMtimeSlot) {
        truthEngine.upsertSession({
          id: sessionId,
          environmentId: ENV_ID,
          hostLabel: "soak-rig",
          client: "codex",
          originMode: "attached-external",
          title: `Mtime Session ${slot}`,
          projectPath: tmpDir,
          phase: "unknown",
          source: { kind: "mtime", verified: false, observedAt: simNow },
        });
      } else {
        const phase = i % 4 === 0 ? "ended" : i % 2 === 0 ? "waiting" : "running";
        truthEngine.upsertSession({
          id: sessionId,
          environmentId: ENV_ID,
          hostLabel: "soak-rig",
          client: "claude-code",
          originMode: "attached-external",
          title: `Soak Session ${slot}`,
          projectPath: tmpDir,
          phase,
          source: { kind: "events", verified: true, seq: i + 1, observedAt: simNow },
        });
      }

      // 3. RingBuffer & NumericRingBuffer bounds checks
      objRing.push({ iter: i, sessionId, ts: simNow });
      numRing.push((i % 97) + 0.25);
      assert.ok(objRing.size <= RING_CAPACITY, `objRing exceeded capacity: ${objRing.size}`);
      assert.ok(numRing.size <= RING_CAPACITY, `numRing exceeded capacity: ${numRing.size}`);

      // 4. ApprovalGate create / resolve / expire lifecycle
      const askId = `ask-soak-${i}`;
      const isHigh = i % 10 === 0;
      const ask = approvalGate.createAsk({
        askId,
        sessionId,
        environmentId: ENV_ID,
        toolName: isHigh ? "bash" : "read_file",
        summary: isHigh ? "Hard reset" : "Read file",
        rawArguments: isHigh ? "git reset --hard" : "git status",
        now: simNow,
        timeoutMs: 5_000,
      });

      if (i % 5 === 0) {
        // Leave every 5th ask to expire naturally via expireStaleAsks
        approvalGate.expireStaleAsks(simNow + 10_000);
      } else {
        const decision = approvalGate.decideAsk({
          askId,
          fenceToken: ask.fenceToken,
          action: "allow-once",
          bySurface: "desktop-hud",
          actorId: "soak-tester",
          now: simNow + 10,
        });
        assert.equal(decision.ok, true);
      }

      // 5. UsageLedger record (alternating priced vs unpriced)
      const isPriced = i % 3 !== 0;
      usageLedger.recordUsage({
        entryId: `usg-soak-${i}`,
        sessionId,
        provider: isPriced ? "anthropic" : "local-ollama",
        model: isPriced ? "claude-sonnet-4-5" : "qwen-coder-local",
        tokensIn: 250 + (i % 100),
        tokensOut: 80 + (i % 50),
        cacheRead: isPriced ? 120 : 0,
        observedAt: simNow,
      });

      // 6. Periodic pruning + WAL checkpoint truncate
      if ((i + 1) % 500 === 0) {
        const pruned = storage.pruneOldRecords({ maxAgeMs: 60_000, now: simNow });
        totalPruned.asksDeleted += pruned.asksDeleted;
        totalPruned.sessionsDeleted += pruned.sessionsDeleted;
        totalPruned.usageDeleted += pruned.usageDeleted;
        lastTruncateResult = storage.walCheckpointTruncate();
      }

      // Capture post-warmup memory baseline
      if (i + 1 === WARMUP_ITERATIONS) {
        global.gc?.();
        baselineHeapUsed = process.memoryUsage().heapUsed;
        maxObservedHeapUsed = baselineHeapUsed;
      } else if (i + 1 > WARMUP_ITERATIONS && (i + 1) % 500 === 0) {
        global.gc?.();
        const currentHeap = process.memoryUsage().heapUsed;
        if (currentHeap > maxObservedHeapUsed) {
          maxObservedHeapUsed = currentHeap;
        }
      }
    }

    // Final prune + WAL checkpoint truncate
    const finalSimNow = startedAt + TOTAL_ITERATIONS * 1000;
    const finalPruned = storage.pruneOldRecords({ maxAgeMs: 60_000, now: finalSimNow });
    totalPruned.asksDeleted += finalPruned.asksDeleted;
    totalPruned.sessionsDeleted += finalPruned.sessionsDeleted;
    totalPruned.usageDeleted += finalPruned.usageDeleted;

    lastTruncateResult = storage.walCheckpointTruncate();
    assert.ok(lastTruncateResult !== null, "walCheckpointTruncate must return a result");
    assert.equal(lastTruncateResult.busy, 0, `WAL checkpoint reported busy=${lastTruncateResult.busy}`);

    const walSizeBytes = existsSync(walPath) ? statSync(walPath).size : 0;
    assert.equal(walSizeBytes, 0, `Expected truncated WAL size 0 bytes, got ${walSizeBytes}`);

    // Verify ring buffer bounds
    assert.equal(objRing.size, RING_CAPACITY);
    assert.equal(objRing.snapshot().length, RING_CAPACITY);
    assert.equal(numRing.size, RING_CAPACITY);
    assert.equal(numRing.snapshot().length, RING_CAPACITY);

    const metrics = truthEngine.getMetrics();
    assert.equal(metrics.totalEvents, TOTAL_ITERATIONS);
    assert.ok(metrics.recentEvents.length <= RING_CAPACITY, "TruthEngine event ring exceeded capacity");
    assert.ok((metrics.upsertLatencyMs.count ?? 0) <= RING_CAPACITY, "TruthEngine latency ring exceeded capacity");

    // Verify Truth Honesty Audit
    const honestyAudit = truthEngine.auditHonesty();
    assert.equal(honestyAudit.ok, true, `Honesty violations: ${honestyAudit.violations.join("; ")}`);
    assert.equal(honestyAudit.violations.length, 0);

    // Verify usage summary consistency
    const usageSummary = usageLedger.summarizeUsage({ period: "24h", now: finalSimNow });
    assert.ok(usageSummary.entryCount > 0);
    assert.ok(usageSummary.unpricedCount > 0);

    // Verify memory drift bounded (< 10 MiB)
    global.gc?.();
    const endHeapUsed = process.memoryUsage().heapUsed;
    const heapGrowthBytes = endHeapUsed - baselineHeapUsed;
    assert.ok(
      heapGrowthBytes < MAX_HEAP_GROWTH_BYTES,
      `Heap growth ${mb(heapGrowthBytes)} exceeded limit ${mb(MAX_HEAP_GROWTH_BYTES)} (baseline=${mb(baselineHeapUsed)}, end=${mb(endHeapUsed)})`,
    );

    const elapsedMs = Math.round(performance.now() - t0);
    console.log(
      [
        `Soak simulation passed (${TOTAL_ITERATIONS} iterations in ${elapsedMs} ms):`,
        `- Tail lines read: ${totalTailLines}`,
        `- RingBuffer/NumericRingBuffer capacity=${RING_CAPACITY}, totalPushed=${objRing.totalPushed}`,
        `- Pruned records: asks=${totalPruned.asksDeleted}, sessions=${totalPruned.sessionsDeleted}, usage=${totalPruned.usageDeleted}`,
        `- WAL checkpoint(TRUNCATE): busy=${lastTruncateResult.busy}, walSizeBytes=${walSizeBytes}`,
        `- Heap drift: baseline=${mb(baselineHeapUsed)}, end=${mb(endHeapUsed)}, delta=${mb(heapGrowthBytes)} (< 10.00 MiB)`,
        `- TruthEngine auditHonesty: checked=${honestyAudit.checked}, violations=${honestyAudit.violations.length}`,
      ].join("\n"),
    );
  } finally {
    try {
      storage?.close?.();
    } catch {
      /* ignore */
    }
    rmSync(tmpDir, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
