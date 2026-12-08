/**
 * @fileoverview MultiNodeClient connecting Web/Desktop/Mobile clients to N PC daemons
 * with Ed25519 challenge-response auth, anti-downgrade/anti-loopback route checks,
 * SSE delta streaming, and cross-node approval dispatch.
 */

import { generateKeyPairSync, randomBytes } from "node:crypto";
import { signChallenge, validatePeerRoute } from "@magpie-deck/core";
import { MeshStateStore } from "./delta-store.mjs";
import { parsePairingUrl } from "./pairing.mjs";

export function createClientIdentity() {
  const environmentId = `env_${randomBytes(8).toString("hex")}`;
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  return {
    environmentId,
    publicKeyHex: Buffer.from(publicKey.export({ format: "der", type: "spki" })).toString("hex"),
    privateKeyPem: privateKey.export({ format: "pem", type: "pkcs8" }).toString(),
  };
}

export class MultiNodeClient {
  #identity;
  #hostLabel;
  #store;
  #peers = new Map(); // environmentId -> { environmentId, baseUrl, publicKeyHex, meshToken, sseController }
  #allowLoopback;
  #allowInsecureHttpInTest;
  #fetchFn;

  constructor({
    identity = createClientIdentity(),
    hostLabel = "mobile-client",
    store = new MeshStateStore(),
    allowLoopback = false,
    allowInsecureHttpInTest = false,
    fetchFn = globalThis.fetch,
  } = {}) {
    this.#identity = identity;
    this.#hostLabel = hostLabel;
    this.#store = store;
    this.#allowLoopback = allowLoopback;
    this.#allowInsecureHttpInTest = allowInsecureHttpInTest;
    this.#fetchFn = fetchFn;
  }

  get identity() {
    return this.#identity;
  }

  get store() {
    return this.#store;
  }

  #assertRouteSafe(baseUrl) {
    let parsed;
    try {
      parsed = new URL(baseUrl);
    } catch {
      const err = new Error(`Invalid URL: ${String(baseUrl)}`);
      err.code = "INVALID_URL";
      throw err;
    }

    if (
      parsed.protocol !== "https:" &&
      parsed.protocol !== "wss:" &&
      !(this.#allowInsecureHttpInTest && parsed.protocol === "http:")
    ) {
      const err = new Error(`Protocol downgrade rejected: ${parsed.protocol}`);
      err.code = "ANTI_DOWNGRADE";
      throw err;
    }

    if (!this.#allowLoopback) {
      const routeCheck = validatePeerRoute({ url: `https://${parsed.host}`, allowLoopback: false });
      if (!routeCheck.ok) {
        const err = new Error(routeCheck.error);
        err.code = routeCheck.code;
        throw err;
      }
    }
  }

