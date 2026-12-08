/**
 * @fileoverview P2P Multi-Node Mesh identity, Ed25519 challenge auth, Tailscale discovery,
 * URL fragment pairing, and anti-downgrade / anti-loopback route enforcement.
 */

import { execFile } from "node:child_process";
import {
  createHash,
  createPrivateKey,
  createPublicKey,
  generateKeyPairSync,
  randomBytes,
  sign as cryptoSign,
  verify as cryptoVerify,
} from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { promisify } from "node:util";
import { validateMeshPeer } from "@magpie-deck/contracts";

const execFileAsync = promisify(execFile);

const LOOPBACK_HOSTS = new Set(["localhost", "127.0.0.1", "::1", "[::1]", "0.0.0.0"]);

function isLoopbackHost(hostname) {
  const host = String(hostname ?? "").toLowerCase();
  if (LOOPBACK_HOSTS.has(host)) return true;
  if (host.startsWith("127.")) return true;
  return false;
}

/**
 * Load or atomically create a persistent node identity (`env_<16hex>` + Ed25519 keypair).
 * @param {string} homeDir
 * @returns {{
 *   environmentId: string,
 *   publicKeyHex: string,
 *   publicKeyPem: string,
 *   privateKeyPem: string,
 *   createdAt: number,
 * }}
 */
export function loadOrCreateIdentity(homeDir) {
  if (typeof homeDir !== "string" || homeDir.trim().length === 0) {
    throw new TypeError("loadOrCreateIdentity(homeDir) requires a non-empty directory path");
  }
  mkdirSync(homeDir, { recursive: true });
  const idPath = join(homeDir, "identity.json");

  if (existsSync(idPath)) {
    const parsed = JSON.parse(readFileSync(idPath, "utf8"));
    if (
      parsed &&
      typeof parsed.environmentId === "string" &&
      /^env_[0-9a-f]{16}$/i.test(parsed.environmentId) &&
      typeof parsed.publicKeyHex === "string" &&
      typeof parsed.privateKeyPem === "string"
    ) {
      return parsed;
    }
  }

  const environmentId = `env_${randomBytes(8).toString("hex")}`;
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const publicKeyDer = publicKey.export({ format: "der", type: "spki" });
  const publicKeyPem = publicKey.export({ format: "pem", type: "spki" }).toString();
  const privateKeyPem = privateKey.export({ format: "pem", type: "pkcs8" }).toString();

  const identity = {
    version: 1,
    environmentId,
    publicKeyHex: Buffer.from(publicKeyDer).toString("hex"),
    publicKeyPem,
    privateKeyPem,
    createdAt: Date.now(),
  };

  const tmpPath = `${idPath}.tmp-${process.pid}-${randomBytes(4).toString("hex")}`;
  writeFileSync(tmpPath, JSON.stringify(identity, null, 2), { encoding: "utf8", mode: 0o600 });
  renameSync(tmpPath, idPath);
  return identity;
}

/**
 * Sign a challenge string or buffer using an Ed25519 private key (PEM or KeyObject).
 * @param {string | Uint8Array} challenge
 * @param {string | import("node:crypto").KeyObject} privateKey
 * @returns {string} Hex-encoded signature
 */
export function signChallenge(challenge, privateKey) {
  const data = typeof challenge === "string" ? Buffer.from(challenge, "utf8") : Buffer.from(challenge);
  const keyObj = typeof privateKey === "string" ? createPrivateKey(privateKey) : privateKey;
  return cryptoSign(null, data, keyObj).toString("hex");
}

/**
 * Verify an Ed25519 challenge signature using the peer's SPKI DER hex public key.
 * @param {string | Uint8Array} challenge
 * @param {string} signatureHex
 * @param {string} publicKeyHex
 * @returns {boolean}
 */
export function verifyChallenge(challenge, signatureHex, publicKeyHex) {
  try {
    if (
      typeof signatureHex !== "string" ||
      typeof publicKeyHex !== "string" ||
      !/^[0-9a-f]+$/i.test(signatureHex) ||
      !/^[0-9a-f]+$/i.test(publicKeyHex)
    ) {
      return false;
    }
    const data = typeof challenge === "string" ? Buffer.from(challenge, "utf8") : Buffer.from(challenge);
    const keyObj = createPublicKey({
      key: Buffer.from(publicKeyHex, "hex"),
      format: "der",
      type: "spki",
    });
    return cryptoVerify(null, data, keyObj, Buffer.from(signatureHex, "hex"));
  } catch {
    return false;
  }
}

