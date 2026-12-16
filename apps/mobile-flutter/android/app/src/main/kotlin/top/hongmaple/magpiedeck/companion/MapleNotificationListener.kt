package top.hongmaple.magpiedeck.companion

import android.app.Notification
import android.content.Context
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import java.util.ArrayDeque
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Clean-room opt-in Android NotificationListenerService.
 *
 * Captures notification metadata ONLY when the user explicitly grants Notification Access
 * AND turns on capture in MapleOS Companion. Sensitive banking/auth packages are always skipped
 * and verification codes are redacted via [CompanionSafetyGate.redactNotificationText].
 */
class MapleNotificationListener : NotificationListenerService() {
    companion object {
        private const val MAX_ITEMS = 40

        private val captureEnabled = AtomicBoolean(false)
        private val lock = Any()
        private val allowedPackages = LinkedHashSet<String>()
        private val inbox = ArrayDeque<Map<String, Any?>>(MAX_ITEMS)

        @Volatile
        private var connected = false

        fun isConnected(): Boolean = connected

        fun isEnabledInSettings(context: Context): Boolean {
            val flat = Settings.Secure.getString(
                context.contentResolver,
                "enabled_notification_listeners",
            ).orEmpty()
            return flat.contains(context.packageName, ignoreCase = true)
        }

        fun isCaptureEnabled(): Boolean = captureEnabled.get()

        fun setCaptureEnabled(enabled: Boolean) {
            captureEnabled.set(enabled)
        }

        fun setAllowedPackages(packages: List<String>) {
            synchronized(lock) {
                allowedPackages.clear()
                packages.map { it.trim() }.filter { it.isNotEmpty() }.forEach { allowedPackages.add(it) }
            }
        }

        fun listRecent(limit: Int = 20): List<Map<String, Any?>> {
            val clamped = limit.coerceIn(1, MAX_ITEMS)
            synchronized(lock) {
                return inbox.take(clamped).toList()
            }
        }

        fun clearRecent() {
            synchronized(lock) {
                inbox.clear()
            }
        }
    }

    override fun onListenerConnected() {
        super.onListenerConnected()
        connected = true
    }

    override fun onListenerDisconnected() {
        connected = false
        super.onListenerDisconnected()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        if (sbn == null || !captureEnabled.get()) return
        val pkg = sbn.packageName ?: return
        if (pkg == packageName || CompanionSafetyGate.isSensitivePackage(pkg)) return

        synchronized(lock) {
            if (allowedPackages.isNotEmpty() && !allowedPackages.contains(pkg)) {
                return
            }
        }

        val extras = sbn.notification?.extras ?: return
        val title = CompanionSafetyGate.redactNotificationText(
            extras.getCharSequence(Notification.EXTRA_TITLE)?.toString(),
        )
        val text = CompanionSafetyGate.redactNotificationText(
            extras.getCharSequence(Notification.EXTRA_TEXT)?.toString(),
        )
        if (title.isEmpty() && text.isEmpty()) return

        val record = mapOf<String, Any?>(
            "id" to "${sbn.key}:${sbn.postTime}",
            "packageName" to pkg,
            "title" to title.take(120),
            "text" to text.take(240),
            "postedAt" to sbn.postTime,
        )
        synchronized(lock) {
            inbox.addFirst(record)
            while (inbox.size > MAX_ITEMS) {
                inbox.removeLast()
            }
        }
    }
}
