/**
 * @fileoverview Multi-node domain state store aggregating sessions, pending asks,
 * and quotas across all paired PC daemons.
 */

const PHASE_PRIORITY = Object.freeze({
  waiting: 0, // needs_you
  running: 1, // working
  idle: 2,
  ended: 3,
  unknown: 4,
});

export class MeshStateStore {
  #nodes = new Map(); // environmentId -> { environmentId, hostLabel, status, lastSyncAt, sessions, asks, quotas, usageSummary }
  #listeners = new Set();

  subscribe(fn) {
    this.#listeners.add(fn);
    return () => this.#listeners.delete(fn);
  }

  #emit() {
    const snap = this.getAggregatedSnapshot();
    for (const fn of this.#listeners) {
      try {
        fn(snap);
      } catch {
        /* listener isolation */
      }
    }
  }

  setNodeStatus(environmentId, status, hostLabel) {
    const cur = this.#nodes.get(environmentId) ?? {
      environmentId,
      hostLabel: hostLabel || environmentId,
      status: "connecting",
      lastSyncAt: null,
      sessions: [],
      asks: [],
      quotas: [],
      usageSummary: null,
    };
    cur.status = status;
    if (hostLabel) cur.hostLabel = hostLabel;
    this.#nodes.set(environmentId, cur);
    this.#emit();
  }

  applyNodeSnapshot(snapshot) {
    if (!snapshot?.environmentId) return;
    const envId = snapshot.environmentId;
    const hostLabel = snapshot.hostLabel || envId;
    this.#nodes.set(envId, {
      environmentId: envId,
      hostLabel,
      status: "online",
      lastSyncAt: snapshot.at ?? Date.now(),
      sessions: (snapshot.sessions ?? []).map((s) => ({
        ...s,
        environmentId: s.environmentId ?? envId,
        hostLabel: s.hostLabel ?? hostLabel,
      })),
      asks: (snapshot.asks ?? []).map((a) => ({
        ...a,
        environmentId: a.environmentId ?? envId,
        hostLabel,
      })),
      quotas: Array.isArray(snapshot.quotas) ? snapshot.quotas : [],
      usageSummary: snapshot.usageSummary ?? null,
    });
    this.#emit();
  }

  applyAskResolved({ askId, environmentId }) {
    let changed = false;
    for (const node of this.#nodes.values()) {
      if (environmentId && node.environmentId !== environmentId) continue;
      const before = node.asks.length;
      node.asks = node.asks.filter((a) => a.askId !== askId);
      if (node.asks.length !== before) changed = true;
    }
    if (changed) this.#emit();
    return changed;
  }

  applyAskCreated(ask) {
    if (!ask?.environmentId || !ask?.askId) return false;
    const node = this.#nodes.get(ask.environmentId);
    if (!node) return false;
    if (!node.asks.some((a) => a.askId === ask.askId)) {
      node.asks.push({ ...ask, hostLabel: node.hostLabel });
      this.#emit();
      return true;
    }
    return false;
  }

  getAggregatedSnapshot() {
    const nodes = [...this.#nodes.values()].map((n) => ({
      environmentId: n.environmentId,
      hostLabel: n.hostLabel,
      status: n.status,
      lastSyncAt: n.lastSyncAt,
      sessionCount: n.sessions.length,
      pendingAskCount: n.asks.length,
    }));

    const sessions = [];
    const asks = [];
    const quotas = [];

    for (const node of this.#nodes.values()) {
      sessions.push(...node.sessions);
      asks.push(...node.asks);
      for (const q of node.quotas) {
        quotas.push({ ...q, environmentId: node.environmentId, hostLabel: node.hostLabel });
      }
    }

    sessions.sort((a, b) => {
      const pa = PHASE_PRIORITY[a.phase] ?? 9;
      const pb = PHASE_PRIORITY[b.phase] ?? 9;
      if (pa !== pb) return pa - pb;
      return (b.source?.observedAt ?? 0) - (a.source?.observedAt ?? 0);
    });

    asks.sort((a, b) => (a.createdAt ?? 0) - (b.createdAt ?? 0));

    return {
      nodes,
      sessions,
      asks,
      quotas,
    };
  }
}
