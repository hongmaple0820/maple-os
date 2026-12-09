package top.hongmaple.magpiedeck.wearable

import java.nio.charset.StandardCharsets

data class Tier1NotificationSpec(
    val askId: String,
    val fenceToken: Long,
    val title: String,
    val body: String,
    val highRiskBlocked: Boolean,
    val quickReplies: List<String>,
    val showApproveAction: Boolean,
)

data class Tier2DispatchOutcome(
    val ok: Boolean,
    val tier: String,
    val vendorHostInstalled: Boolean,
    val vendorSdkLinked: Boolean,
    val reason: String?,
    val bytes: Int,
)

enum class WearableQuickAction {
    ALLOW_ONCE,
    DENY,
    CIRCUIT_BREAKER_BLOCKED,
    INVALID,
}

object WearableCore {
    const val MAX_FRAME_BYTES: Int = 512

    fun evaluateTier2Dispatch(
        frameJson: String,
        vendorHostInstalled: Boolean,
        vendorSdkLinked: Boolean,
        tierName: String,
    ): Tier2DispatchOutcome {
        val bytes = frameJson.toByteArray(StandardCharsets.UTF_8).size
        if (bytes > MAX_FRAME_BYTES) {
            return Tier2DispatchOutcome(
                ok = false,
                tier = "tier-1-fallback",
                vendorHostInstalled = vendorHostInstalled,
                vendorSdkLinked = vendorSdkLinked,
                reason = "FRAME_EXCEEDS_512B",
                bytes = bytes,
            )
        }
        if (!vendorSdkLinked) {
            return Tier2DispatchOutcome(
                ok = false,
                tier = "tier-1-fallback",
                vendorHostInstalled = vendorHostInstalled,
                vendorSdkLinked = false,
                reason = "VENDOR_SDK_NOT_LINKED",
                bytes = bytes,
            )
        }
        if (!vendorHostInstalled) {
            return Tier2DispatchOutcome(
                ok = false,
                tier = "tier-1-fallback",
                vendorHostInstalled = false,
                vendorSdkLinked = true,
                reason = "VENDOR_HOST_NOT_INSTALLED",
                bytes = bytes,
            )
        }
        return Tier2DispatchOutcome(
            ok = true,
            tier = tierName,
            vendorHostInstalled = true,
            vendorSdkLinked = true,
            reason = null,
            bytes = bytes,
        )
    }

    fun validateInboundWatchDecision(action: String, riskRank: Int): WearableQuickAction {
        return classifyQuickReply(action, riskRank)
    }

    fun buildTier1Spec(
        askId: String,
        fenceToken: Long,
        hostLabel: String,
        toolName: String,
        summary: String,
        riskRank: Int,
    ): Tier1NotificationSpec {
        val highRisk = riskRank >= 2
        val title = if (highRisk) {
            "[高危拦截] 请回手机/PC确认 · $hostLabel·$toolName"
        } else {
            "[$hostLabel·$toolName] 待批 #$fenceToken"
        }
        val cleanSummary = summary.trim().take(120)
        val replies = if (highRisk) {
            listOf("拒绝")
        } else {
            listOf("批准", "拒绝")
        }
        return Tier1NotificationSpec(
            askId = askId,
            fenceToken = fenceToken,
            title = title,
            body = cleanSummary.ifEmpty { "$toolName #$fenceToken" },
            highRiskBlocked = highRisk,
            quickReplies = replies,
            showApproveAction = !highRisk,
        )
    }

    fun classifyQuickReply(replyText: String, riskRank: Int): WearableQuickAction {
        val trimmed = replyText.trim()
        val lower = trimmed.lowercase()
        val isDeny = lower in setOf("deny", "reject", "no", "n", "block", "cancel") ||
            trimmed in setOf("拒绝", "驳回", "拦截", "取消", "不批准")
        if (isDeny) return WearableQuickAction.DENY

        val isAllow = lower in setOf("allow", "allow-once", "approve", "yes", "y", "ok") ||
            trimmed in setOf("批准", "允许", "同意", "放行")
        if (!isAllow) return WearableQuickAction.INVALID

        return if (riskRank >= 2) {
            WearableQuickAction.CIRCUIT_BREAKER_BLOCKED
        } else {
            WearableQuickAction.ALLOW_ONCE
        }
    }

    fun isFrameWithinCap(utf8Json: String): Boolean =
        utf8Json.toByteArray(StandardCharsets.UTF_8).size <= MAX_FRAME_BYTES

    fun phoneWaveformTimings(waveform: String): LongArray = when (waveform) {
        "task-completed" -> longArrayOf(0, 60)
        "pending-normal-ask" -> longArrayOf(0, 80, 90, 80, 90, 220)
        "high-risk-or-low-quota" -> longArrayOf(0, 280, 80, 280, 80, 280)
        "paper-plane-collab" -> longArrayOf(0, 45, 70, 45)
        else -> longArrayOf(0, 60)
    }
}
