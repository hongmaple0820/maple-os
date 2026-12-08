package top.hongmaple.magpiedeck

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import top.hongmaple.magpiedeck.wear.VelaInterconnectBridge
import top.hongmaple.magpiedeck.wear.WearEngineBridge

class WearBridgeUnitTest {
    @Test
    fun velaInterconnectEnforcesStrict512ByteCap() {
        val vela = VelaInterconnectBridge(null)
        var sentPkg = ""
        var sentBytes = 0
        val ok = vela.sendCompactFrame("""{"v":1,"ts":1700000000,"busy":2,"qMin":65}""") { pkg, bytes ->
            sentPkg = pkg
            sentBytes = bytes.size
            true
        }
        assertTrue(ok)
        assertEquals(VelaInterconnectBridge.VELA_APP_PACKAGE, sentPkg)
        assertTrue(sentBytes < 512)

        var threw = false
        try {
            vela.sendCompactFrame("x".repeat(600)) { _, _ -> true }
        } catch (e: IllegalArgumentException) {
            threw = true
        }
        assertTrue("Expected payload >= 512B to throw IllegalArgumentException", threw)
    }

    @Test
    fun wearEngineDetectsHuaweiAndFallsBackOnNonHuaweiHosts() {
        val bridge = WearEngineBridge(null)
        assertTrue(bridge.isHuaweiHostSupported(brandOverride = "HUAWEI"))
        assertTrue(bridge.isHuaweiHostSupported(brandOverride = "Honor"))
        assertFalse(bridge.isHuaweiHostSupported(brandOverride = "Samsung", manufacturerOverride = "Samsung"))

        val mode = bridge.dispatchFrame(
            compactJson = """{"v":1,"ts":1,"busy":1,"qMin":50}""",
            sendP2p = { _, _ -> true },
            fallbackParams = {
                WearEngineBridge.FallbackNotificationParams(
                    notifyId = 1,
                    askId = "ask_1",
                    fenceToken = 1,
                    riskRank = 3,
                    title = "PC · codex",
                    summaryText = "rm -rf dist",
                    hapticTimingsMs = longArrayOf(280, 80, 280)
                )
            }
        )
        assertEquals("tier1-messaging-fallback", mode)
    }

    @Test
    fun daemonClientEnforcesHighRiskCircuitBreakerThreshold() {
        val client = DeckDaemonClient("http://127.0.0.1:3477", "test-token")
        assertFalse(client.isHighRiskCircuitBroken(0))
        assertFalse(client.isHighRiskCircuitBroken(1))
        assertTrue(client.isHighRiskCircuitBroken(2))
        assertTrue(client.isHighRiskCircuitBroken(3))
    }

    @Test
    fun parseConnectionInputExtractsTailscaleHostAndFragmentToken() {
        val (url1, tok1) = MainActivity.parseConnectionInput("http://100.82.139.92:3477/#token=abc_123")
        assertEquals("http://100.82.139.92:3477", url1)
        assertEquals("abc_123", tok1)

        val (url2, tok2) = MainActivity.parseConnectionInput("http://192.168.1.6:3477/cockpit.html/", "fallback_tok")
        assertEquals("http://192.168.1.6:3477", url2)
        assertEquals("fallback_tok", tok2)
    }
}
