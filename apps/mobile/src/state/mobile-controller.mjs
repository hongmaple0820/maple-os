/**
 * @fileoverview Testable React Native controller for Magpie Deck Mobile.
 * Manages multi-PC mesh state, biometric gate for high/critical approvals,
 * folded diff preview, PTY virtual keybar, and bilingual en/zh formatting.
 */

import { RISK_LEVEL_RANK } from "@magpie-deck/contracts";
import { normalizeLocale, t } from "@magpie-deck/i18n";
import { MultiNodeClient } from "@magpie-deck/client-runtime";

export const PTY_MOBILE_QUICK_KEYS = Object.freeze([
  { id: "ctrl-c", label: "Ctrl+C", sequence: "\x03" },
  { id: "tab", label: "Tab", sequence: "\t" },
  { id: "esc", label: "Esc", sequence: "\x1b" },
  { id: "up", label: "Up", sequence: "\x1b[A" },
  { id: "down", label: "Down", sequence: "\x1b[B" },
  { id: "y", label: "y", sequence: "y\n" },
  { id: "n", label: "n", sequence: "n\n" },
]);

export function createMobileController({
  locale = "en",
  client = new MultiNodeClient({ hostLabel: "Magpie-Mobile" }),
  biometricVerifier = async () => ({ verified: true }),
} = {}) {
  let currentLocale = normalizeLocale(locale);
  let activeScreen = "home"; // home | sessions | approval | workbench | pairing
  let selectedAskId = null;

  function setLocale(next) {
    currentLocale = normalizeLocale(next);
    return currentLocale;
  }

  function setScreen(screen) {
    activeScreen = screen;
    return activeScreen;
  }

  function getViewState() {
    const snap = client.store.getAggregatedSnapshot();
    const pendingAsks = snap.asks.map((ask) => ({
      ...ask,
      requiresBiometricConfirm: (RISK_LEVEL_RANK[ask.riskLevel] ?? 1) >= RISK_LEVEL_RANK.high,
    }));

    return {
      locale: currentLocale,
      title: t(currentLocale, "app.name"),
      activeScreen,
      selectedAskId,
      nodes: snap.nodes,
      sessions: snap.sessions,
      asks: pendingAsks,
      quotas: snap.quotas,
      ptyQuickKeys: PTY_MOBILE_QUICK_KEYS,
    };
  }

  async function pairByQr(rawUrl) {
    const peer = await client.pairWithUrl(rawUrl);
    await client.authenticateNode(peer.environmentId);
    await client.syncNode(peer.environmentId);
    return peer;
  }

  async function decideAsk(environmentId, askId, { fenceToken, action, riskLevel = "medium", biometricConfirmed = false } = {}) {
    const isHighRisk = (RISK_LEVEL_RANK[riskLevel] ?? 1) >= RISK_LEVEL_RANK.high;
    if (isHighRisk && action !== "deny" && !biometricConfirmed) {
      const bio = await biometricVerifier({ askId, riskLevel, action });
      if (!bio?.verified) {
        return {
          ok: false,
          status: 403,
          code: "BIOMETRIC_CONFIRMATION_REQUIRED",
          error: "High/critical approval requires biometric confirmation on mobile",
        };
      }
    }
    return client.decideApproval(environmentId, askId, {
      fenceToken,
      action,
      bySurface: "mobile-rn",
    });
  }

  function resolveQuickKeySequence(keyId) {
    const found = PTY_MOBILE_QUICK_KEYS.find((k) => k.id === keyId);
    return found ? found.sequence : null;
  }

  return {
    client,
    getLocale: () => currentLocale,
    setLocale,
    setScreen,
    selectAsk: (askId) => {
      selectedAskId = askId;
      return selectedAskId;
    },
    getViewState,
    pairByQr,
    decideAsk,
    resolveQuickKeySequence,
  };
}
