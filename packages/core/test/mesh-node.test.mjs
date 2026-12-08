import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  createMeshNode,
  createPairingUrl,
  createStorage,
  discoverTailscalePeers,
  loadOrCreateIdentity,
  parseTailscaleStatus,
  signChallenge,
  validatePeerRoute,
  verifyChallenge,
} from "@magpie-deck/core";

describe("MeshNode identity, Ed25519, Tailscale, pairing URL, and route guards", () => {
  it("persists environmentId and Ed25519 keypair and verifies challenge signatures", () => {
    const tmp = mkdtempSync(join(tmpdir(), "magpie-core-mesh-"));
    try {
      const id1 = loadOrCreateIdentity(tmp);
      assert.match(id1.environmentId, /^env_[0-9a-f]{16}$/);
      assert.ok(id1.publicKeyHex.length >= 32);

      const id2 = loadOrCreateIdentity(tmp);
      assert.equal(id2.environmentId, id1.environmentId);
      assert.equal(id2.publicKeyHex, id1.publicKeyHex);

      const sig = signChallenge("mesh-challenge-nonce-42", id1.privateKeyPem);
      assert.equal(verifyChallenge("mesh-challenge-nonce-42", sig, id1.publicKeyHex), true);
      assert.equal(verifyChallenge("tampered-nonce", sig, id1.publicKeyHex), false);
      assert.equal(verifyChallenge("mesh-challenge-nonce-42", "deadbeef", id1.publicKeyHex), false);
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  });

  it("parses tailscale status --json and handles missing CLI gracefully", async () => {
    const sample = JSON.stringify({
      Self: {
        HostName: "home-4090",
        DNSName: "home-4090.tailnet.ts.net.",
        TailscaleIPs: ["100.64.0.10"],
        Online: true,
        OS: "windows",
      },
      Peer: {
        "nodekey:abc": {
          ID: "n1",
          HostName: "work-pc",
          DNSName: "work-pc.tailnet.ts.net.",
          TailscaleIPs: ["100.64.0.22"],
          Online: true,
          Active: true,
          OS: "linux",
        },
        "nodekey:def": {
          ID: "n2",
          HostName: "offline-laptop",
          DNSName: "offline-laptop.tailnet.ts.net.",
          TailscaleIPs: ["100.64.0.33"],
          Online: false,
          Active: false,
          OS: "macOS",
        },
      },
    });

    const parsed = parseTailscaleStatus(sample);
    assert.equal(parsed.self.hostName, "home-4090");
    assert.equal(parsed.self.dnsName, "home-4090.tailnet.ts.net");
    assert.equal(parsed.peers.length, 2);
    assert.equal(parsed.onlinePeers.length, 1);
    assert.equal(parsed.onlinePeers[0].hostName, "work-pc");

    const okDiscovery = await discoverTailscalePeers({
      execFileFn: async () => ({ stdout: sample }),
    });
    assert.equal(okDiscovery.ok, true);
    assert.equal(okDiscovery.onlinePeers.length, 1);

    const missingCli = await discoverTailscalePeers({
      execFileFn: async () => {
        const err = new Error("spawn tailscale ENOENT");
        err.code = "ENOENT";
        throw err;
      },
    });
    assert.equal(missingCli.ok, false);
    assert.equal(missingCli.available, false);
    assert.deepEqual(missingCli.peers, []);
  });

  it("enforces fragment-only pairing URLs, HTTPS anti-downgrade, anti-loopback, and trustHash revocation", () => {
    const tmp = mkdtempSync(join(tmpdir(), "magpie-core-mesh-db-"));
    const storage = createStorage(join(tmp, "mesh.sqlite"));
    try {
      const node = createMeshNode({ homeDir: tmp, storage });

      // Anti-downgrade
      assert.equal(validatePeerRoute({ url: "http://100.64.0.10:8443" }).code, "ANTI_DOWNGRADE");
      assert.equal(validatePeerRoute({ url: "ws://100.64.0.10:8443/mesh" }).code, "ANTI_DOWNGRADE");

      // Anti-loopback
      assert.equal(validatePeerRoute({ url: "https://127.0.0.1:8443" }).code, "ANTI_LOOPBACK");
      assert.equal(validatePeerRoute({ url: "wss://localhost:8443/mesh" }).code, "ANTI_LOOPBACK");
      assert.equal(validatePeerRoute({ url: "https://[::1]:8443" }).code, "ANTI_LOOPBACK");

      // Valid pairing URL puts secret exclusively in #pair=... fragment
      const pairingUrl = createPairingUrl({
        baseUrl: "https://home-4090.tailnet.ts.net:8443/pair?ignored=1",
        environmentId: node.identity.environmentId,
        token: "secret-pair-token-xyz",
        publicKeyHex: node.identity.publicKeyHex,
      });
      const parsed = new URL(pairingUrl);
      assert.equal(parsed.search, "");
      assert.ok(parsed.hash.startsWith("#pair="));
      const decoded = JSON.parse(decodeURIComponent(parsed.hash.slice("#pair=".length)));
      assert.equal(decoded.token, "secret-pair-token-xyz");
      assert.equal(decoded.env, node.identity.environmentId);

      assert.throws(() =>
        createPairingUrl({
          baseUrl: "http://home-4090.tailnet.ts.net:8443",
          environmentId: node.identity.environmentId,
          token: "secret",
          publicKeyHex: node.identity.publicKeyHex,
        }),
      );
      assert.throws(() =>
        createPairingUrl({
          baseUrl: "https://127.0.0.1:8443",
          environmentId: node.identity.environmentId,
          token: "secret",
          publicKeyHex: node.identity.publicKeyHex,
        }),
      );

      // Persist peer and confirm trustHash recomputation on route change
      const peer1 = node.upsertMeshPeer({
        environmentId: "env_abcdef0123456789",
        hostLabel: "Work-PC",
        publicKeyHex: node.identity.publicKeyHex,
        routes: [{ type: "tailscale", url: "wss://100.64.0.22:8443/mesh/v1" }],
      });
      assert.equal(peer1.trustRevoked, false);

      const peer2 = node.upsertMeshPeer({
        environmentId: "env_abcdef0123456789",
        hostLabel: "Work-PC",
        publicKeyHex: node.identity.publicKeyHex,
        routes: [{ type: "custom", url: "wss://tunnel.example.com/mesh/v1" }],
      });
      assert.equal(peer2.trustRevoked, true);
      assert.notEqual(peer2.trustHash, peer1.trustHash);
      assert.equal(node.listMeshPeers().length, 1);
    } finally {
      storage.close();
      rmSync(tmp, { recursive: true, force: true });
    }
  });
});
