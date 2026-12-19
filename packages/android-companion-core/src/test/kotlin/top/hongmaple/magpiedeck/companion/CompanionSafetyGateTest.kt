package top.hongmaple.magpiedeck.companion

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class CompanionSafetyGateTest {
    @Before
    fun resetGate() {
        CompanionSafetyGate.clearEmergencyStop()
        CompanionSafetyGate.setAutomationEnabled(false)
    }

    @Test
    fun blocksMutatingActionsWhenAutomationOptInIsOff() {
        val decision = CompanionSafetyGate.evaluate(
            action = "launch_app",
            targetPackage = "com.example.notes",
            targetText = "Notes",
            explicitlyConfirmed = true,
        )
        assertEquals(GateVerdict.DENIED, decision.verdict)
        assertEquals("AUTOMATION_DISABLED", decision.code)
    }

    @Test
    fun hardBlocksSensitiveFinancialAndSecurityPackages() {
        CompanionSafetyGate.setAutomationEnabled(true)
        assertTrue(CompanionSafetyGate.isSensitivePackage("com.eg.android.AlipayGphone"))
        assertTrue(CompanionSafetyGate.isSensitivePackage("com.x8bit.bitwarden"))
        assertFalse(CompanionSafetyGate.isSensitivePackage("com.example.notes"))

        val decision = CompanionSafetyGate.evaluate(
            action = "launch_app",
            targetPackage = "com.eg.android.AlipayGphone",
            targetText = "Alipay",
            explicitlyConfirmed = true,
        )
        assertEquals(GateVerdict.DENIED, decision.verdict)
        assertEquals("SENSITIVE_PACKAGE_BLOCKED", decision.code)
        assertEquals(CompanionRiskLevel.CRITICAL, decision.riskLevel)
    }

    @Test
    fun requiresExplicitConfirmationAndEmergencyStopOverridesAll() {
        CompanionSafetyGate.setAutomationEnabled(true)

        val unconfirmed = CompanionSafetyGate.evaluate(
            action = "launch_app",
            targetPackage = "com.example.notes",
            targetText = "Open notes",
            explicitlyConfirmed = false,
        )
        assertEquals(GateVerdict.REQUIRES_CONFIRMATION, unconfirmed.verdict)

        val confirmed = CompanionSafetyGate.evaluate(
            action = "launch_app",
            targetPackage = "com.example.notes",
            targetText = "Open notes",
            explicitlyConfirmed = true,
        )
        assertEquals(GateVerdict.ALLOWED, confirmed.verdict)

        CompanionSafetyGate.triggerEmergencyStop("test kill switch")
        assertTrue(CompanionSafetyGate.isEmergencyStopped())
        assertFalse(CompanionSafetyGate.isAutomationEnabled())
        val afterStop = CompanionSafetyGate.evaluate(
            action = "launch_app",
            targetPackage = "com.example.notes",
            targetText = "Open notes",
            explicitlyConfirmed = true,
        )
        assertEquals(GateVerdict.DENIED, afterStop.verdict)
        assertEquals("EMERGENCY_STOP_ACTIVE", afterStop.code)
    }

    @Test
    fun redactsOtpCodesInNotificationSummaries() {
        val redacted = CompanionSafetyGate.redactNotificationText("Your login verification code is 482910 valid for 5m")
        assertFalse(redacted.contains("482910"))
        assertTrue(redacted.contains("••••••"))
    }
}
