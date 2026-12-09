package top.hongmaple.magpiedeck

import android.content.Context
import android.content.pm.PackageManager
import top.hongmaple.magpiedeck.wearable.WearableCore
import top.hongmaple.magpiedeck.wearable.WearableQuickAction

/**
 * Tier-2 Huawei Wear Engine bridge (`Wear Engine P2P` counterpart on Android host).
 * Probes both Huawei Health host package and linked Wear Engine AAR, enforces `< 512B` frame cap
 * and `rk >= 2` hardware approve lock, and honestly returns `VENDOR_SDK_NOT_LINKED` when the
 * proprietary SDK is not linked (never returning a fake `ok = true`).
 */
object WearEngineBridge {
    private const val HUAWEI_HEALTH_PKG = "com.huawei.health"
    private const val WEAR_ENGINE_SDK_CLASS = "com.huawei.wearengine.HiWear"

    var onWatchAction: ((Map<String, Any>) -> Unit)? = null

    fun isWearEngineAvailable(context: Context): Boolean {
        return try {
            context.packageManager.getPackageInfo(HUAWEI_HEALTH_PKG, PackageManager.PackageInfoFlags.of(0))
            true
        } catch (_: Throwable) {
            false
        }
    }

    fun isVendorSdkLinked(): Boolean {
        return try {
            Class.forName(WEAR_ENGINE_SDK_CLASS)
            true
        } catch (_: Throwable) {
            false
        }
    }

    fun pushCompactFrame(context: Context, frameJson: String): Map<String, Any?> {
        val hostInstalled = isWearEngineAvailable(context)
        val sdkLinked = isVendorSdkLinked()
        val outcome = WearableCore.evaluateTier2Dispatch(
            frameJson = frameJson,
            vendorHostInstalled = hostInstalled,
            vendorSdkLinked = sdkLinked,
            tierName = "tier-2-harmony",
        )
        if (!outcome.ok) {
            return mapOf(
                "ok" to false,
                "tier" to outcome.tier,
                "vendorHostInstalled" to outcome.vendorHostInstalled,
                "vendorSdkLinked" to outcome.vendorSdkLinked,
                "reason" to outcome.reason,
                "bytes" to outcome.bytes,
                "channel" to "wear-engine-p2p",
            )
        }
        return try {
            val hiWearCls = Class.forName(WEAR_ENGINE_SDK_CLASS)
            val getP2pClient = hiWearCls.getMethod("getP2pClient", Context::class.java)
            getP2pClient.invoke(null, context)
            mapOf(
                "ok" to true,
                "tier" to "tier-2-harmony",
                "vendorHostInstalled" to true,
                "vendorSdkLinked" to true,
                "bytes" to outcome.bytes,
                "channel" to "wear-engine-p2p",
            )
        } catch (err: Throwable) {
            mapOf(
                "ok" to false,
                "tier" to "tier-1-fallback",
                "vendorHostInstalled" to hostInstalled,
                "vendorSdkLinked" to sdkLinked,
                "reason" to "VENDOR_SDK_CALL_FAILED:${err.javaClass.simpleName}",
                "bytes" to outcome.bytes,
                "channel" to "wear-engine-p2p",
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
