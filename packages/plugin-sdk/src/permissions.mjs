/**
 * @fileoverview Plugin permission validation and host allowlist helpers.
 */

import { validateDeckPluginManifest } from "@magpie-deck/contracts";

export const ELEVATED_KERNEL_PERMISSIONS = Object.freeze([
  "workspace:git-mutate",
  "pty:spawn",
  "approvals:decide",
]);

/**
 * Check if a URL's hostname matches a plugin's allowedHosts list.
 * Supports exact hostname match or `*.example.com` subdomain suffix.
 * @param {string} urlStr
 * @param {string[]} allowedHosts
 * @returns {{ ok: boolean, hostname?: string, reason?: string }}
 */
export function isHostAllowed(urlStr, allowedHosts = []) {
  let parsed;
  try {
    parsed = new URL(urlStr);
  } catch {
    return { ok: false, reason: "Invalid URL" };
  }

  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    return { ok: false, reason: `Unsupported protocol "${parsed.protocol}"` };
  }

  const host = parsed.hostname.toLowerCase();
  for (const rawPattern of allowedHosts) {
    const pattern = String(rawPattern).trim().toLowerCase();
    if (!pattern) continue;
    if (pattern.startsWith("*.")) {
      const domain = pattern.slice(2);
      if (host === domain || host.endsWith(`.${domain}`)) {
        return { ok: true, hostname: host };
      }
    } else if (host === pattern) {
      return { ok: true, hostname: host };
    }
  }

  return { ok: false, hostname: host, reason: `Host "${host}" is not in allowedHosts` };
}

/**
 * Validate plugin permission declarations against tier safety policies.
 * @param {object} manifest
 * @param {{ strict?: boolean }} [options]
 * @returns {{
 *   ok: boolean,
 *   errors: string[],
 *   warnings: string[],
 *   grantedPermissions: string[],
 *   requiresHostApproval: string[],
 * }}
 */
export function validatePluginPermissions(manifest, options = {}) {
  const base = validateDeckPluginManifest(manifest);
  if (!base.ok) {
    return {
      ok: false,
      errors: base.errors,
      warnings: [],
      grantedPermissions: [],
      requiresHostApproval: [],
    };
  }

  const errors = [];
  const warnings = [];
  const requiresHostApproval = [];
  const perms = [...new Set(manifest.permissions)];

  if (manifest.tier === "community-sandbox") {
    for (const perm of perms) {
      if (ELEVATED_KERNEL_PERMISSIONS.includes(perm)) {
        requiresHostApproval.push(perm);
        const msg = `Community sandbox plugin "${manifest.id}" declares elevated permission "${perm}" which requires explicit host approval`;
        if (options.strict) {
          errors.push(msg);
        } else {
          warnings.push(msg);
        }
      }
    }
    if (Array.isArray(manifest.allowedHosts) && manifest.allowedHosts.some((h) => h === "*" || h === "*.*")) {
      errors.push('Community sandbox plugins cannot declare wildcard "*" in allowedHosts');
    }
  }

  return {
    ok: errors.length === 0,
    errors,
    warnings,
    grantedPermissions: perms,
    requiresHostApproval,
  };
}