/**
 * Parse output of `tailscale status --json`.
 * @param {string | object} jsonOrObj
 * @returns {{
 *   self: { id: string | null, hostName: string, dnsName: string, tailscaleIPs: string[], online: boolean, os: string | null } | null,
 *   peers: Array<{ id: string, hostName: string, dnsName: string, tailscaleIPs: string[], online: boolean, os: string | null, active: boolean }>,
 *   onlinePeers: Array<object>,
 * }}
 */
export function parseTailscaleStatus(jsonOrObj) {
  const data = typeof jsonOrObj === "string" ? JSON.parse(jsonOrObj) : jsonOrObj;
  if (!data || typeof data !== "object") {
    throw new TypeError("Invalid tailscale status payload");
  }

  const normalizeNode = (node, fallbackId = null) => ({
    id: node.ID ?? fallbackId,
    hostName: String(node.HostName ?? ""),
    dnsName: String(node.DNSName ?? "").replace(/\.$/, ""),
    tailscaleIPs: Array.isArray(node.TailscaleIPs) ? [...node.TailscaleIPs] : [],
    online: Boolean(node.Online),
    active: Boolean(node.Active),
    os: node.OS ?? null,
  });

  const self = data.Self && typeof data.Self === "object"
    ? normalizeNode(data.Self, "self")
    : null;

  const peers = [];
  if (data.Peer && typeof data.Peer === "object") {
    for (const [peerKey, peerVal] of Object.entries(data.Peer)) {
      if (!peerVal || typeof peerVal !== "object") continue;
      peers.push(normalizeNode(peerVal, peerKey));
    }
  }

  return {
    self,
    peers,
    onlinePeers: peers.filter((p) => p.online),
  };
}

/**
 * Discover Tailscale peers by running `tailscale status --json`.
 * Gracefully handles missing CLI without throwing.
 *
 * @param {{
 *   execFileFn?: (file: string, args: string[], opts?: object) => Promise<{ stdout?: string } | string>,
 *   timeoutMs?: number,
 * }} [options]
 */
export async function discoverTailscalePeers({ execFileFn, timeoutMs = 3000 } = {}) {
  const candidates = execFileFn
    ? ["tailscale"]
    : process.platform === "win32"
      ? ["tailscale", "C:\\Program Files\\Tailscale\\tailscale.exe"]
      : ["tailscale"];

  const runner = execFileFn ?? ((file, args, opts) => execFileAsync(file, args, opts));

  let lastErr = null;
  for (const bin of candidates) {
    try {
      const res = await runner(bin, ["status", "--json"], { timeout: timeoutMs });
      const stdout = typeof res === "string" ? res : res?.stdout ?? "";
      const parsed = parseTailscaleStatus(stdout);
      return {
        ok: true,
        available: true,
        ...parsed,
      };
    } catch (err) {
      lastErr = err;
      if (err && err.code !== "ENOENT") {
        break;
      }
    }
  }

  return {
    ok: false,
    available: false,
    self: null,
    peers: [],
    onlinePeers: [],
    error: lastErr?.message ?? "Tailscale CLI unavailable",
  };
}

/**
 * Validate a peer route URL against anti-downgrade and anti-loopback rules.
 * @param {{ url: string, allowLoopback?: boolean }} options
 * @returns {{ ok: boolean, code?: string, error?: string, parsed?: URL }}
 */
export function validatePeerRoute({ url, allowLoopback = false }) {
  if (typeof url !== "string" || url.trim().length === 0) {
    return { ok: false, code: "INVALID_URL", error: "Route URL must be a non-empty string" };
  }

  let parsed;
  try {
    parsed = new URL(url);
  } catch {
    return { ok: false, code: "INVALID_URL", error: `Invalid URL: ${url}` };
  }

  if (parsed.protocol !== "https:" && parsed.protocol !== "wss:") {
    return {
      ok: false,
      code: "ANTI_DOWNGRADE",
      error: `Insecure protocol "${parsed.protocol}" rejected; only https:// and wss:// are allowed`,
    };
  }

  if (!allowLoopback && isLoopbackHost(parsed.hostname)) {
    return {
      ok: false,
      code: "ANTI_LOOPBACK",
      error: `Loopback host "${parsed.hostname}" rejected for remote peer routing`,
    };
  }

  return { ok: true, parsed };
}

