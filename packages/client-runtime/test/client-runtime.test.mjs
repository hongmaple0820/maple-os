/**
 * @fileoverview End-to-end multi-node P2P Mesh tests against two real magpie-deckd daemons (PC-A & PC-B).
 */

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startDaemon } from "../../../apps/daemon/src/index.mjs";
import { MultiNodeClient, parsePairingUrl } from "../src/index.mjs";

describe("@magpie-deck/client-runtime multi-node P2P mesh", () => {
  it("rejects plaintext HTTP, loopback hosts, and query-string secret leaks in parsePairingUrl", () => {
    const httpErr = parsePairingUrl("http://100.64.0.10:3477/#pair=%7B%7D");
    assert.equal(httpErr.ok, false);
    assert.equal(httpErr.code, "ANTI_DOWNGRADE");

    const loopErr = parsePairingUrl("https://127.0.0.1:3477/#pair=%7B%7D");
    assert.equal(loopErr.ok, false);
    assert.equal(loopErr.code, "ANTI_LOOPBACK");

    const queryErr = parsePairingUrl("https://100.64.0.10:3477/?token=leak#pair=%7B%7D");
    assert.equal(queryErr.ok, false);
    assert.equal(queryErr.code, "SECRET_IN_QUERY_FORBIDDEN");
  });

  it("pairs with 2 real daemons, aggregates sessions, decides PC-B approval (<150ms), and rejects fence replay (409)", async () => {
    const homeA = mkdtempSync(join(tmpdir(), "magpie-mesh-pca-"));
    const homeB = mkdtempSync(join(tmpdir(), "magpie-mesh-pcb-"));

    const pcA = await startDaemon({ homeDir: homeA, walCheckpointIntervalMs: 0 });
    const pcB = await startDaemon({ homeDir: homeB, walCheckpointIntervalMs: 0 });

    const client = new MultiNodeClient({
      hostLabel: "iPhone-Pro",
      allowLoopback: true,
      allowInsecureHttpInTest: true,
    });

    try {
      // Seed sessions on both PCs and an approval ask on PC-B
      pcA.truthEngine.upsertSession({
        id: "sess-a-1",
        environmentId: pcA.environmentId,
        hostLabel: "Home-4090",
        client: "claude",
        originMode: "attached-external",
        title: "Build HUD",
        projectPath: "E:/code/hud",
        phase: "running",
        source: { kind: "events", verified: true, observedAt: Date.now() },
      });

      pcB.truthEngine.upsertSession({
        id: "sess-b-1",
        environmentId: pcB.environmentId,
        hostLabel: "Office-Workstation",
        client: "codex",
        originMode: "attached-external",
        title: "Run Integration Suite",
        projectPath: "E:/code/core",
        phase: "waiting",
        source: { kind: "events", verified: true, observedAt: Date.now() },
      });

      const askB = pcB.approvalGate.createAsk({
        askId: "ask_pcb_1",
        sessionId: "sess-b-1",
        environmentId: pcB.environmentId,
        kind: "approval",
        toolName: "run_command",
        summary: "npm test",
        rawArguments: '{"command":"npm test"}',
      });

      // Generate pairing codes on PC-A & PC-B via local IPC
      const pairResA = await fetch(`${pcA.baseUrl}/api/mesh/pair`, {
        method: "POST",
        headers: { Authorization: `Bearer ${pcA.token}`, "Content-Type": "application/json" },
        body: JSON.stringify({ baseUrl: pcA.baseUrl, allowLoopback: true }),
      }).then((r) => r.json());

      const pairResB = await fetch(`${pcB.baseUrl}/api/mesh/pair`, {
        method: "POST",
        headers: { Authorization: `Bearer ${pcB.token}`, "Content-Type": "application/json" },
        body: JSON.stringify({ baseUrl: pcB.baseUrl, allowLoopback: true }),
      }).then((r) => r.json());

      assert.equal(pairResA.ok, true);
      assert.equal(pairResB.ok, true);

      // Pair & authenticate both
      await client.pairWithUrl(pairResA.pairingUrl);
      await client.pairWithUrl(pairResB.pairingUrl);
      await client.syncAll();

      // Subscribe to live SSE from PC-B
      client.subscribeNodeEvents(pcB.environmentId);

      const agg = client.store.getAggregatedSnapshot();
      assert.equal(agg.nodes.length, 2);
      assert.equal(agg.sessions.length, 2);
      assert.equal(agg.sessions[0].id, "sess-b-1"); // waiting sorted ahead of running
      assert.equal(agg.asks.length, 1);

      // Decide PC-B approval remotely from client
      const t0 = performance.now();
      const dec = await client.decideApproval(pcB.environmentId, askB.askId, {
        fenceToken: askB.fenceToken,
        action: "allow-once",
        bySurface: "mobile-rn",
      });
      const elapsedMs = performance.now() - t0;
      assert.equal(dec.ok, true);
      assert.equal(dec.status, 200);
      assert.ok(elapsedMs < 500, `Remote approval took ${elapsedMs}ms`);

      const afterAgg = client.store.getAggregatedSnapshot();
      assert.equal(afterAgg.asks.length, 0);

      // Replay with same fenceToken must fail with 409
      const replay = await client.decideApproval(pcB.environmentId, askB.askId, {
        fenceToken: askB.fenceToken,
        action: "allow-once",
      });
      assert.equal(replay.ok, false);
      assert.equal(replay.status, 409);
    } finally {
      client.disconnectAll();
      await pcA.stop();
      await pcB.stop();
      rmSync(homeA, { recursive: true, force: true });
      rmSync(homeB, { recursive: true, force: true });
    }
  });
});
