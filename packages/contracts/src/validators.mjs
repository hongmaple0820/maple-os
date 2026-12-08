/**
 * @fileoverview Pure data contract validators and constructors for Magpie Deck.
 * All validators return `{ ok: boolean, errors: string[], value?: ... }`.
 */

import {
  ASK_KINDS,
  COST_QUALITIES,
  DECISION_ACTIONS,
  MESH_ROUTE_TYPES,
  ORIGIN_MODES,
  PET_RENDERERS,
  PET_VOCAB_STATES,
  PHASES,
  PLUGIN_PERMISSIONS,
  PLUGIN_TIERS,
  PRESENCE_STATES,
  RISK_LEVELS,
  SOURCE_KINDS,
  UNKNOWN_ROOTS,
  WEARABLE_MAX_FRAME_BYTES,
} from "./enums.mjs";

const CONTROL_CHARS_RE = /[\u0000-\u001f\u007f]/;
const WHITESPACE_RE = /\s/;
const SHA256_HASH_RE = /^sha256:[0-9a-f]{8,}$/i;
const HEX_KEY_RE = /^[0-9a-f]{16,}$/i;

function isPlainObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isNonEmptyString(value) {
  return typeof value === "string" && value.trim().length > 0;
}

function isNonNegInt(value) {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

function isNonNegFinite(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}

function truncateUtf8(str, maxBytes) {
  if (maxBytes <= 0) return "";
  if (Buffer.byteLength(str, "utf8") <= maxBytes) return str;
  const suffix = maxBytes >= 4 ? "..." : "";
  const budget = maxBytes - Buffer.byteLength(suffix, "utf8");
  let out = "";
  for (const ch of str) {
    const next = out + ch;
    if (Buffer.byteLength(next, "utf8") > budget) break;
    out = next;
  }
  return out + suffix;
}

/**
 * Validate a closed-set unknown reason token.
 * Enforces `UNKNOWN_ROOTS` or parameterized `decode:<reason>` / `seq-gap:<detail>`
 * with no whitespace prose or control characters.
 * @param {unknown} reason
 * @returns {boolean}
 */
export function isValidUnknownReason(reason) {
  if (typeof reason !== "string" || reason.length === 0) return false;
  if (WHITESPACE_RE.test(reason) || CONTROL_CHARS_RE.test(reason)) return false;
  if (UNKNOWN_ROOTS.includes(reason)) return true;
  if (reason.startsWith("decode:") && reason.length > "decode:".length) return true;
  if (reason.startsWith("seq-gap:") && reason.length > "seq-gap:".length) return true;
  return false;
}

/**
 * Validate a UnifiedSession object (Blueprint §4.2 + truth honesty invariant).
 * Ironclad rule: `source.kind === "mtime"` MUST have `phase === "unknown"`.
 * @param {unknown} session
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validateUnifiedSession(session) {
  const errors = [];
  if (!isPlainObject(session)) {
    return { ok: false, errors: ["session must be a plain object"] };
  }

  for (const field of [
    "id",
    "environmentId",
    "hostLabel",
    "client",
    "title",
    "projectPath",
  ]) {
    if (!isNonEmptyString(session[field])) {
      errors.push(`session.${field} must be a non-empty string`);
    }
  }

  if (!ORIGIN_MODES.includes(session.originMode)) {
    errors.push(
      `session.originMode must be one of [${ORIGIN_MODES.join(", ")}]`,
    );
  }

  if (session.gitBranch !== undefined && typeof session.gitBranch !== "string") {
    errors.push("session.gitBranch must be a string when provided");
  }
  if (
    session.worktreePath !== undefined &&
    session.worktreePath !== null &&
    typeof session.worktreePath !== "string"
  ) {
    errors.push("session.worktreePath must be a string or null when provided");
  }

  if (!PHASES.includes(session.phase)) {
    errors.push(`session.phase must be one of [${PHASES.join(", ")}]`);
  }

  if (
    session.presence !== null &&
    session.presence !== undefined &&
    !PRESENCE_STATES.includes(session.presence)
  ) {
    errors.push(
      `session.presence must be null or one of [${PRESENCE_STATES.join(", ")}]`,
    );
  }

  if (!isPlainObject(session.source)) {
    errors.push("session.source must be a plain object");
  } else {
    const src = session.source;
    if (!SOURCE_KINDS.includes(src.kind)) {
      errors.push(
        `session.source.kind must be one of [${SOURCE_KINDS.join(", ")}]`,
      );
    }
    if (typeof src.verified !== "boolean") {
      errors.push("session.source.verified must be a boolean");
    }
    if (!isNonNegFinite(src.observedAt)) {
      errors.push("session.source.observedAt must be a non-negative finite number");
    }
    if (src.rule !== undefined && typeof src.rule !== "string") {
      errors.push("session.source.rule must be a string when provided");
    }
    if (src.seq !== undefined && !isNonNegInt(src.seq)) {
      errors.push("session.source.seq must be a non-negative integer when provided");
    }

    // Truth Honesty Invariants
    if (src.kind === "mtime" && session.phase !== "unknown") {
      errors.push(
        `Honesty violation: source.kind === "mtime" requires phase === "unknown" (got "${String(session.phase)}")`,
      );
    }
    if (
      src.kind === "none" &&
      (session.phase === "running" || session.phase === "waiting")
    ) {
      errors.push(
        `Honesty violation: source.kind === "none" cannot claim phase "${session.phase}"`,
      );
    }
    if (
      session.phase === "unknown" &&
      src.kind !== "mtime" &&
      src.kind !== "none"
    ) {
      if (!isPlainObject(session.unknown) || !isValidUnknownReason(session.unknown.reason)) {
        errors.push(
          "session.unknown.reason must be a valid closed-set unknown reason when phase === \"unknown\" and source.kind is not mtime/none",
        );
      }
    }
  }

  if (session.unknown !== undefined) {
    if (!isPlainObject(session.unknown) || !isValidUnknownReason(session.unknown.reason)) {
      errors.push("session.unknown.reason must be a valid closed-set unknown reason without whitespace");
    }
  }

  if (session.tokens24h !== undefined) {
    const tk = session.tokens24h;
    if (!isPlainObject(tk)) {
      errors.push("session.tokens24h must be an object when provided");
    } else {
      for (const nf of ["in", "out", "cacheRead"]) {
        if (!isNonNegFinite(tk[nf])) {
          errors.push(`session.tokens24h.${nf} must be a non-negative finite number`);
        }
      }
      if (
        tk.costUsd !== null &&
        (typeof tk.costUsd !== "number" || !Number.isFinite(tk.costUsd) || tk.costUsd < 0)
      ) {
        errors.push("session.tokens24h.costUsd must be null or a non-negative finite number");
      }
      if (!COST_QUALITIES.includes(tk.quality)) {
        errors.push(
          `session.tokens24h.quality must be one of [${COST_QUALITIES.join(", ")}]`,
        );
      }
    }
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, errors: [], value: session };
}

/**
 * Validate a UnifiedAsk approval/question/plan-review card (Blueprint §4.2).
 * @param {unknown} ask
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validateUnifiedAsk(ask) {
  const errors = [];
  if (!isPlainObject(ask)) {
    return { ok: false, errors: ["ask must be a plain object"] };
  }

  for (const field of ["askId", "sessionId", "environmentId", "toolName", "summary"]) {
    if (!isNonEmptyString(ask[field])) {
      errors.push(`ask.${field} must be a non-empty string`);
    }
  }

  if (typeof ask.rawArguments !== "string") {
    errors.push("ask.rawArguments must be a string");
  }

  if (!ASK_KINDS.includes(ask.kind)) {
    errors.push(`ask.kind must be one of [${ASK_KINDS.join(", ")}]`);
  }

  if (!isNonNegInt(ask.fenceToken)) {
    errors.push("ask.fenceToken must be a non-negative integer");
  }

  if (!RISK_LEVELS.includes(ask.riskLevel)) {
    errors.push(`ask.riskLevel must be one of [${RISK_LEVELS.join(", ")}]`);
  }

  if (!Array.isArray(ask.riskReasons) || ask.riskReasons.some((r) => typeof r !== "string")) {
    errors.push("ask.riskReasons must be an array of strings");
  }

  if (!isNonNegFinite(ask.createdAt)) {
    errors.push("ask.createdAt must be a non-negative finite number");
  }
  if (!isNonNegFinite(ask.expiresAt)) {
    errors.push("ask.expiresAt must be a non-negative finite number");
  }
  if (
    isNonNegFinite(ask.createdAt) &&
    isNonNegFinite(ask.expiresAt) &&
    ask.expiresAt < ask.createdAt
  ) {
    errors.push("ask.expiresAt must be >= ask.createdAt");
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, errors: [], value: ask };
}

/**
 * Validate a DeckPluginManifest (Blueprint §4.1).
 * Enforces that `network:outbound` requires non-empty `allowedHosts`.
 * @param {unknown} manifest
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validateDeckPluginManifest(manifest) {
  const errors = [];
  if (!isPlainObject(manifest)) {
    return { ok: false, errors: ["manifest must be a plain object"] };
  }

  for (const field of ["id", "version", "main"]) {
    if (!isNonEmptyString(manifest[field])) {
      errors.push(`manifest.${field} must be a non-empty string`);
    }
  }

  if (!isPlainObject(manifest.name) || !isNonEmptyString(manifest.name.en) || !isNonEmptyString(manifest.name.zh)) {
    errors.push("manifest.name must contain non-empty { en, zh } strings");
  }

  if (!PLUGIN_TIERS.includes(manifest.tier)) {
    errors.push(`manifest.tier must be one of [${PLUGIN_TIERS.join(", ")}]`);
  }

  if (
    !Array.isArray(manifest.activationEvents) ||
    manifest.activationEvents.length === 0 ||
    manifest.activationEvents.some((ev) => !isNonEmptyString(ev))
  ) {
    errors.push("manifest.activationEvents must be a non-empty array of non-empty strings");
  }

  if (!Array.isArray(manifest.permissions)) {
    errors.push("manifest.permissions must be an array");
  } else {
    for (const perm of manifest.permissions) {
      if (!PLUGIN_PERMISSIONS.includes(perm)) {
        errors.push(`Unknown plugin permission "${String(perm)}"`);
      }
    }

    if (manifest.permissions.includes("network:outbound")) {
      if (
        !Array.isArray(manifest.allowedHosts) ||
        manifest.allowedHosts.length === 0 ||
        manifest.allowedHosts.some((h) => !isNonEmptyString(h) || WHITESPACE_RE.test(h))
      ) {
        errors.push(
          "manifest.allowedHosts must be a non-empty array of valid host strings when network:outbound permission is declared",
        );
      }
    }
  }

  if (manifest.allowedHosts !== undefined) {
    if (
      !Array.isArray(manifest.allowedHosts) ||
      manifest.allowedHosts.some((h) => !isNonEmptyString(h) || WHITESPACE_RE.test(h))
    ) {
      errors.push("manifest.allowedHosts must be an array of non-empty host strings");
    }
  }

  if (manifest.contributes !== undefined) {
    if (!isPlainObject(manifest.contributes)) {
      errors.push("manifest.contributes must be an object when provided");
    } else {
      for (const arrKey of ["agents", "imChannels", "wearables", "petPacks", "hudWidgets"]) {
        const arr = manifest.contributes[arrKey];
        if (arr !== undefined && (!Array.isArray(arr) || arr.some((v) => !isNonEmptyString(v)))) {
          errors.push(`manifest.contributes.${arrKey} must be an array of non-empty strings`);
        }
      }
      if (manifest.contributes.cockpitTabs !== undefined) {
        if (!Array.isArray(manifest.contributes.cockpitTabs)) {
          errors.push("manifest.contributes.cockpitTabs must be an array");
        } else {
          for (const tab of manifest.contributes.cockpitTabs) {
            if (
              !isPlainObject(tab) ||
              !isNonEmptyString(tab.id) ||
              !isNonEmptyString(tab.entry) ||
              !isPlainObject(tab.title) ||
              !isNonEmptyString(tab.title.en) ||
              !isNonEmptyString(tab.title.zh)
            ) {
              errors.push(
                "Each cockpitTab must have non-empty id, entry, and title.{en, zh}",
              );
            }
          }
        }
      }
    }
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, errors: [], value: manifest };
}

/**
 * Validate a ~/.magpie-deck/daemon.lock payload (Blueprint §3.3).
 * @param {unknown} lock
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validateDaemonLock(lock) {
  const errors = [];
  if (!isPlainObject(lock)) {
    return { ok: false, errors: ["daemon.lock must be a plain object"] };
  }

  if (lock.version !== 1) {
    errors.push("daemon.lock.version must equal 1");
  }
  if (!Number.isInteger(lock.pid) || lock.pid <= 0) {
    errors.push("daemon.lock.pid must be a positive integer");
  }
  for (const field of ["environmentId", "hostName", "ipcPipe"]) {
    if (!isNonEmptyString(lock[field])) {
      errors.push(`daemon.lock.${field} must be a non-empty string`);
    }
  }
  for (const portField of ["httpPort", "wsPort"]) {
    const port = lock[portField];
    if (!Number.isInteger(port) || port < 0 || port > 65535) {
      errors.push(`daemon.lock.${portField} must be an integer between 0 and 65535`);
    }
  }
  if (typeof lock.tokenHash !== "string" || !SHA256_HASH_RE.test(lock.tokenHash)) {
    errors.push('daemon.lock.tokenHash must match "sha256:<hex>"');
  }
  if (
    !Array.isArray(lock.capabilities) ||
    lock.capabilities.some((c) => !isNonEmptyString(c))
  ) {
    errors.push("daemon.lock.capabilities must be an array of non-empty strings");
  }
  if (!isNonNegFinite(lock.startedAt) || lock.startedAt <= 0) {
    errors.push("daemon.lock.startedAt must be a positive finite timestamp");
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, errors: [], value: lock };
}

/**
 * Validate a MeshPeer record (Blueprint §4.3 & §9.1).
 * Enforces secure remote transport (`https:` or `wss:`).
 * @param {unknown} peer
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validateMeshPeer(peer) {
  const errors = [];
  if (!isPlainObject(peer)) {
    return { ok: false, errors: ["meshPeer must be a plain object"] };
  }

  for (const field of ["environmentId", "hostLabel", "trustHash"]) {
    if (!isNonEmptyString(peer[field])) {
      errors.push(`meshPeer.${field} must be a non-empty string`);
    }
  }

  if (typeof peer.publicKeyHex !== "string" || !HEX_KEY_RE.test(peer.publicKeyHex)) {
    errors.push("meshPeer.publicKeyHex must be a valid hex public key");
  }

  if (!Array.isArray(peer.routes) || peer.routes.length === 0) {
    errors.push("meshPeer.routes must be a non-empty array");
  } else {
    for (let i = 0; i < peer.routes.length; i++) {
      const route = peer.routes[i];
      if (!isPlainObject(route)) {
        errors.push(`meshPeer.routes[${i}] must be an object`);
        continue;
      }
      if (!MESH_ROUTE_TYPES.includes(route.type)) {
        errors.push(
          `meshPeer.routes[${i}].type must be one of [${MESH_ROUTE_TYPES.join(", ")}]`,
        );
      }
      if (!isNonEmptyString(route.url)) {
        errors.push(`meshPeer.routes[${i}].url must be a non-empty string`);
      } else {
        try {
          const parsed = new URL(route.url);
          if (parsed.protocol !== "https:" && parsed.protocol !== "wss:") {
            errors.push(
              `meshPeer.routes[${i}].url must use secure https:// or wss:// protocol (anti-downgrade rule)`,
            );
          }
        } catch {
          errors.push(`meshPeer.routes[${i}].url is not a valid URL`);
        }
      }
      if (route.latencyMs !== undefined && !isNonNegFinite(route.latencyMs)) {
        errors.push(`meshPeer.routes[${i}].latencyMs must be a non-negative number`);
      }
    }
  }

  if (!isNonNegFinite(peer.lastSeenAt)) {
    errors.push("meshPeer.lastSeenAt must be a non-negative finite number");
  }
  if (!isNonNegFinite(peer.createdAt)) {
    errors.push("meshPeer.createdAt must be a non-negative finite number");
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, errors: [], value: peer };
}

function validateWearableFrameFields(frame) {
  const errors = [];
  if (!isPlainObject(frame)) {
    return { ok: false, errors: ["wearable frame must be a plain object"] };
  }
  if (frame.v !== 1) errors.push("frame.v must equal 1");
  if (!isNonNegInt(frame.ts)) errors.push("frame.ts must be a non-negative integer");
  if (!isNonNegInt(frame.busy)) errors.push("frame.busy must be a non-negative integer");
  if (
    frame.qMin !== null &&
    (typeof frame.qMin !== "number" || !Number.isFinite(frame.qMin) || frame.qMin < 0 || frame.qMin > 100)
  ) {
    errors.push("frame.qMin must be null or a finite number in [0, 100]");
  }

  if (frame.ask !== undefined) {
    if (!isPlainObject(frame.ask)) {
      errors.push("frame.ask must be an object when provided");
    } else {
      const a = frame.ask;
      for (const k of ["id", "nd", "ag"]) {
        if (!isNonEmptyString(a[k])) errors.push(`frame.ask.${k} must be a non-empty string`);
      }
      if (!isNonNegInt(a.ft)) errors.push("frame.ask.ft must be a non-negative integer");
      if (!Number.isInteger(a.rk) || a.rk < 0 || a.rk > 3) {
        errors.push("frame.ask.rk must be an integer in [0..3]");
      }
      if (typeof a.sm !== "string") errors.push("frame.ask.sm must be a string");
    }
  }

  return { ok: errors.length === 0, errors };
}

/**
 * Encode a WearableCompactFrame into compact JSON strictly < 512 UTF-8 bytes (Blueprint §4.4).
 * Automatically truncates `ask.sm` if needed; returns error if still >= 512 bytes.
 * @param {object} frame
 * @returns {{ ok: boolean, errors: string[], value?: object, json?: string, byteLength?: number }}
 */
export function encodeWearableCompactFrame(frame) {
  const fieldCheck = validateWearableFrameFields(frame);
  if (!fieldCheck.ok) return { ok: false, errors: fieldCheck.errors };

  const normalized = {
    v: 1,
    ts: frame.ts,
    busy: frame.busy,
    qMin: frame.qMin,
    ...(frame.ask
      ? {
          ask: {
            id: frame.ask.id,
            ft: frame.ask.ft,
            nd: frame.ask.nd,
            ag: frame.ask.ag,
            rk: frame.ask.rk,
            sm: frame.ask.sm,
          },
        }
      : {}),
  };

  let json = JSON.stringify(normalized);
  let byteLength = Buffer.byteLength(json, "utf8");

  if (byteLength >= WEARABLE_MAX_FRAME_BYTES && normalized.ask) {
    const emptyAskFrame = {
      ...normalized,
      ask: { ...normalized.ask, sm: "" },
    };
    const baseBytes = Buffer.byteLength(JSON.stringify(emptyAskFrame), "utf8");
    const maxSmBytes = WEARABLE_MAX_FRAME_BYTES - 1 - baseBytes;
    if (maxSmBytes < 0) {
      return {
        ok: false,
        errors: [
          `Wearable compact frame base payload (${baseBytes} bytes) cannot fit under ${WEARABLE_MAX_FRAME_BYTES} bytes`,
        ],
      };
    }

    // Account for JSON string escaping expansion by shrinking target iteratively if needed
    let cap = maxSmBytes;
    while (cap >= 0) {
      normalized.ask.sm = truncateUtf8(frame.ask.sm, cap);
      json = JSON.stringify(normalized);
      byteLength = Buffer.byteLength(json, "utf8");
      if (byteLength < WEARABLE_MAX_FRAME_BYTES) break;
      cap -= Math.max(1, byteLength - (WEARABLE_MAX_FRAME_BYTES - 1));
    }
  }

  if (byteLength >= WEARABLE_MAX_FRAME_BYTES) {
    return {
      ok: false,
      errors: [
        `Wearable compact frame serialized size ${byteLength} bytes must be < ${WEARABLE_MAX_FRAME_BYTES} bytes`,
      ],
    };
  }

  return { ok: true, errors: [], value: normalized, json, byteLength };
}

/**
 * Validate a WearableCompactFrame (object or serialized JSON string), ensuring < 512 UTF-8 bytes.
 * @param {unknown} frameOrJson
 * @returns {{ ok: boolean, errors: string[], value?: object, byteLength?: number }}
 */
export function validateWearableCompactFrame(frameOrJson) {
  let frame = frameOrJson;
  if (typeof frameOrJson === "string") {
    try {
      frame = JSON.parse(frameOrJson);
    } catch {
      return { ok: false, errors: ["Wearable compact frame is not valid JSON"] };
    }
  }

  const fieldCheck = validateWearableFrameFields(frame);
  if (!fieldCheck.ok) return { ok: false, errors: fieldCheck.errors };

  const json = typeof frameOrJson === "string" ? frameOrJson : JSON.stringify(frame);
  const byteLength = Buffer.byteLength(json, "utf8");
  if (byteLength >= WEARABLE_MAX_FRAME_BYTES) {
    return {
      ok: false,
      errors: [
        `Wearable compact frame size ${byteLength} bytes exceeds strict < ${WEARABLE_MAX_FRAME_BYTES} bytes limit`,
      ],
    };
  }

  return { ok: true, errors: [], value: frame, byteLength };
}

/**
 * Validate a PetPack v1 manifest (Blueprint §9.3).
 * @param {unknown} pack
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validatePetPackV1(pack) {
  const errors = [];
  if (!isPlainObject(pack)) {
    return { ok: false, errors: ["petPack must be a plain object"] };
  }

  if (pack.schema !== "magpie-deck.petpack.v1") {
    errors.push('petPack.schema must equal "magpie-deck.petpack.v1"');
  }
  if (!isNonEmptyString(pack.id)) {
    errors.push("petPack.id must be a non-empty string");
  }
  if (
    !isPlainObject(pack.name) ||
    !isNonEmptyString(pack.name.en) ||
    !isNonEmptyString(pack.name.zh)
  ) {
    errors.push("petPack.name must contain non-empty { en, zh } strings");
  }
  if (pack.renderer !== undefined && !PET_RENDERERS.includes(pack.renderer)) {
    errors.push(`petPack.renderer must be one of [${PET_RENDERERS.join(", ")}]`);
  }

  if (!isPlainObject(pack.metrics)) {
    errors.push("petPack.metrics must be an object");
  } else {
    const m = pack.metrics;
    if (typeof m.baseWidth !== "number" || !Number.isFinite(m.baseWidth) || m.baseWidth <= 0) {
      errors.push("petPack.metrics.baseWidth must be a positive number");
    }
    if (typeof m.baseHeight !== "number" || !Number.isFinite(m.baseHeight) || m.baseHeight <= 0) {
      errors.push("petPack.metrics.baseHeight must be a positive number");
    }
    if (typeof m.groundOffsetY !== "number" || !Number.isFinite(m.groundOffsetY)) {
      errors.push("petPack.metrics.groundOffsetY must be a finite number");
    }
    if (typeof m.bubbleAnchorY !== "number" || !Number.isFinite(m.bubbleAnchorY)) {
      errors.push("petPack.metrics.bubbleAnchorY must be a finite number");
    }
    if (m.hitboxPolygon !== undefined) {
      if (
        !Array.isArray(m.hitboxPolygon) ||
        m.hitboxPolygon.length < 3 ||
        m.hitboxPolygon.some(
          (pt) =>
            !Array.isArray(pt) ||
            pt.length !== 2 ||
            typeof pt[0] !== "number" ||
            !Number.isFinite(pt[0]) ||
            typeof pt[1] !== "number" ||
            !Number.isFinite(pt[1]),
        )
      ) {
        errors.push("petPack.metrics.hitboxPolygon must be an array of at least 3 [x, y] pairs");
      }
    }
  }

  if (!isPlainObject(pack.vocab)) {
    errors.push("petPack.vocab must be an object");
  } else {
    if (!Array.isArray(pack.vocab.idle) || pack.vocab.idle.length === 0) {
      errors.push("petPack.vocab.idle must be a non-empty array of animation names");
    }
    for (const [k, v] of Object.entries(pack.vocab)) {
      if (!PET_VOCAB_STATES.includes(k)) {
        errors.push(`Unknown petPack.vocab state "${k}"`);
        continue;
      }
      if (!Array.isArray(v) || v.some((item) => !isNonEmptyString(item))) {
        errors.push(`petPack.vocab.${k} must be an array of non-empty strings`);
      }
    }
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, errors: [], value: pack };
}

/**
 * Validate a Stage -> Rust Native Shell IPC message (Blueprint §9.2).
 * @param {unknown} msg
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validateStageToRustMsg(msg) {
  const errors = [];
  if (!isPlainObject(msg) || !isNonEmptyString(msg.cmd)) {
    return { ok: false, errors: ["StageToRustMsg must be an object with a non-empty cmd"] };
  }

  switch (msg.cmd) {
    case "stage_ready":
      if (!isNonEmptyString(msg.monitorId)) errors.push("stage_ready.monitorId must be a non-empty string");
      break;
    case "update_hit_rects":
      if (!isNonEmptyString(msg.monitorId)) errors.push("update_hit_rects.monitorId must be a non-empty string");
      if (!Array.isArray(msg.rects)) {
        errors.push("update_hit_rects.rects must be an array");
      } else {
        for (let i = 0; i < msg.rects.length; i++) {
          const r = msg.rects[i];
          if (
            !isPlainObject(r) ||
            !isNonEmptyString(r.id) ||
            typeof r.x !== "number" ||
            !Number.isFinite(r.x) ||
            typeof r.y !== "number" ||
            !Number.isFinite(r.y) ||
            typeof r.w !== "number" ||
            !Number.isFinite(r.w) ||
            r.w < 0 ||
            typeof r.h !== "number" ||
            !Number.isFinite(r.h) ||
            r.h < 0 ||
            typeof r.interactive !== "boolean"
          ) {
            errors.push(`update_hit_rects.rects[${i}] is invalid`);
          }
        }
      }
      break;
    case "request_focus_for_input":
      if (msg.reason !== "reply-box" && msg.reason !== "search") {
        errors.push('request_focus_for_input.reason must be "reply-box" or "search"');
      }
      break;
    case "restore_previous_foreground":
      break;
    case "jump_to_session":
      if (!isNonEmptyString(msg.sessionId)) errors.push("jump_to_session.sessionId must be a non-empty string");
      if (!isNonEmptyString(msg.client)) errors.push("jump_to_session.client must be a non-empty string");
      if (!isNonEmptyString(msg.projectPath)) errors.push("jump_to_session.projectPath must be a non-empty string");
      if (msg.pid !== undefined && (!Number.isInteger(msg.pid) || msg.pid <= 0)) {
        errors.push("jump_to_session.pid must be a positive integer when provided");
      }
      break;
    case "set_click_through_lock":
      if (typeof msg.locked !== "boolean") errors.push("set_click_through_lock.locked must be boolean");
      break;
    case "set_hide_from_capture":
      if (typeof msg.hidden !== "boolean") errors.push("set_hide_from_capture.hidden must be boolean");
      break;
    default:
      errors.push(`Unknown StageToRustMsg cmd "${msg.cmd}"`);
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, errors: [], value: msg };
}

/**
 * Validate a Rust Native Shell -> Stage IPC message (Blueprint §9.2).
 * @param {unknown} msg
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validateRustToStageMsg(msg) {
  const errors = [];
  if (!isPlainObject(msg) || !isNonEmptyString(msg.evt)) {
    return { ok: false, errors: ["RustToStageMsg must be an object with a non-empty evt"] };
  }

  switch (msg.evt) {
    case "hotkey_decision":
      if (!Number.isInteger(msg.slot) || msg.slot < 1 || msg.slot > 9) {
        errors.push("hotkey_decision.slot must be an integer in [1..9]");
      }
      if (!DECISION_ACTIONS.includes(msg.action)) {
        errors.push(
          `hotkey_decision.action must be one of [${DECISION_ACTIONS.join(", ")}]`,
        );
      }
      break;
    case "focus_shield_state":
      if (typeof msg.active !== "boolean") errors.push("focus_shield_state.active must be boolean");
      if (!["fullscreen", "typing-burst", "none"].includes(msg.reason)) {
        errors.push('focus_shield_state.reason must be "fullscreen", "typing-burst", or "none"');
      }
      break;
    case "cursor_hover_state":
      if (msg.hoveredRectId !== null && !isNonEmptyString(msg.hoveredRectId)) {
        errors.push("cursor_hover_state.hoveredRectId must be null or a non-empty string");
      }
      if (typeof msg.modifierUnlockHeld !== "boolean") {
        errors.push("cursor_hover_state.modifierUnlockHeld must be boolean");
      }
      break;
    case "foreground_screen_luma":
      if (typeof msg.avgLuma !== "number" || !Number.isFinite(msg.avgLuma) || msg.avgLuma < 0) {
        errors.push("foreground_screen_luma.avgLuma must be a non-negative finite number");
      }
      break;
    default:
      errors.push(`Unknown RustToStageMsg evt "${msg.evt}"`);
  }

  if (errors.length > 0) return { ok: false, errors };
  return { ok: true, errors: [], value: msg };
}
