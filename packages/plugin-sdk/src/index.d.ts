export const SCHEMA_VERSION = "magpie-deck.plugin.v2";
export const PETPACK_SCHEMA_VERSION = "magpie-deck.petpack.v1";
export const ALLOWED_PERMISSIONS: readonly string[];

export interface PluginUiSlot {
  id: string;
  title: { en: string; zh: string };
  entry: string;
  sandbox: "allow-scripts";
}

export interface PluginManifest {
  schema: "magpie-deck.plugin.v2";
  id: string;
  name: { en: string; zh: string };
  version: string;
  tier: "builtin-crate" | "asset-pack" | "external-rpc";
  runtime?: {
    command: string;
    args?: string[];
    transport: "stdio-jsonrpc";
  };
  activationEvents?: string[];
  permissions?: string[];
  allowedHosts?: string[];
  uiSlot?: PluginUiSlot;
}

export type RpcHandler = (params: Record<string, unknown>) => unknown | Promise<unknown>;

export interface PluginDefinition {
  manifest: PluginManifest;
  methods?: Record<string, RpcHandler>;
}

export function validateManifest(manifest: PluginManifest): PluginManifest;
export function definePlugin(definition: PluginDefinition): Readonly<PluginDefinition>;
export function startStdioRpcServer(
  pluginDef: PluginDefinition,
  io?: { input?: NodeJS.ReadableStream; output?: NodeJS.WritableStream }
): { close: () => void };
export function createTestHostStub(pluginDef: PluginDefinition): {
  manifest: PluginManifest;
  call(method: string, params?: Record<string, unknown>): Promise<unknown>;
};
