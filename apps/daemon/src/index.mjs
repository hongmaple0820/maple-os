/**
 * @fileoverview Public entrypoint for @magpie-deck/daemon.
 */

export {
  DEFAULT_DAEMON_CAPABILITIES,
  DaemonAlreadyRunningError,
  acquireDaemonLock,
  defaultIpcPipe,
  isPidAlive,
  readDaemonLock,
  readDaemonToken,
  releaseDaemonLock,
  resolveDeckHome,
  sha256Hex,
} from "./lock.mjs";

export {
  DEFAULT_HUD_SETTINGS,
  McpRouterError,
  createMcpRouter,
} from "./mcp-router.mjs";

export {
  BRIDGE_PROTOCOL_VERSION,
  DAEMON_VERSION,
  WHATWG_BAD_PORTS,
  isFetchSafePort,
  listenAvoidingBadPorts,
  startDaemon,
} from "./server.mjs";