/**
 * Create a pairing URL that places secret pairing data exclusively in the URL fragment (`#pair=...`),
 * enforcing HTTPS and rejecting loopback hosts.
 * @param {{ baseUrl: string, environmentId: string, token: string, publicKeyHex: string }} options
 * @returns {string}
 */
export function createPairingUrl({ baseUrl, environmentId, token, publicKeyHex }) {
  const routeCheck = validatePeerRoute({ url: baseUrl, allowLoopback: false });
  if (!routeCheck.ok) {
    throw new Error(routeCheck.error);
  }
  if (!environmentId || !token || !publicKeyHex) {
    throw new TypeError("createPairingUrl requires environmentId, token, and publicKeyHex");
  }

  const target = new URL(baseUrl);
  if (target.protocol !== "https:") {
    throw new Error("createPairingUrl requires an https:// baseUrl");
  }
  target.search = "";
  const payload = JSON.stringify({
    v: 1,
    env: environmentId,
    token,
    pk: publicKeyHex,
  });
  target.hash = `pair=${encodeURIComponent(payload)}`;
  return target.toString();
}

/**
 * Compute deterministic trust hash over environmentId, publicKeyHex, and normalized routes.
 * @param {{ environmentId: string, publicKeyHex: string, routes: Array<{ type: string, url: string }> }} peer
 * @returns {string}
 */
export function computeTrustHash({ environmentId, publicKeyHex, routes }) {
  const canonicalRoutes = [...(routes ?? [])]
    .map((r) => ({ type: r.type, url: r.url }))
    .sort((a, b) => `${a.type}:${a.url}`.localeCompare(`${b.type}:${b.url}`));
  const digest = createHash("sha256")
    .update(JSON.stringify({ environmentId, publicKeyHex, routes: canonicalRoutes }))
    .digest("hex");
  return `sha256:${digest}`;
}

/**
 * MeshNode managing node identity, Ed25519 auth, Tailscale discovery, and peer persistence.
 */
export class MeshNode {
  #homeDir;
  #storage;
  #identity = null;

  /**
   * @param {{ homeDir?: string, storage?: ReturnType<import("./storage.mjs").createStorage> }} [options]
   */
  constructor({ homeDir, storage } = {}) {
    this.#homeDir = homeDir ?? null;
    this.#storage = storage ?? null;
    if (this.#homeDir) {
      this.#identity = loadOrCreateIdentity(this.#homeDir);
    }
  }

  get identity() {
    return this.#identity;
  }

  loadOrCreateIdentity(homeDir = this.#homeDir) {
    this.#identity = loadOrCreateIdentity(homeDir);
    return this.#identity;
  }

  signChallenge(challenge, privateKeyPem = this.#identity?.privateKeyPem) {
    if (!privateKeyPem) {
      throw new Error("MeshNode identity not loaded; cannot sign challenge");
    }
    return signChallenge(challenge, privateKeyPem);
  }

  verifyChallenge(challenge, signatureHex, publicKeyHex = this.#identity?.publicKeyHex) {
    if (!publicKeyHex) return false;
    return verifyChallenge(challenge, signatureHex, publicKeyHex);
  }

  parseTailscaleStatus(jsonStr) {
    return parseTailscaleStatus(jsonStr);
  }

  discoverTailscalePeers(options) {
    return discoverTailscalePeers(options);
  }

  createPairingUrl({ baseUrl, token, environmentId, publicKeyHex }) {
    return createPairingUrl({
      baseUrl,
      token,
      environmentId: environmentId ?? this.#identity?.environmentId,
      publicKeyHex: publicKeyHex ?? this.#identity?.publicKeyHex,
    });
  }

  validatePeerRoute(options) {
    return validatePeerRoute(options);
  }

