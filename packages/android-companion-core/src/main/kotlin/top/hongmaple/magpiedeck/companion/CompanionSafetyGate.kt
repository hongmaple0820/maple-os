package top.hongmaple.magpiedeck.companion

import java.util.ArrayDeque
import java.util.concurrent.atomic.AtomicBoolean

enum class CompanionRiskLevel(val wire: String, val rank: Int) {
    LOW("low", 0),
    MEDIUM("medium", 1),
    HIGH("high", 2),
    CRITICAL("critical", 3),
}

enum class GateVerdict(val wire: String) {
    ALLOWED("allowed"),
    REQUIRES_CONFIRMATION("requires_confirmation"),
    DENIED("denied"),
}

data class SafetyDecision(
    val verdict: GateVerdict,
    val riskLevel: CompanionRiskLevel,
    val code: String,
    val reason: String,
) {
    fun toMap(): Map<String, Any?> = mapOf(
        "verdict" to verdict.wire,
        "riskLevel" to riskLevel.wire,
        "code" to code,
        "reason" to reason,
    )
}

data class CompanionAuditEntry(
    val tsMs: Long,
    val action: String,
    val targetPackage: String?,
    val summary: String,
    val verdict: String,
    val riskLevel: String,
    val code: String,
    val reason: String,
) {
    fun toMap(): Map<String, Any?> = mapOf(
        "tsMs" to tsMs,
        "action" to action,
        "targetPackage" to targetPackage,
        "summary" to summary,
        "verdict" to verdict,
        "riskLevel" to riskLevel,
        "code" to code,
        "reason" to reason,
    )
}

/**
 * Clean-room local SafetyGate governing all Android Companion Agent actions.
 *
 * Enforces:
 * 1. Explicit opt-in (`automationEnabled` defaults to false).
 * 2. One-tap emergency kill switch (`emergencyStopActive`).
 * 3. Hard blocklist for financial, payment, password manager, and system security packages.
 * 4. Explicit user confirmation gate before UI clicks, text input, or cross-app navigation.
 * 5. Bounded local audit log and OTP/verification-code redaction for notification summaries.
 */
object CompanionSafetyGate {
    private const val MAX_AUDIT_ENTRIES = 120

    private val automationEnabled = AtomicBoolean(false)
    private val emergencyStopActive = AtomicBoolean(false)
    private val auditLock = Any()
    private val auditLog = ArrayDeque<CompanionAuditEntry>(MAX_AUDIT_ENTRIES)

    private val sensitivePackageFragments = listOf(
        "alipay",
        "eg.android.alipaygphone",
        "wallet",
        "bank",
        "unionpay",
        "paypal",
        "stripe",
        "1password",
        "bitwarden",
        "keepass",
        "lastpass",
        "authenticator",
        "authy",
        "packageinstaller",
        "permissioncontroller",
        "com.android.settings",
        "com.android.vending",
        "com.google.android.gms.auth",
    )

    private val hardBlockedTextTokens = listOf(
        "password",
        "passcode",
        "cvv",
        "转账",
        "确认付款",
        "立即支付",
        "恢复出厂",
        "清除所有数据",
        "factory reset",
    )

    private val otpRegex = Regex("""(?<!\d)\d{4,8}(?!\d)""")

    fun isAutomationEnabled(): Boolean = automationEnabled.get()

    fun setAutomationEnabled(enabled: Boolean) {
        automationEnabled.set(enabled)
        if (enabled && emergencyStopActive.get()) {
            emergencyStopActive.set(false)
        }
        recordAudit(
            action = "policy.automation",
            targetPackage = null,
            summary = "automationEnabled=$enabled",
            decision = SafetyDecision(
                verdict = GateVerdict.ALLOWED,
                riskLevel = CompanionRiskLevel.LOW,
                code = "POLICY_UPDATED",
                reason = if (enabled) "User enabled local companion automation" else "User disabled local companion automation",
            ),
        )
    }

    fun isEmergencyStopped(): Boolean = emergencyStopActive.get()

    fun triggerEmergencyStop(reason: String = "User triggered emergency stop") {
        emergencyStopActive.set(true)
        automationEnabled.set(false)
        recordAudit(
            action = "policy.emergency_stop",
            targetPackage = null,
            summary = reason,
            decision = SafetyDecision(
                verdict = GateVerdict.DENIED,
                riskLevel = CompanionRiskLevel.CRITICAL,
                code = "EMERGENCY_STOP_TRIGGERED",
                reason = reason,
            ),
        )
    }

    fun clearEmergencyStop() {
        emergencyStopActive.set(false)
        recordAudit(
            action = "policy.emergency_clear",
            targetPackage = null,
            summary = "Emergency stop cleared (automation remains disabled until re-enabled)",
            decision = SafetyDecision(
                verdict = GateVerdict.ALLOWED,
                riskLevel = CompanionRiskLevel.LOW,
                code = "EMERGENCY_STOP_CLEARED",
                reason = "Emergency stop latch cleared by user",
            ),
        )
    }

