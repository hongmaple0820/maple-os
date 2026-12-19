package top.hongmaple.magpiedeck.companion

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Context
import android.graphics.Path
import android.graphics.Rect
import android.os.Bundle
import android.provider.Settings
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo

/**
 * Clean-room Android AccessibilityService for user-authorized non-ADB device inspection & control.
 *
 * Strictly isolates password fields (`isPassword == true`) and gates every mutating operation
 * through [CompanionSafetyGate].
 */
class MapleAccessibilityService : AccessibilityService() {
    companion object {
        @Volatile
        private var activeInstance: MapleAccessibilityService? = null

        @Volatile
        var currentForegroundPackage: String? = null
            private set

        fun isConnected(): Boolean = activeInstance != null

        fun isEnabledInSettings(context: Context): Boolean {
            val enabled = Settings.Secure.getString(
                context.contentResolver,
                Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES,
            ).orEmpty()
            val expected = "${context.packageName}/${MapleAccessibilityService::class.java.name}"
            val shortExpected = "${context.packageName}/.companion.MapleAccessibilityService"
            return enabled.split(':').any { it.equals(expected, ignoreCase = true) || it.equals(shortExpected, ignoreCase = true) }
        }

        fun captureSafeUiTree(maxNodes: Int = 60, maxDepth: Int = 8): Map<String, Any?> {
            val svc = activeInstance ?: return mapOf(
                "ok" to false,
                "code" to "PERMISSION_MISSING",
                "message" to "Enable MapleOS Companion Accessibility Service in Android Settings first.",
            )
            val fgPkg = svc.rootInActiveWindow?.packageName?.toString() ?: currentForegroundPackage
            val decision = CompanionSafetyGate.evaluate(
                action = "capture_ui_tree",
                targetPackage = fgPkg,
                targetText = fgPkg,
                explicitlyConfirmed = true,
            )
            if (decision.verdict != GateVerdict.ALLOWED) {
                return mapOf(
                    "ok" to false,
                    "code" to decision.code,
                    "message" to decision.reason,
                    "gate" to decision.toMap(),
                )
            }
            return svc.collectTreeInternal(maxNodes.coerceIn(1, 200), maxDepth.coerceIn(1, 16))
        }

        fun executeControlledAction(
            action: String,
            params: Map<String, Any?>,
            confirmed: Boolean,
        ): Map<String, Any?> {
            val svc = activeInstance ?: return mapOf(
                "ok" to false,
                "code" to "PERMISSION_MISSING",
                "message" to "Enable MapleOS Companion Accessibility Service in Android Settings first.",
            )
            val fgPkg = svc.rootInActiveWindow?.packageName?.toString() ?: currentForegroundPackage
            val targetText = (params["text"] ?: params["targetText"] ?: params["globalAction"])?.toString()
            val decision = CompanionSafetyGate.evaluate(
                action = action,
                targetPackage = fgPkg,
                targetText = targetText,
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
            return svc.dispatchActionInternal(action, params)
        }
    }

    override fun onServiceConnected() {
        super.onServiceConnected()
        activeInstance = this
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        val pkg = event?.packageName?.toString()
        if (!pkg.isNullOrBlank()) {
            currentForegroundPackage = pkg
        }
    }

    override fun onInterrupt() {
        // No-op: service remains passive unless explicitly invoked.
    }

    override fun onDestroy() {
        if (activeInstance === this) {
            activeInstance = null
        }
        super.onDestroy()
    }

    private fun collectTreeInternal(maxNodes: Int, maxDepth: Int): Map<String, Any?> {
        val root = rootInActiveWindow ?: return mapOf(
            "ok" to false,
            "code" to "NO_ACTIVE_WINDOW",
            "message" to "No active window content available to inspect.",
        )
        val pkg = root.packageName?.toString() ?: currentForegroundPackage ?: "unknown"
        val nodes = ArrayList<Map<String, Any?>>()
        var redactedPasswords = 0

        fun walk(node: AccessibilityNodeInfo?, depth: Int) {
            if (node == null || depth > maxDepth || nodes.size >= maxNodes) return
            if (node.isPassword) {
                redactedPasswords += 1
                nodes.add(
                    mapOf(
                        "index" to nodes.size,
                        "className" to (node.className?.toString() ?: "EditText"),
                        "text" to "[REDACTED_PASSWORD]",
                        "clickable" to node.isClickable,
                        "editable" to node.isEditable,
                        "isPassword" to true,
                    ),
                )
                return
            }

            val text = node.text?.toString()?.trim().orEmpty()
            val desc = node.contentDescription?.toString()?.trim().orEmpty()
            val viewId = node.viewIdResourceName.orEmpty()
            val interesting = text.isNotEmpty() || desc.isNotEmpty() || node.isClickable || node.isEditable
            if (interesting) {
                val rect = Rect()
                node.getBoundsInScreen(rect)
                nodes.add(
                    mapOf(
                        "index" to nodes.size,
                        "className" to (node.className?.toString() ?: "View"),
                        "text" to text.take(160),
                        "contentDescription" to desc.take(160),
                        "viewId" to viewId,
                        "clickable" to node.isClickable,
                        "editable" to node.isEditable,
                        "bounds" to listOf(rect.left, rect.top, rect.right, rect.bottom),
                    ),
                )
            }

            for (i in 0 until node.childCount) {
                if (nodes.size >= maxNodes) break
                walk(node.getChild(i), depth + 1)
            }
        }

        walk(root, 0)
        return mapOf(
            "ok" to true,
            "packageName" to pkg,
            "count" to nodes.size,
            "redactedPasswordFields" to redactedPasswords,
            "nodes" to nodes,
        )
    }

    private fun dispatchActionInternal(action: String, params: Map<String, Any?>): Map<String, Any?> {
        return when (action.lowercase()) {
            "global_action" -> {
                val name = params["globalAction"]?.toString()?.lowercase().orEmpty()
                val code = when (name) {
                    "back" -> GLOBAL_ACTION_BACK
                    "home" -> GLOBAL_ACTION_HOME
                    "recents" -> GLOBAL_ACTION_RECENTS
                    "notifications" -> GLOBAL_ACTION_NOTIFICATIONS
                    else -> return mapOf(
                        "ok" to false,
                        "code" to "INVALID_GLOBAL_ACTION",
                        "message" to "Supported globalAction values: back, home, recents, notifications",
                    )
                }
                val performed = performGlobalAction(code)
                mapOf(
                    "ok" to performed,
                    "code" to if (performed) "OK" else "ACTION_FAILED",
                    "action" to "global_action:$name",
                )
            }
            "click_text" -> {
                val query = params["text"]?.toString()?.trim().orEmpty()
                if (query.isEmpty()) {
                    return mapOf("ok" to false, "code" to "INVALID_ARGUMENTS", "message" to "text is required")
                }
                val root = rootInActiveWindow ?: return mapOf("ok" to false, "code" to "NO_ACTIVE_WINDOW", "message" to "No active window")
                val matches = root.findAccessibilityNodeInfosByText(query)
                val target = matches.firstOrNull { !it.isPassword }
                    ?: return mapOf("ok" to false, "code" to "NODE_NOT_FOUND", "message" to "No matching UI node found for `$query`")
                val clickable = findClickableAncestor(target)
                    ?: return mapOf("ok" to false, "code" to "NODE_NOT_CLICKABLE", "message" to "Matching node `$query` is not clickable")
                val ok = clickable.performAction(AccessibilityNodeInfo.ACTION_CLICK)
                mapOf(
                    "ok" to ok,
                    "code" to if (ok) "OK" else "CLICK_FAILED",
                    "matchedText" to (target.text?.toString() ?: query),
                )
            }
            "input_text" -> {
                val text = params["text"]?.toString().orEmpty()
                val root = rootInActiveWindow ?: return mapOf("ok" to false, "code" to "NO_ACTIVE_WINDOW", "message" to "No active window")
                val target = findEditableNode(root, params["targetText"]?.toString()?.trim())
                    ?: return mapOf("ok" to false, "code" to "EDITABLE_NOT_FOUND", "message" to "No non-password editable field found")
                if (target.isPassword) {
                    return mapOf("ok" to false, "code" to "PASSWORD_FIELD_BLOCKED", "message" to "Refusing automated input into password field")
                }
                val args = Bundle().apply {
                    putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
                }
                val ok = target.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)
                mapOf(
                    "ok" to ok,
                    "code" to if (ok) "OK" else "INPUT_FAILED",
                    "length" to text.length,
                )
            }
            "tap_xy" -> {
                val x = (params["x"] as? Number)?.toFloat()
                val y = (params["y"] as? Number)?.toFloat()
                if (x == null || y == null || x < 0f || y < 0f) {
                    return mapOf("ok" to false, "code" to "INVALID_ARGUMENTS", "message" to "Positive x and y coordinates are required")
                }
                val path = Path().apply { moveTo(x, y) }
                val gesture = GestureDescription.Builder()
                    .addStroke(GestureDescription.StrokeDescription(path, 0L, 60L))
                    .build()
                val dispatched = dispatchGesture(gesture, null, null)
                mapOf(
                    "ok" to dispatched,
                    "code" to if (dispatched) "OK" else "GESTURE_FAILED",
                    "x" to x,
                    "y" to y,
                )
            }
            else -> mapOf(
                "ok" to false,
                "code" to "UNSUPPORTED_ACTION",
                "message" to "Unsupported accessibility action `$action`",
            )
        }
    }

