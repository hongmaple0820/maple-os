/**
 * @fileoverview Public entrypoint for @magpie-deck/web-cockpit.
 * Provides strict whitelisted static asset resolution (including `/stage/*` aliases
 * for `/stage/obs`), zero-build public directory lookup, and privacy masking helpers.
 */

import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  applyPrivacyMask,
  maskCost,
  maskEmail,
  maskPath,
  maskPrivacyValue,
} from "../public/shared/privacy.mjs";

const PUBLIC_DIR = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "public",
);

const MIME_TYPES = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
});

/**
 * Strict static file whitelist mapping URL pathname -> relative file under `public/`.
 */
export const WEB_COCKPIT_ROUTES = Object.freeze({
  "/": "cockpit.html",
  "/cockpit.html": "cockpit.html",
  "/stage.html": "stage.html",
  "/stage/obs": "stage-obs.html",
  "/stage-obs.html": "stage-obs.html",
  "/hud.mjs": "hud.mjs",
  "/hud.css": "hud.css",
  "/stage.mjs": "stage.mjs",
  "/stage.css": "stage.css",
  "/cockpit.mjs": "cockpit.mjs",
  "/cockpit.css": "cockpit.css",
  "/shared/api.mjs": "shared/api.mjs",
  "/shared/privacy.mjs": "shared/privacy.mjs",
  "/shared/i18n-client.mjs": "shared/i18n-client.mjs",
  "/shared/receipt3d.mjs": "shared/receipt3d.mjs",
  "/shared/sandbox-host.mjs": "shared/sandbox-host.mjs",
  "/shared/stage-loop.mjs": "shared/stage-loop.mjs",
});

/**
 * Return the absolute path to `apps/web-cockpit/public`.
 * @returns {string}
 */
export function getWebCockpitPublicDir() {
  return PUBLIC_DIR;
}

/**
 * Resolve a whitelisted static asset from an HTTP request pathname.
 * Supports both `/<asset>` and `/stage/<asset>` aliases (for `/stage/obs` relative links),
 * while strictly blocking path traversal (`..`, backslashes, encoded segments) and
 * rejecting non-whitelisted files.
 *
 * @param {string} rawPathname
 * @returns {{ routePath: string, relativePath: string, filePath: string, contentType: string } | null}
 */
export function resolveStaticAsset(rawPathname) {
  if (typeof rawPathname !== "string" || rawPathname.length === 0) {
    return null;
  }

  let decoded;
  try {
    decoded = decodeURIComponent(rawPathname);
  } catch {
    return null;
  }

  // Reject any traversal attempt, backslashes, null bytes, or double slashes
  if (
    decoded.includes("\0") ||
    decoded.includes("\\") ||
    decoded.includes("..") ||
    rawPathname.includes("..")
  ) {
    return null;
  }

  let normalized = decoded.replace(/\/{2,}/g, "/");
  if (!normalized.startsWith("/")) {
    normalized = `/${normalized}`;
  }

  let relativePath = WEB_COCKPIT_ROUTES[normalized];

  // Support `/stage/<whitelisted-asset>` alias for `/stage/obs` relative references
  if (!relativePath && normalized.startsWith("/stage/")) {
    const suffix = normalized.slice("/stage".length);
    if (suffix && suffix !== "/" && !suffix.startsWith("/stage/")) {
      const candidate = WEB_COCKPIT_ROUTES[suffix];
      if (candidate && suffix !== "/") {
        relativePath = candidate;
      }
    }
  }

  if (!relativePath) {
    return null;
  }

  const filePath = path.resolve(PUBLIC_DIR, relativePath);
  const relToPublic = path.relative(PUBLIC_DIR, filePath);
  if (
    !relToPublic ||
    relToPublic.startsWith("..") ||
    path.isAbsolute(relToPublic)
  ) {
    return null;
  }

  const ext = path.extname(relativePath).toLowerCase();
  const contentType = MIME_TYPES[ext] ?? "application/octet-stream";

  return {
    routePath: normalized,
    relativePath,
    filePath,
    contentType,
  };
}

export {
  applyPrivacyMask,
  maskCost,
  maskEmail,
  maskPath,
  maskPrivacyValue,
};