    fun isSensitivePackage(packageName: String?): Boolean {
        val pkg = packageName?.trim()?.lowercase().orEmpty()
        if (pkg.isEmpty()) return false
        return sensitivePackageFragments.any { pkg.contains(it) }
    }

    fun classifyActionRisk(action: String, targetPackage: String?, targetText: String?): CompanionRiskLevel {
        if (isSensitivePackage(targetPackage)) {
            return CompanionRiskLevel.CRITICAL
        }
        val textLower = targetText?.lowercase().orEmpty()
        if (hardBlockedTextTokens.any { textLower.contains(it) }) {
            return CompanionRiskLevel.CRITICAL
        }
        return when (action.lowercase()) {
            "capture_ui_tree", "list_apps", "read_notifications", "read_clipboard" -> CompanionRiskLevel.LOW
            "launch_app", "open_deeplink", "global_action" -> CompanionRiskLevel.MEDIUM
            "click_text", "tap_xy", "input_text", "write_clipboard" -> CompanionRiskLevel.HIGH
            else -> CompanionRiskLevel.HIGH
        }
    }

    fun evaluate(
        action: String,
        targetPackage: String? = null,
        targetText: String? = null,
        explicitlyConfirmed: Boolean = false,
    ): SafetyDecision {
        val risk = classifyActionRisk(action, targetPackage, targetText)
        val isMutating = risk.rank >= CompanionRiskLevel.MEDIUM.rank

        val decision = when {
            emergencyStopActive.get() -> SafetyDecision(
                verdict = GateVerdict.DENIED,
                riskLevel = CompanionRiskLevel.CRITICAL,
                code = "EMERGENCY_STOP_ACTIVE",
                reason = "Companion automation halted by emergency stop latch",
            )
            isSensitivePackage(targetPackage) -> SafetyDecision(
                verdict = GateVerdict.DENIED,
                riskLevel = CompanionRiskLevel.CRITICAL,
                code = "SENSITIVE_PACKAGE_BLOCKED",
                reason = "Target package `$targetPackage` is protected by SafetyGate denylist",
            )
            hardBlockedTextTokens.any { targetText?.lowercase().orEmpty().contains(it) } -> SafetyDecision(
                verdict = GateVerdict.DENIED,
                riskLevel = CompanionRiskLevel.CRITICAL,
                code = "SENSITIVE_TEXT_BLOCKED",
                reason = "Action target contains protected payment/password/reset keywords",
            )
            isMutating && !automationEnabled.get() -> SafetyDecision(
                verdict = GateVerdict.DENIED,
                riskLevel = risk,
                code = "AUTOMATION_DISABLED",
                reason = "Enable Local Companion Automation in MapleOS Mobile before running `$action`",
            )
            isMutating && !explicitlyConfirmed -> SafetyDecision(
                verdict = GateVerdict.REQUIRES_CONFIRMATION,
                riskLevel = risk,
                code = "EXPLICIT_CONSENT_REQUIRED",
                reason = "Action `$action` (${risk.wire} risk) requires explicit user confirmation",
            )
            else -> SafetyDecision(
                verdict = GateVerdict.ALLOWED,
                riskLevel = risk,
                code = "ALLOWED",
                reason = "Passed SafetyGate checks",
            )
        }

        recordAudit(
            action = action,
            targetPackage = targetPackage,
            summary = targetText?.take(80) ?: action,
            decision = decision,
        )
        return decision
    }

    fun redactNotificationText(raw: String?): String {
        val text = raw?.trim().orEmpty()
        if (text.isEmpty()) return ""
        val lower = text.lowercase()
        val looksLikeOtp = lower.contains("验证码") ||
            lower.contains("校验码") ||
            lower.contains("动态码") ||
            lower.contains("verification") ||
            lower.contains("otp") ||
            lower.contains("code")
        return if (looksLikeOtp) {
            otpRegex.replace(text, "••••••")
        } else {
            text
        }
    }

    fun listAuditLog(limit: Int = 50): List<Map<String, Any?>> {
        val clamped = limit.coerceIn(1, MAX_AUDIT_ENTRIES)
        synchronized(auditLock) {
            return auditLog.take(clamped).map { it.toMap() }
        }
    }

    fun auditCount(): Int = synchronized(auditLock) { auditLog.size }

    private fun recordAudit(
        action: String,
        targetPackage: String?,
        summary: String,
        decision: SafetyDecision,
    ) {
        val entry = CompanionAuditEntry(
            tsMs = System.currentTimeMillis(),
            action = action,
            targetPackage = targetPackage,
            summary = summary,
            verdict = decision.verdict.wire,
            riskLevel = decision.riskLevel.wire,
            code = decision.code,
            reason = decision.reason,
        )
        synchronized(auditLock) {
            auditLog.addFirst(entry)
            while (auditLog.size > MAX_AUDIT_ENTRIES) {
                auditLog.removeLast()
            }
        }
    }
}
