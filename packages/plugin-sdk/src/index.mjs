/**
 * @fileoverview Public entrypoint for @magpie-deck/plugin-sdk.
 */

export { PermissionDeniedError, PluginValidationError } from "./errors.mjs";
export {
  ELEVATED_KERNEL_PERMISSIONS,
  isHostAllowed,
  validatePluginPermissions,
} from "./permissions.mjs";
export { createPluginContext } from "./context.mjs";
export { definePlugin } from "./define-plugin.mjs";
export { createTestHostStub } from "./test-stub.mjs";