  /**
   * Pair with a PC daemon using its `#pair=` fragment URL.
   */
  async pairWithUrl(rawPairingUrl) {
    const parsed = parsePairingUrl(rawPairingUrl, {
      allowLoopback: this.#allowLoopback,
      allowInsecureHttpInTest: this.#allowInsecureHttpInTest,
    });
    if (!parsed.ok) {
      const err = new Error(parsed.error);
      err.code = parsed.code;
      throw err;
    }

    const res = await this.#fetchFn(`${parsed.baseUrl}/api/mesh/pair/exchange`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        code: parsed.code,
        peerEnvironmentId: this.#identity.environmentId,
        peerHostLabel: this.#hostLabel,
        peerPublicKeyHex: this.#identity.publicKeyHex,
        peerRoutes: [{ type: "tailscale", url: `wss://client-${this.#identity.environmentId}.ts.net:3478` }],
        allowLoopback: this.#allowLoopback,
      }),
    });
    const data = await res.json();
    if (!res.ok || !data.ok) {
      const err = new Error(data?.error || `Pair exchange failed (${res.status})`);
      err.code = data?.code ?? "PAIR_EXCHANGE_FAILED";
      throw err;
    }

    if (data.host?.environmentId !== parsed.environmentId) {
      const err = new Error("Environment ID mismatch during pairing (possible spoofing)");
      err.code = "ENVIRONMENT_MISMATCH";
      throw err;
    }

    const peerRecord = {
      environmentId: parsed.environmentId,
      baseUrl: parsed.baseUrl,
      publicKeyHex: parsed.publicKeyHex,
      meshToken: null,
      sseAbort: null,
    };
    this.#peers.set(parsed.environmentId, peerRecord);
    this.#store.setNodeStatus(parsed.environmentId, "paired");
    return peerRecord;
  }

  /**
   * Authenticate with a paired PC daemon via Ed25519 challenge-response.
   */
  async authenticateNode(environmentId) {
    const peer = this.#peers.get(environmentId);
    if (!peer) {
      throw new Error(`Peer not registered: ${environmentId}`);
    }
    this.#assertRouteSafe(peer.baseUrl);

    // Anti-spoofing health check
    const healthRes = await this.#fetchFn(`${peer.baseUrl}/health`);
    const health = await healthRes.json();
    if (health.environmentId !== peer.environmentId) {
      const err = new Error(`Expected environmentId ${peer.environmentId}, got ${health.environmentId}`);
      err.code = "ENVIRONMENT_MISMATCH";
      throw err;
    }

    const chRes = await this.#fetchFn(`${peer.baseUrl}/api/mesh/challenge`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ peerEnvironmentId: this.#identity.environmentId }),
    });
    const chData = await chRes.json();
    if (!chRes.ok || !chData.ok) {
      throw new Error(chData?.error || "Failed to obtain challenge");
    }

    const sig = signChallenge(chData.nonce, this.#identity.privateKeyPem);
    const verRes = await this.#fetchFn(`${peer.baseUrl}/api/mesh/verify`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ nonce: chData.nonce, signatureHex: sig }),
    });
    const verData = await verRes.json();
    if (!verRes.ok || !verData.ok) {
      throw new Error(verData?.error || "Challenge verification failed");
    }

    peer.meshToken = verData.meshToken;
    return peer.meshToken;
  }

  async syncNode(environmentId) {
    const peer = this.#peers.get(environmentId);
    if (!peer) throw new Error(`Peer not registered: ${environmentId}`);
    if (!peer.meshToken) await this.authenticateNode(environmentId);

    const res = await this.#fetchFn(`${peer.baseUrl}/api/mesh/snapshot`, {
      headers: { Authorization: `Bearer ${peer.meshToken}` },
    });
    const data = await res.json();
    if (!res.ok || !data.ok) {
      throw new Error(data?.error || "Snapshot sync failed");
    }
    this.#store.applyNodeSnapshot(data);
    return data;
  }

  async syncAll() {
    const ids = [...this.#peers.keys()];
    return Promise.all(ids.map((id) => this.syncNode(id)));
  }

  /**
   * Subscribe to a paired node's SSE stream over fetch (works in Node 22+ & RN).
   */
  subscribeNodeEvents(environmentId) {
    const peer = this.#peers.get(environmentId);
    if (!peer || !peer.meshToken) {
      throw new Error(`Authenticated peer required before subscribing: ${environmentId}`);
    }
    if (peer.sseAbort) peer.sseAbort.abort();
    const ac = new AbortController();
    peer.sseAbort = ac;

    (async () => {
      try {
        const res = await this.#fetchFn(
          `${peer.baseUrl}/api/mesh/events?token=${encodeURIComponent(peer.meshToken)}`,
          { signal: ac.signal },
        );
        if (!res.ok || !res.body) return;
        const reader = res.body.getReader();
        const decoder = new TextDecoder();
        let buffer = "";

        while (!ac.signal.aborted) {
          const { done, value } = await reader.read();
          if (done) break;
          buffer += decoder.decode(value, { stream: true });
          let idx;
          while ((idx = buffer.indexOf("\n\n")) !== -1) {
            const rawBlock = buffer.slice(0, idx);
            buffer = buffer.slice(idx + 2);
            let evtName = "message";
            let dataLine = "";
            for (const line of rawBlock.split("\n")) {
              if (line.startsWith("event:")) evtName = line.slice(6).trim();
              else if (line.startsWith("data:")) dataLine += line.slice(5).trim();
            }
            if (!dataLine) continue;
            try {
              const payload = JSON.parse(dataLine);
              if (evtName === "ask.resolved") {
                this.#store.applyAskResolved({
                  askId: payload.askId,
                  environmentId: payload.environmentId ?? environmentId,
                });
              } else if (evtName === "ask.created") {
                this.#store.applyAskCreated({ ...payload, environmentId });
              } else if (evtName === "session.updated") {
                void this.syncNode(environmentId).catch(() => {});
              }
            } catch {
              /* ignore malformed event */
            }
          }
        }
      } catch {
        /* aborted or disconnected */
      }
    })();

    return () => {
      ac.abort();
    };
  }

  async decideApproval(environmentId, askId, { fenceToken, action, bySurface = "mobile-rn" }) {
    const peer = this.#peers.get(environmentId);
    if (!peer) throw new Error(`Peer not registered: ${environmentId}`);
    if (!peer.meshToken) await this.authenticateNode(environmentId);

    const res = await this.#fetchFn(
      `${peer.baseUrl}/api/mesh/approvals/${encodeURIComponent(askId)}/decide`,
      {
        method: "POST",
        headers: {
          Authorization: `Bearer ${peer.meshToken}`,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ fenceToken, action, bySurface }),
      },
    );
    const data = await res.json();
    if (res.ok && data.ok) {
      this.#store.applyAskResolved({ askId, environmentId });
    }
    return { status: res.status, ...data };
  }

  disconnectAll() {
    for (const peer of this.#peers.values()) {
      peer.sseAbort?.abort();
      peer.sseAbort = null;
    }
  }
}
