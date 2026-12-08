/**
 * @fileoverview Public entrypoint for @magpie-deck/core.
 */

export { createStorage } from "./storage.mjs";
export { RingBuffer, NumericRingBuffer } from "./ring-buffer.mjs";
export {
  HonestyViolationError,
  TruthEngine,
  createTruthEngine,
  normalizeMtimeSession,
  readIncrementalTail,
} from "./truth-engine.mjs";
export {
  ApprovalGate,
  classifyCommandRisk,
  createApprovalGate,
} from "./approval-gate.mjs";
export {
  UsageLedger,
  arbitrateQuotas,
  createUsageLedger,
} from "./usage-ledger.mjs";
export {
  MeshNode,
  MeshSessionAuth,
  buildMdnsServiceBeacon,
  computeTrustHash,
  createMeshNode,
  createPairingUrl,
  discoverTailscalePeers,
  loadOrCreateIdentity,
  parseMdnsServiceBeacon,
  parseTailscaleStatus,
  selectBestRoute,
  signChallenge,
  validatePeerRoute,
  verifyChallenge,
} from "./mesh-node.mjs";
export {
  PluginHost,
  createPluginHost,
} from "./plugin-host.mjs";
