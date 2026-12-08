/**
 * @fileoverview PetPack v1 loader and validator (Blueprint §9.3).
 * Zero external runtime dependencies; wraps @magpie-deck/contracts `validatePetPackV1`.
 */

import { existsSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { validatePetPackV1 } from "@magpie-deck/contracts";

function deepFreeze(value) {
  if (value === null || typeof value !== "object") return value;
  if (Object.isFrozen(value)) return value;
  for (const key of Object.keys(value)) {
    deepFreeze(value[key]);
  }
  return Object.freeze(value);
}

function isSafeRelativeAssetPath(relPath) {
  if (typeof relPath !== "string" || relPath.trim().length === 0) return false;
  const trimmed = relPath.trim();
  if (/[\u0000-\u001f\u007f]/.test(trimmed)) return false;
  if (trimmed.startsWith("/") || trimmed.startsWith("\\")) return false;
  if (/^[a-zA-Z]:/.test(trimmed)) return false;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(trimmed)) return false;
  const segments = trimmed.split(/[\\/]+/);
  if (segments.some((seg) => seg === "..")) return false;
  return true;
}

/**
 * Canonical built-in Pip PetPack v1 manifest aligned with Blueprint §9.3.
 */
export const DEFAULT_PIP_PETPACK = deepFreeze({
  schema: "magpie-deck.petpack.v1",
  id: "pip-cyber-magpie",
  name: {
    en: "Pip (Cyber Magpie)",
    zh: "小鹊 · 赛博灵鹊",
  },
  author: "鸿枫 / hongmaple",
  license: "SEE LICENSE IN LICENSE",
  renderer: "svg-rig",
  fallbackMedia: {
    webmAlpha: "assets/webm/",
    movHevc: "assets/mov/",
  },
  metrics: {
    baseWidth: 96,
    baseHeight: 96,
    groundOffsetY: 6,
    bubbleAnchorY: -14,
    hitboxPolygon: [
      [16, 12],
      [80, 12],
      [84, 88],
      [12, 88],
    ],
  },
  personality: {
    archetype: "energetic-steward",
    voicePreset: "magpie",
    pitchHz: 420,
  },
  vocab: {
    idle: ["breath", "blink", "look-around"],
    working: ["type-fast", "read-scroll", "search-lens"],
    waiting: ["jump-alert", "hold-sign"],
    collaborate: ["fold-paper-plane", "catch-plane", "high-five"],
    happy: ["spin-cheer", "sparkle"],
    sleep: ["curl-nap", "snore-z"],
  },
});

/**
 * Validate a PetPack v1 manifest including safe relative `fallbackMedia` paths.
 * @param {unknown} pack
 * @returns {{ ok: boolean, errors: string[], value?: object }}
 */
export function validatePetPack(pack) {
  const base = validatePetPackV1(pack);
  const errors = [...base.errors];

  if (pack && typeof pack === "object" && !Array.isArray(pack)) {
    if (pack.fallbackMedia !== undefined) {
      if (
        pack.fallbackMedia === null ||
        typeof pack.fallbackMedia !== "object" ||
        Array.isArray(pack.fallbackMedia)
      ) {
        errors.push("petPack.fallbackMedia must be a plain object when provided");
      } else {
        for (const [key, mediaPath] of Object.entries(pack.fallbackMedia)) {
          if (mediaPath === undefined || mediaPath === null) continue;
          if (!isSafeRelativeAssetPath(mediaPath)) {
            errors.push(
              `petPack.fallbackMedia.${key} must be a safe relative path without '..' traversal or URI scheme`,
            );
          }
        }
      }
    }
  }

  if (errors.length > 0) {
    return { ok: false, errors };
  }

  return { ok: true, errors: [], value: pack };
}

function normalizePetPack(manifest) {
  const cloned = structuredClone(manifest);
  if (!cloned.renderer) {
    cloned.renderer = "svg-rig";
  }
  return deepFreeze(cloned);
}

/**
 * Load and validate a PetPack v1 from an object, JSON string, file path, or directory path.
 * Directories must contain `petpack.json`.
 *
 * @param {object | string} input
 * @returns {object} Deep-frozen validated PetPack v1 manifest
 */
export function loadPetPack(input) {
  let raw = input;

  if (typeof input === "string") {
    const trimmed = input.trim();
    if (trimmed.startsWith("{")) {
      try {
        raw = JSON.parse(trimmed);
      } catch (err) {
        const parseErr = new Error(`Invalid PetPack JSON string: ${err.message}`);
        parseErr.code = "INVALID_PET_PACK";
        throw parseErr;
      }
    } else {
      if (!existsSync(input)) {
        const missingErr = new Error(`PetPack path not found: ${input}`);
        missingErr.code = "PET_PACK_NOT_FOUND";
        throw missingErr;
      }
      const stat = statSync(input);
      const manifestFile = stat.isDirectory() ? path.join(input, "petpack.json") : input;
      if (!existsSync(manifestFile)) {
        const missingErr = new Error(`Missing petpack.json in directory: ${input}`);
        missingErr.code = "PET_PACK_NOT_FOUND";
        throw missingErr;
      }
      try {
        raw = JSON.parse(readFileSync(manifestFile, "utf8"));
      } catch (err) {
        const parseErr = new Error(`Failed to parse PetPack JSON (${manifestFile}): ${err.message}`);
        parseErr.code = "INVALID_PET_PACK";
        throw parseErr;
      }
    }
  }

  const check = validatePetPack(raw);
  if (!check.ok) {
    const err = new Error(`Invalid PetPack v1: ${check.errors.join("; ")}`);
    err.code = "INVALID_PET_PACK";
    err.errors = check.errors;
    throw err;
  }

  return normalizePetPack(check.value);
}
