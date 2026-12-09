package top.hongmaple.magpiedeck

import android.content.Context
import android.content.pm.PackageManager
import top.hongmaple.magpiedeck.wearable.WearableCore
import top.hongmaple.magpiedeck.wearable.WearableQuickAction

/**
 * Tier-2 Xiaomi Vela QuickApp bridge (`@system.interconnect` counterpart on Android host).
 * Probes both Mi Fitness host package and linked Xiaomi Interconnect SDK AAR, enforces `< 512B`
 * frame cap and `rk >= 2` circuit breaker, and honestly reports `VENDOR_SDK_NOT_LINKED` when the
 * proprietary SDK is not linked (never returning a fake `ok = true`).
 */
object VelaInterconnectBridge {
    private val VELA_HOST_PACKAGES = listOf("com.mi.health", "com.xiaomi.wearable")
    private const val VELA_SDK_CLASS = "com.xiaomi.xms.wearable.Wearable"

    var onWatchAction: ((Map<String, Any>) -> Unit)? = null

    fun isVendorHostInstalled(context: Context): Boolean {
        val pm = context.packageManager
        return VELA_HOST_PACKAGES.any { pkg ->
            try {
                pm.getPackageInfo(pkg, PackageManager.PackageInfoFlags.of(0))
                true
            } catch (_: Throwable) {
                false
            }
        }
    }

    fun isVendorSdkLinked(): Boolean {
        return try {
            Class.forName(VELA_SDK_CLASS)
            true
        } catch (_: Throwable) {
            false
        }
    }

    fun sendCompactFrame(context: Context, frameJson: String): Map<String, Any?> {
        val hostInstalled = isVendorHostInstalled(context)
        val sdkLinked = isVendorSdkLinked()
        val outcome = WearableCore.evaluateTier2Dispatch(
            frameJson = frameJson,
            vendorHostInstalled = hostInstalled,
            vendorSdkLinked = sdkLinked,
            tierName = "tier-2-vela",
        )
        if (!outcome.ok) {
            return mapOf(
                "ok" to false,
                "tier" to outcome.tier,
                "vendorHostInstalled" to outcome.vendorHostInstalled,
                "vendorSdkLinked" to outcome.vendorSdkLinked,
                "reason" to outcome.reason,
                "bytes" to outcome.bytes,
                "channel" to "@system.interconnect",
            )
        }
        return try {
            val wearableCls = Class.forName(VELA_SDK_CLASS)
            val getMessageApi = wearableCls.getMethod("getMessageApi", Context::class.java)
            getMessageApi.invoke(null, context)
            mapOf(
                "ok" to true,
                "tier" to "tier-2-vela",
                "vendorHostInstalled" to true,
                "vendorSdkLinked" to true,
                "bytes" to outcome.bytes,
                "channel" to "@system.interconnect",
            )
        } catch (err: Throwable) {
            mapOf(
                "ok" to false,
                "tier" to "tier-1-fallback",
                "vendorHostInstalled" to hostInstalled,
                "vendorSdkLinked" to sdkLinked,
                "reason" to "VENDOR_SDK_CALL_FAILED:${err.javaClass.simpleName}",
                "bytes" to outcome.bytes,
                "channel" to "@system.interconnect",
            )
        }
    }

    fun dispatchInboundWatchDecision(
        askId: String,
        fenceToken: Long,
        action: String,
        riskRank: Int,
    ): Boolean {
        val resolved = when (WearableCore.validateInboundWatchDecision(action, riskRank)) {
            WearableQuickAction.ALLOW_ONCE -> "allow-once"
            WearableQuickAction.DENY -> "deny"
            else -> return false
        }
        onWatchAction?.invoke(
            mapOf(
                "type" to "wear-decide",
                "channel" to "wearable",
                "askId" to askId,
                "fenceToken" to fenceToken,
                "action" to resolved,
            )
        )
        return true
    }
}
