/**
 * @fileoverview Plugin definition wrapper with compile-free manifest & lifecycle checks.
 */

import { PluginValidationError } from "./errors.mjs";
import { validatePluginPermissions } from "./permissions.mjs";

/**
 * Define and validate a Magpie Deck plugin.
 * @param {object} manifest
 * @param {{ activate: (ctx: object) => unknown | Promise<unknown>, deactivate?: () => unknown | Promise<unknown> }} lifecycle
 * @returns {{ manifest: object, activate: Function, deactivate: Function }}
 */
export function definePlugin(manifest, lifecycle) {
  const permResult = validatePluginPermissions(manifest);
  const errors = [...permResult.errors];

  if (!lifecycle || typeof lifecycle !== "object") {
    errors.push("lifecycle must be an object with an activate(ctx) function");
  } else {
    if (typeof lifecycle.activate !== "function") {
      errors.push("lifecycle.activate must be a function");
    }
    if (lifecycle.deactivate !== undefined && typeof lifecycle.deactivate !== "function") {
      errors.push("lifecycle.deactivate must be a function when provided");
    }
  }

  if (errors.length > 0) {
    throw new PluginValidationError(errors);
  }

  return Object.freeze({
    manifest: structuredClone(manifest),
    activate: lifecycle.activate,
    deactivate: lifecycle.deactivate ?? (async () => {}),
  });
}
