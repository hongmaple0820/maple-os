package top.hongmaple.magpiedeck.wear

import android.os.Build

/**
 * Tier 2 Huawei HarmonyOS Wear Engine P2P Bridge.
 * Uses Wear Engine on Huawei/Honor hosts and automatically degrades to Tier 1
 * Android MessagingStyle notifications on non-Huawei phones.
 */
class WearEngineBridge(
    private val tier1Fallback: MagpieNotificationBridgeModule? = null
) {
    companion object {
        const val HARMONY_PEER_PKG = "top.hongmaple.magpiedeck.harmony"
        const val MAX_PAYLOAD_BYTES = 512
    }

    fun isHuaweiHostSupported(brandOverride: String? = null, manufacturerOverride: String? = null): Boolean {
        val brand = (brandOverride ?: Build.BRAND ?: "").lowercase()
        val mfr = (manufacturerOverride ?: Build.MANUFACTURER ?: "").lowercase()
        return brand.contains("huawei") || brand.contains("honor") || mfr.contains("huawei")
    }

    fun dispatchFrame(
        compactJson: String,
        sendP2p: (String, ByteArray) -> Boolean,
        fallbackParams: () -> FallbackNotificationParams
    ): String {
        val bytes = compactJson.toByteArray(Charsets.UTF_8)
        require(bytes.size < MAX_PAYLOAD_BYTES) {
            "WearEngine compact frame size ${bytes.size}B exceeds < 512B cap"
        }
        if (isHuaweiHostSupported() && sendP2p(HARMONY_PEER_PKG, bytes)) {
            return "wear-engine-p2p"
        }
        val fb = fallbackParams()
        tier1Fallback?.postAgentAskNotification(
            notifyId = fb.notifyId,
            askId = fb.askId,
            fenceToken = fb.fenceToken,
            riskRank = fb.riskRank,
            senderTitle = fb.title,
            summaryText = fb.summaryText,
            hapticTimingsMs = fb.hapticTimingsMs
        )
        return "tier1-messaging-fallback"
    }

    data class FallbackNotificationParams(
        val notifyId: Int,
        val askId: String,
        val fenceToken: Int,
        val riskRank: Int,
        val title: String,
        val summaryText: String,
        val hapticTimingsMs: LongArray
    )
}
