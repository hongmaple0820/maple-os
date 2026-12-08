/**
 * @fileoverview SDK error classes for Magpie Deck plugins.
 */

export class PermissionDeniedError extends Error {
  /**
   * @param {string} pluginId
   * @param {string} permission
   * @param {string} [detail]
   */
  constructor(pluginId, permission, detail) {
    const suffix = detail ? ` (${detail})` : "";
    super(`Plugin "${pluginId}" lacks required permission "${permission}"${suffix}`);
    this.name = "PermissionDeniedError";
    this.code = "PERMISSION_DENIED";
    this.pluginId = pluginId;
    this.permission = permission;
    this.detail = detail ?? null;
  }
}

export class PluginValidationError extends Error {
  /**
   * @param {string[]} errors
   */
  constructor(errors) {
    super(`Invalid plugin manifest or lifecycle: ${errors.join("; ")}`);
    this.name = "PluginValidationError";
    this.code = "PLUGIN_VALIDATION_ERROR";
    this.errors = errors;
  }
}
