/**
 * @fileoverview SQLite `im_bindings` manager & strict sender authorization guard.
 * Blocks unbound senders, group-chat control/bind attempts, and live-danmaku control injection.
 */

import { randomInt, randomUUID } from "node:crypto";
import { IM_BINDING_CHANNELS } from "@magpie-deck/contracts";

const DEFAULT_BIND_CODE_TTL_MS = 5 * 60_000;

export function createImBindingStore({ storage, defaultTtlMs = DEFAULT_BIND_CODE_TTL_MS } = {}) {
  if (!storage || !storage.db || typeof storage.transaction !== "function") {
    throw new TypeError("createImBindingStore requires a valid @magpie-deck/core storage instance");
  }

  /** @type {Map<string, { code: string, channel: string | null, canDecide: boolean, createdAt: number, expiresAt: number }>} */
  const pendingCodes = new Map();

  function issueBindCode({ channel = null, canDecide = true, now = Date.now(), ttlMs = defaultTtlMs } = {}) {
    if (channel !== null && !IM_BINDING_CHANNELS.includes(channel)) {
      throw new Error(`Unsupported IM binding channel: ${String(channel)}`);
    }
    const code = String(randomInt(100000, 1000000));
    pendingCodes.set(code, {
      code,
      channel,
      canDecide: Boolean(canDecide),
      createdAt: now,
      expiresAt: now + ttlMs,
    });
    return {
      code,
      channel,
      canDecide: Boolean(canDecide),
      expiresAt: now + ttlMs,
      commandHint: `/bind ${code}`,
    };
  }

  function redeemBindCode({ code, channel, externalUid, displayName = "IM User", isGroup = false, now = Date.now() }) {
    if (channel === "bilibili-danmaku") {
      return {
        ok: false,
        status: 403,
        code: "IM_DANMAKU_CONTROL_FORBIDDEN",
        error: "Bilibili live danmaku cannot bind or execute control commands",
      };
    }
    if (isGroup) {
      return {
        ok: false,
        status: 403,
        code: "IM_GROUP_BIND_FORBIDDEN",
        error: "Account binding is only permitted in private direct chats",
      };
    }
    if (!IM_BINDING_CHANNELS.includes(channel)) {
      return { ok: false, status: 400, code: "UNSUPPORTED_IM_CHANNEL", error: `Unsupported channel: ${channel}` };
    }
    const cleanedUid = String(externalUid ?? "").trim();
    if (!cleanedUid) {
      return { ok: false, status: 400, code: "MISSING_EXTERNAL_UID", error: "externalUid is required" };
    }

    const entry = pendingCodes.get(String(code ?? "").trim());
    if (!entry) {
      return { ok: false, status: 403, code: "INVALID_BIND_CODE", error: "Invalid or already consumed bind code" };
    }
    pendingCodes.delete(entry.code);

    if (entry.expiresAt <= now) {
      return { ok: false, status: 403, code: "BIND_CODE_EXPIRED", error: "Bind code has expired" };
    }
    if (entry.channel && entry.channel !== channel) {
      return { ok: false, status: 403, code: "BIND_CHANNEL_MISMATCH", error: "Bind code was issued for another channel" };
    }

    const bindingId = `imb_${randomUUID()}`;
    const canDecideInt = entry.canDecide ? 1 : 0;

    return storage.transaction((db) => {
      db.prepare(
        `INSERT INTO im_bindings (binding_id, channel, external_uid, display_name, can_decide, bound_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(channel, external_uid) DO UPDATE SET
           display_name = excluded.display_name,
           can_decide = excluded.can_decide,
           bound_at = excluded.bound_at`,
      ).run(bindingId, channel, cleanedUid, String(displayName || cleanedUid), canDecideInt, now);

      const saved = db
        .prepare("SELECT * FROM im_bindings WHERE channel = ? AND external_uid = ?")
        .get(channel, cleanedUid);

      return {
        ok: true,
        status: 200,
        binding: rowToBinding(saved),
      };
    });
  }

  function rowToBinding(row) {
    return {
      bindingId: row.binding_id,
      channel: row.channel,
      externalUid: row.external_uid,
      displayName: row.display_name,
      canDecide: Number(row.can_decide) === 1,
      boundAt: Number(row.bound_at),
    };
  }

  function listBindings() {
    return storage.db
      .prepare("SELECT * FROM im_bindings ORDER BY bound_at DESC")
      .all()
      .map(rowToBinding);
  }

  function removeBinding(bindingId) {
    const info = storage.transaction((db) =>
      db.prepare("DELETE FROM im_bindings WHERE binding_id = ?").run(bindingId),
    );
    return { ok: Number(info.changes ?? 0) > 0, deleted: Number(info.changes ?? 0) };
  }

  function findBinding(channel, externalUid) {
    const row = storage.db
      .prepare("SELECT * FROM im_bindings WHERE channel = ? AND external_uid = ?")
      .get(channel, String(externalUid ?? ""));
    return row ? rowToBinding(row) : null;
  }

  /**
   * Authorize an inbound command from any IM channel.
   * @param {{ channel: string, externalUid?: string, isGroup?: boolean, intent: "bind" | "query" | "decide" | "control" | "pet" }} req
   */
  function authorizeInbound({ channel, externalUid, isGroup = false, intent }) {
    if (channel === "bilibili-danmaku") {
      if (intent === "pet") {
        return { ok: true, status: 200, scope: "danmaku-pet-only" };
      }
      return {
        ok: false,
        status: 403,
        code: "IM_DANMAKU_CONTROL_FORBIDDEN",
        error: "Bilibili live danmaku is physically restricted to pet animations only",
      };
    }

    if (intent === "bind") {
      if (isGroup) {
        return {
          ok: false,
          status: 403,
          code: "IM_GROUP_BIND_FORBIDDEN",
          error: "Binding via group chat is forbidden",
        };
      }
      return { ok: true, status: 200, scope: "private-bind" };
    }

    if (isGroup && (intent === "decide" || intent === "control")) {
      return {
        ok: false,
        status: 403,
        code: "IM_UNAUTHORIZED",
        error: "Group chats cannot invoke approvals:decide or sessions:control",
      };
    }

    const binding = findBinding(channel, externalUid);
    if (!binding) {
      return {
        ok: false,
        status: 403,
        code: "IM_UNAUTHORIZED",
        error: "Unbound IM sender denied",
      };
    }

    if ((intent === "decide" || intent === "control") && !binding.canDecide) {
      return {
        ok: false,
        status: 403,
        code: "IM_UNAUTHORIZED",
        error: "Bound IM sender lacks decide/control permission",
      };
    }

    return { ok: true, status: 200, binding };
  }

  return Object.freeze({
    issueBindCode,
    redeemBindCode,
    listBindings,
    removeBinding,
    findBinding,
    authorizeInbound,
  });
}