    private fun findClickableAncestor(start: AccessibilityNodeInfo): AccessibilityNodeInfo? {
        var cur: AccessibilityNodeInfo? = start
        var hops = 0
        while (cur != null && hops < 6) {
            if (cur.isClickable) return cur
            cur = cur.parent
            hops += 1
        }
        return null
    }

    private fun findEditableNode(root: AccessibilityNodeInfo, hint: String?): AccessibilityNodeInfo? {
        val focused = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
        if (focused != null && focused.isEditable && !focused.isPassword) {
            if (hint.isNullOrEmpty()) return focused
        }
        val queue = ArrayDeque<AccessibilityNodeInfo>()
        queue.add(root)
        var visited = 0
        while (queue.isNotEmpty() && visited < 160) {
            val node = queue.removeFirst()
            visited += 1
            if (node.isEditable && !node.isPassword) {
                if (hint.isNullOrEmpty()) return node
                val combined = "${node.text?.toString().orEmpty()} ${node.contentDescription?.toString().orEmpty()} ${node.hintText?.toString().orEmpty()}"
                if (combined.contains(hint, ignoreCase = true)) {
                    return node
                }
            }
            for (i in 0 until node.childCount) {
                node.getChild(i)?.let { queue.add(it) }
            }
        }
        return null
    }
}
