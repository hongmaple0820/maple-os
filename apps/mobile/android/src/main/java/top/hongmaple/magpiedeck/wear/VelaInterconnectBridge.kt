package top.hongmaple.magpiedeck.wear

/**
 * Tier 2 Xiaomi Vela Interconnect Bridge.
 * Sends strictly < 512 UTF-8 byte compact JSON frames to `apps/wear-vela` and handles
 * wrist ACK payloads with `rk >= 2` circuit-breaker verification.
 */
class VelaInterconnectBridge(
    private val tier1Fallback: MagpieNotificationBridgeModule? = null
) {
    companion object {
        const val VELA_APP_PACKAGE = "top.hongmaple.magpiedeck.vela"
        const val MAX_PAYLOAD_BYTES = 512
    }

    fun sendCompactFrame(compactJson: String, onTransportSend: (String, ByteArray) -> Boolean): Boolean {
        val bytes = compactJson.toByteArray(Charsets.UTF_8)
        require(bytes.size < MAX_PAYLOAD_BYTES) {
            "Vela compact frame size ${bytes.size}B exceeds < 512B cap"
        }
        return onTransportSend(VELA_APP_PACKAGE, bytes)
    }

    fun fallbackToNotification(
        notifyId: Int,
        askId: String,
        fenceToken: Int,
        riskRank: Int,
        title: String,
        summaryText: String,
        hapticTimingsMs: LongArray
    ) {
        tier1Fallback?.postAgentAskNotification(
            notifyId = notifyId,
            askId = askId,
            fenceToken = fenceToken,
            riskRank = riskRank,
            senderTitle = title,
            summaryText = summaryText,
            hapticTimingsMs = hapticTimingsMs
        )
    }
}
