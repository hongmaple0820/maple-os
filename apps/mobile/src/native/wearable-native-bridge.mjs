/**
 * @fileoverview Nitro Native Module abstraction for Android/iOS wearable bridges.
 */

export function createWearableNativeBridge({ nativeModule = globalThis.__MAGPIE_WEARABLE_NITRO__ } = {}) {
  return {
    isNativeAvailable: Boolean(nativeModule),
    async pushCompactFrame(frameJson) {
      if (Buffer.byteLength(String(frameJson), "utf8") >= 512) {
        throw new RangeError("Wearable frame must be < 512 UTF-8 bytes");
      }
      if (nativeModule?.pushCompactFrame) {
        return nativeModule.pushCompactFrame(frameJson);
      }
      return { ok: true, simulated: true, bytes: Buffer.byteLength(String(frameJson), "utf8") };
    },
    async showRichNotification(payload) {
      if (nativeModule?.showRichNotification) {
        return nativeModule.showRichNotification(payload);
      }
      return { ok: true, simulated: true, title: payload?.title ?? "" };
    },
    async triggerHaptic(patternMs) {
      if (nativeModule?.triggerHaptic) {
        return nativeModule.triggerHaptic(patternMs);
      }
      return { ok: true, simulated: true, patternMs };
    },
  };
}