  /**
   * Validate, compute/recompute trustHash when routes change, and upsert peer in `mesh_peers`.
   * @param {{
   *   environmentId: string,
   *   hostLabel: string,
   *   publicKeyHex: string,
   *   routes: Array<{ type: "tailscale" | "mdns" | "custom", url: string, latencyMs?: number }>,
   *   allowLoopback?: boolean,
   *   lastSeenAt?: number,
   *   createdAt?: number,
   * }} peerInput
   */
  upsertMeshPeer(peerInput) {
    if (!this.#storage) {
      throw new Error("MeshNode requires storage to persist mesh peers");
    }
    const routes = Array.isArray(peerInput.routes) ? peerInput.routes : [];
    for (const route of routes) {
      const check = validatePeerRoute({
        url: route?.url,
        allowLoopback: Boolean(peerInput.allowLoopback),
      });
      if (!check.ok) {
        throw new Error(check.error);
      }
    }

    const now = Date.now();
    const lastSeenAt = peerInput.lastSeenAt ?? now;
    const createdAt = peerInput.createdAt ?? now;
    const trustHash = computeTrustHash({
      environmentId: peerInput.environmentId,
      publicKeyHex: peerInput.publicKeyHex,
      routes,
    });

    const peer = {
      environmentId: peerInput.environmentId,
      hostLabel: peerInput.hostLabel,
      publicKeyHex: peerInput.publicKeyHex,
      routes,
      trustHash,
      lastSeenAt,
      createdAt,
    };

    const valid = validateMeshPeer(peer);
    if (!valid.ok) {
      throw new Error(`Invalid MeshPeer: ${valid.errors.join("; ")}`);
    }

    const routesJson = JSON.stringify(routes);
    return this.#storage.transaction((db) => {
      const existing = db
        .prepare("SELECT routes_json, trust_hash, created_at FROM mesh_peers WHERE environment_id = ?")
        .get(peer.environmentId);

      const trustRevoked = existing ? existing.routes_json !== routesJson : false;
      const persistedCreatedAt = existing ? Number(existing.created_at) : createdAt;

      db.prepare(
        `INSERT INTO mesh_peers (
          environment_id, host_label, public_key_hex, routes_json, trust_hash, last_seen_at, created_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(environment_id) DO UPDATE SET
          host_label = excluded.host_label,
          public_key_hex = excluded.public_key_hex,
          routes_json = excluded.routes_json,
          trust_hash = excluded.trust_hash,
          last_seen_at = excluded.last_seen_at`,
      ).run(
        peer.environmentId,
        peer.hostLabel,
        peer.publicKeyHex,
        routesJson,
        trustHash,
        lastSeenAt,
        persistedCreatedAt,
      );

      return {
        ...peer,
        createdAt: persistedCreatedAt,
        trustRevoked,
      };
    });
  }

  listMeshPeers() {
    if (!this.#storage) {
      throw new Error("MeshNode requires storage to list mesh peers");
    }
    const rows = this.#storage.db
      .prepare("SELECT * FROM mesh_peers ORDER BY last_seen_at DESC")
      .all();

    return rows.map((row) => ({
      environmentId: row.environment_id,
      hostLabel: row.host_label,
      publicKeyHex: row.public_key_hex,
      routes: JSON.parse(row.routes_json),
      trustHash: row.trust_hash,
      lastSeenAt: Number(row.last_seen_at),
      createdAt: Number(row.created_at),
    }));
  }
}

const ROUTE_TYPE_PRIORITY = Object.freeze({
  tailscale: 0,
  mdns: 1,
  custom: 2,
});

/**
 * Build a lightweight JSON beacon payload for `_magpie-deck._tcp.local` mDNS announcement.
 * @param {{ environmentId: string, hostLabel: string, port: number, publicKeyHex: string, service?: string }} info
 */
export function buildMdnsServiceBeacon(info) {
  return JSON.stringify({
    service: info?.service ?? "_magpie-deck._tcp.local",
    v: 1,
    env: info.environmentId,
    host: info.hostLabel,
    port: Number(info.port),
    pk: info.publicKeyHex,
  });
}

/**
 * Parse and validate an incoming `_magpie-deck._tcp.local` mDNS beacon payload.
 * @param {string | Buffer} raw
 */
export function parseMdnsServiceBeacon(raw) {
  try {
    const text = Buffer.isBuffer(raw) ? raw.toString("utf8") : String(raw ?? "");
    const obj = JSON.parse(text);
    if (!obj || obj.service !== "_magpie-deck._tcp.local" || !obj.env || !obj.pk || !Number.isInteger(obj.port)) {
      return null;
    }
    return {
      service: obj.service,
      environmentId: String(obj.env),
      hostLabel: String(obj.host || obj.env),
      port: obj.port,
      publicKeyHex: String(obj.pk),
    };
  } catch {
    return null;
  }
}

