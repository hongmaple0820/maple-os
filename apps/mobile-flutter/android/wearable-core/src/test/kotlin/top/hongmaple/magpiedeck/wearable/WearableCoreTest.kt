package top.hongmaple.magpiedeck.wearable

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class WearableCoreTest {
    @Test
    fun highRiskAsksStripApproveAndTriggerCircuitBreaker() {
        val low = WearableCore.buildTier1Spec("a1", 10L, "4090", "Bash", "cargo test", 0)
        assertTrue(low.showApproveAction)
        assertTrue(low.quickReplies.contains("批准"))
        assertEquals(WearableQuickAction.ALLOW_ONCE, WearableCore.classifyQuickReply("批准", 0))

        val critical = WearableCore.buildTier1Spec("a2", 11L, "4090", "Bash", "git push --force", 3)
        assertTrue(critical.highRiskBlocked)
        assertFalse(critical.showApproveAction)
        assertFalse(critical.quickReplies.contains("批准"))
        assertEquals(WearableQuickAction.CIRCUIT_BREAKER_BLOCKED, WearableCore.classifyQuickReply("批准", 3))
        assertEquals(WearableQuickAction.DENY, WearableCore.classifyQuickReply("拒绝", 3))
    }

    @Test
    fun tier2DispatchNeverClaimsOkWhenVendorSdkAbsentAndEnforcesInboundBreaker() {
        val frame = """{"v":1,"ts":1,"busy":1,"qMin":255}"""
        val unlinked = WearableCore.evaluateTier2Dispatch(
            frameJson = frame,
            vendorHostInstalled = true,
            vendorSdkLinked = false,
            tierName = "tier-2-vela",
        )
        assertFalse(unlinked.ok)
        assertEquals("tier-1-fallback", unlinked.tier)
        assertEquals("VENDOR_SDK_NOT_LINKED", unlinked.reason)

        val oversized = WearableCore.evaluateTier2Dispatch(
            frameJson = "x".repeat(600),
            vendorHostInstalled = true,
            vendorSdkLinked = true,
            tierName = "tier-2-harmony",
        )
        assertFalse(oversized.ok)
        assertEquals("FRAME_EXCEEDS_512B", oversized.reason)

        assertEquals(
            WearableQuickAction.CIRCUIT_BREAKER_BLOCKED,
            WearableCore.validateInboundWatchDecision("allow-once", 2),
        )
        assertEquals(
            WearableQuickAction.DENY,
            WearableCore.validateInboundWatchDecision("deny", 2),
        )
    }
}
