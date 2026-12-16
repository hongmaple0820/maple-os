package top.hongmaple.magpiedeck.companion

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings

/**
 * Native Android Intent, Launcher, Clipboard, and Settings controller (zero ADB dependency).
 */
object CompanionAppController {
    private val allowedDeepLinkSchemes = setOf("https", "http", "mailto", "tel", "geo", "magpie-deck")

    fun listLaunchableApps(context: Context, query: String? = null, limit: Int = 60): List<Map<String, Any?>> {
        val pm = context.packageManager
        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        val resolved = pm.queryIntentActivities(intent, 0)
        val needle = query?.trim()?.lowercase().orEmpty()
        val seen = HashSet<String>()
        val items = ArrayList<Map<String, Any?>>()

        for (info in resolved) {
            val pkg = info.activityInfo?.packageName ?: continue
            if (!seen.add(pkg)) continue
            val label = info.loadLabel(pm)?.toString()?.trim().orEmpty().ifEmpty { pkg }
            if (needle.isNotEmpty() && !label.lowercase().contains(needle) && !pkg.lowercase().contains(needle)) {
                continue
            }
            items.add(
                mapOf(
                    "packageName" to pkg,
                    "label" to label,
                    "sensitiveBlocked" to CompanionSafetyGate.isSensitivePackage(pkg),
                ),
            )
        }
        items.sortBy { (it["label"] as? String)?.lowercase().orEmpty() }
        return items.take(limit.coerceIn(1, 200))
    }

    fun launchApp(context: Context, packageName: String, confirmed: Boolean): Map<String, Any?> {
        val pkg = packageName.trim()
        if (pkg.isEmpty()) {
            return mapOf("ok" to false, "code" to "INVALID_ARGUMENTS", "message" to "packageName is required")
        }
        val decision = CompanionSafetyGate.evaluate(
            action = "launch_app",
            targetPackage = pkg,
            targetText = pkg,
            explicitlyConfirmed = confirmed,
        )
        if (decision.verdict != GateVerdict.ALLOWED) {
            return mapOf(
                "ok" to false,
                "code" to decision.code,
                "message" to decision.reason,
                "gate" to decision.toMap(),
            )
        }
        val launchIntent = context.packageManager.getLaunchIntentForPackage(pkg)
            ?: return mapOf(
                "ok" to false,
                "code" to "APP_NOT_LAUNCHABLE",
                "message" to "No launcher activity found for `$pkg`",
            )
        launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(launchIntent)
            mapOf("ok" to true, "code" to "OK", "packageName" to pkg)
        } catch (e: Exception) {
            mapOf("ok" to false, "code" to "LAUNCH_FAILED", "message" to (e.message ?: "Failed starting app"))
        }
    }

    fun openDeepLink(context: Context, rawUri: String, confirmed: Boolean): Map<String, Any?> {
        val trimmed = rawUri.trim()
        val parsed = runCatching { Uri.parse(trimmed) }.getOrNull()
        val scheme = parsed?.scheme?.lowercase().orEmpty()
        if (parsed == null || scheme !in allowedDeepLinkSchemes) {
            return mapOf(
                "ok" to false,
                "code" to "DISALLOWED_URI_SCHEME",
                "message" to "Allowed URI schemes: ${allowedDeepLinkSchemes.joinToString(", ")}",
            )
        }
        val decision = CompanionSafetyGate.evaluate(
            action = "open_deeplink",
            targetPackage = null,
            targetText = trimmed,
            explicitlyConfirmed = confirmed,
        )
        if (decision.verdict != GateVerdict.ALLOWED) {
            return mapOf(
                "ok" to false,
                "code" to decision.code,
                "message" to decision.reason,
                "gate" to decision.toMap(),
            )
        }
        val intent = Intent(Intent.ACTION_VIEW, parsed).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        return try {
            context.startActivity(intent)
            mapOf("ok" to true, "code" to "OK", "uri" to trimmed)
        } catch (e: Exception) {
            mapOf("ok" to false, "code" to "OPEN_URI_FAILED", "message" to (e.message ?: "No handler for URI"))
        }
    }

    fun readClipboard(context: Context): Map<String, Any?> {
        val cm = context.getSystemService(ClipboardManager::class.java)
            ?: return mapOf("ok" to false, "code" to "CLIPBOARD_UNAVAILABLE", "message" to "Clipboard service unavailable")
        val clip = cm.primaryClip
        val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
        return mapOf(
            "ok" to true,
            "hasText" to !text.isNullOrEmpty(),
            "text" to (text ?: ""),
            "note" to "Android 10+ restricts background clipboard reads; text is only available while MapleOS is focused.",
        )
    }

    fun writeClipboard(context: Context, text: String, confirmed: Boolean): Map<String, Any?> {
        val decision = CompanionSafetyGate.evaluate(
            action = "write_clipboard",
            targetPackage = context.packageName,
            targetText = text.take(80),
            explicitlyConfirmed = confirmed,
        )
        if (decision.verdict != GateVerdict.ALLOWED) {
            return mapOf(
                "ok" to false,
                "code" to decision.code,
                "message" to decision.reason,
                "gate" to decision.toMap(),
            )
        }
        val cm = context.getSystemService(ClipboardManager::class.java)
            ?: return mapOf("ok" to false, "code" to "CLIPBOARD_UNAVAILABLE", "message" to "Clipboard service unavailable")
        cm.setPrimaryClip(ClipData.newPlainText("MapleOS", text))
        return mapOf("ok" to true, "code" to "OK", "length" to text.length)
    }

    fun openSystemSetting(context: Context, target: String): Boolean {
        val intent = when (target.lowercase()) {
            "accessibility" -> Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)
            "notifications" -> Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
            "overlay" -> Intent(
                Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                Uri.parse("package:${context.packageName}"),
            )
            "battery" -> Intent(
                Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                Uri.parse("package:${context.packageName}"),
            )
            else -> return false
        }.apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        return runCatching {
            context.startActivity(intent)
            true
        }.getOrDefault(false)
    }
}