/**
 * Probe and select the best reachable route prioritizing Tailscale > mDNS > custom,
 * while strictly enforcing anti-downgrade & anti-loopback rules.
 *
 * @param {Array<{ type: "tailscale" | "mdns" | "custom", url: string, latencyMs?: number }>} routes
 * @param {(route: object) => Promise<{ ok: boolean, latencyMs?: number }>} [probeFn]
 * @param {{ allowLoopback?: boolean }} [options]
 */
export async function selectBestRoute(routes = [], probeFn, { allowLoopback = false } = {}) {
  const validCandidates = [];
  const rejected = [];

  for (const r of routes) {
    const check = validatePeerRoute({ url: r?.url, allowLoopback });
    if (!check.ok) {
      rejected.push({ url: r?.url, code: check.code, error: check.error });
      continue;
    }
    validCandidates.push(r);
  }

  const probed = [];
  for (const r of validCandidates) {
    if (typeof probeFn === "function") {
      try {
        const res = await probeFn(r);
        if (res?.ok) {
          probed.push({
            ...r,
            latencyMs: Number.isFinite(res.latencyMs) ? res.latencyMs : (r.latencyMs ?? 50),
          });
        }
      } catch {
        /* unreachable route skipped */
      }
    } else {
      probed.push({
        ...r,
        latencyMs: Number.isFinite(r.latencyMs) ? r.latencyMs : 50,
      });
    }
  }

  probed.sort((a, b) => {
    const pa = ROUTE_TYPE_PRIORITY[a.type] ?? 99;
    const pb = ROUTE_TYPE_PRIORITY[b.type] ?? 99;
    if (pa !== pb) return pa - pb;
    return (a.latencyMs ?? 9999) - (b.latencyMs ?? 9999);
  });

  return {
    selected: probed[0] ?? null,
    candidates: probed,
    rejected,
  };
}

/**
 * Manages one-time pairing codes, Ed25519 challenge nonces, and short-lived Mesh session tokens.
 */
export class MeshSessionAuth {
  #meshNode;
  #pairingCodes = new Map(); // code -> { token, baseUrl, expiresAt, used }
  #challenges = new Map();   // nonce -> { peerEnvId, expiresAt }
  #sessions = new Map();     // bearerToken -> { peerEnvId, trustHash, expiresAt }

  constructor(meshNode) {
    this.#meshNode = meshNode;
  }

  createPairingCode({ baseUrl, ttlMs = 5 * 60_000, allowLoopback = false } = {}) {
    if (baseUrl) {
      const parsedBase = new URL(baseUrl);
      const isLocalTestLoopback =
        allowLoopback && isLoopbackHost(parsedBase.hostname) && parsedBase.protocol === "http:";
      if (!isLocalTestLoopback) {
        const check = validatePeerRoute({ url: baseUrl, allowLoopback });
        if (!check.ok) {
          const err = new Error(check.error);
          err.code = check.code;
          throw err;
        }
      }
    }
    const code = randomBytes(16).toString("hex");
    const expiresAt = Date.now() + ttlMs;
    this.#pairingCodes.set(code, { code, baseUrl: baseUrl ?? null, expiresAt, used: false });

    let pairingUrl = null;
    if (baseUrl && !allowLoopback && baseUrl.startsWith("https://")) {
      pairingUrl = this.#meshNode.createPairingUrl({ baseUrl, token: code });
    } else if (baseUrl) {
      const target = new URL(baseUrl);
      target.search = "";
      target.hash = `pair=${encodeURIComponent(JSON.stringify({
        v: 1,
        env: this.#meshNode.identity.environmentId,
        token: code,
        pk: this.#meshNode.identity.publicKeyHex,
      }))}`;
      pairingUrl = target.toString();
    }

    return {
      code,
      pairingUrl,
      environmentId: this.#meshNode.identity.environmentId,
      publicKeyHex: this.#meshNode.identity.publicKeyHex,
      expiresAt,
    };
  }

  exchangePairingCode({
    code,
    peerEnvironmentId,
    peerHostLabel,
    peerPublicKeyHex,
    peerRoutes = [],
    allowLoopback = false,
  } = {}) {
    const rec = this.#pairingCodes.get(code);
    if (!rec) {
      return { ok: false, status: 404, code: "PAIRING_CODE_NOT_FOUND", error: "Unknown pairing code" };
    }
    if (rec.used) {
      return { ok: false, status: 409, code: "PAIRING_CODE_REPLAYED", error: "Pairing code already consumed" };
    }
    if (Date.now() > rec.expiresAt) {
      this.#pairingCodes.delete(code);
      return { ok: false, status: 410, code: "PAIRING_CODE_EXPIRED", error: "Pairing code expired" };
    }

    rec.used = true;
    const peer = this.#meshNode.upsertMeshPeer({
      environmentId: peerEnvironmentId,
      hostLabel: peerHostLabel || peerEnvironmentId,
      publicKeyHex: peerPublicKeyHex,
      routes: peerRoutes,
      allowLoopback,
    });

    if (peer.trustRevoked) {
      this.revokePeerSessions(peer.environmentId);
    }

    return {
      ok: true,
      status: 200,
      host: {
        environmentId: this.#meshNode.identity.environmentId,
        publicKeyHex: this.#meshNode.identity.publicKeyHex,
      },
      peer,
    };
  }

  issueChallenge({ peerEnvironmentId, ttlMs = 60_000 } = {}) {
    const peers = this.#meshNode.listMeshPeers();
    const peer = peers.find((p) => p.environmentId === peerEnvironmentId);
    if (!peer) {
      return { ok: false, status: 404, code: "UNKNOWN_PEER", error: "Peer is not paired" };
    }
    const nonce = randomBytes(24).toString("hex");
    this.#challenges.set(nonce, {
      peerEnvironmentId,
      publicKeyHex: peer.publicKeyHex,
      trustHash: peer.trustHash,
      expiresAt: Date.now() + ttlMs,
    });
    return { ok: true, status: 200, nonce, expiresAt: Date.now() + ttlMs };
  }

  verifyChallengeAndIssueToken({ nonce, signatureHex, ttlMs = 30 * 60_000 } = {}) {
    const ch = this.#challenges.get(nonce);
    if (!ch) {
      return { ok: false, status: 404, code: "CHALLENGE_NOT_FOUND", error: "Unknown challenge nonce" };
    }
    this.#challenges.delete(nonce);
    if (Date.now() > ch.expiresAt) {
      return { ok: false, status: 410, code: "CHALLENGE_EXPIRED", error: "Challenge expired" };
    }
    const valid = verifyChallenge(nonce, signatureHex, ch.publicKeyHex);
    if (!valid) {
      return { ok: false, status: 401, code: "INVALID_SIGNATURE", error: "Ed25519 signature verification failed" };
    }
    const meshToken = `mesh_${randomBytes(24).toString("hex")}`;
    const expiresAt = Date.now() + ttlMs;
    this.#sessions.set(meshToken, {
      peerEnvironmentId: ch.peerEnvironmentId,
      trustHash: ch.trustHash,
      expiresAt,
    });
    return {
      ok: true,
      status: 200,
      meshToken,
      peerEnvironmentId: ch.peerEnvironmentId,
      expiresAt,
    };
  }

  validateMeshToken(meshToken) {
    if (typeof meshToken !== "string" || !meshToken.startsWith("mesh_")) return null;
    const sess = this.#sessions.get(meshToken);
    if (!sess) return null;
    if (Date.now() > sess.expiresAt) {
      this.#sessions.delete(meshToken);
      return null;
    }
    const peer = this.#meshNode.listMeshPeers().find((p) => p.environmentId === sess.peerEnvironmentId);
    if (!peer || peer.trustHash !== sess.trustHash) {
      this.#sessions.delete(meshToken);
      return null;
    }
    return sess;
  }

  revokePeerSessions(peerEnvironmentId) {
    for (const [tok, sess] of this.#sessions.entries()) {
      if (sess.peerEnvironmentId === peerEnvironmentId) {
        this.#sessions.delete(tok);
      }
    }
  }
}

/**
 * Factory helper for creating a MeshNode instance.
 * @param {{ homeDir?: string, storage?: ReturnType<import("./storage.mjs").createStorage> }} [options]
 */
export function createMeshNode(options) {
  return new MeshNode(options);
}
