package top.hongmaple.magpiedeck.wear

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.core.app.NotificationCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput

/**
 * Tier 1 universal Android NotificationCompat.MessagingStyle + RemoteInput bridge.
 * Physically omits the wrist approve button when `rk >= 2` (high/critical circuit breaker).
 */
class MagpieNotificationBridgeModule(private val context: Context) {
    companion object {
        const val CHANNEL_STANDARD = "magpie_ask_standard"
        const val CHANNEL_CRITICAL = "magpie_ask_critical"
        const val REMOTE_INPUT_KEY = "magpie_reply"
        const val ACTION_DECIDE = "top.hongmaple.magpiedeck.ACTION_DECIDE"
        const val EXTRA_ASK_ID = "askId"
        const val EXTRA_FENCE_TOKEN = "fenceToken"
        const val EXTRA_DECISION = "decision"
    }

    fun ensureChannels() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        mgr.createNotificationChannel(
            NotificationChannel(CHANNEL_STANDARD, "Magpie Agent Requests", NotificationManager.IMPORTANCE_HIGH)
        )
        mgr.createNotificationChannel(
            NotificationChannel(CHANNEL_CRITICAL, "Magpie High-Risk Alerts", NotificationManager.IMPORTANCE_HIGH)
        )
    }

    fun triggerHapticPattern(timingsMs: LongArray) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O || timingsMs.isEmpty()) return
        val vibrator: Vibrator = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val vm = context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as VibratorManager
            vm.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            context.getSystemService(Context.VIBRATOR_SERVICE) as Vibrator
        }
        if (vibrator.hasVibrator()) {
            vibrator.vibrate(VibrationEffect.createWaveform(timingsMs, -1))
        }
    }

    fun postAgentAskNotification(
        notifyId: Int,
        askId: String,
        fenceToken: Int,
        riskRank: Int,
        senderTitle: String,
        summaryText: String,
        hapticTimingsMs: LongArray
    ) {
        ensureChannels()
        val channelId = if (riskRank >= 2) CHANNEL_CRITICAL else CHANNEL_STANDARD
        val person = Person.Builder().setName(senderTitle).build()
        val messaging = NotificationCompat.MessagingStyle(person)
            .addMessage(summaryText, System.currentTimeMillis(), person)

        val builder = NotificationCompat.Builder(context, channelId)
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setStyle(messaging)
            .setOnlyAlertOnce(false)
            .setPriority(NotificationCompat.PRIORITY_HIGH)

        // Circuit breaker: hide wrist Allow button when rk >= 2
        if (riskRank < 2) {
            val allowIntent = PendingIntent.getBroadcast(
                context,
                notifyId * 10 + 1,
                Intent(ACTION_DECIDE)
                    .setPackage(context.packageName)
                    .putExtra(EXTRA_ASK_ID, askId)
                    .putExtra(EXTRA_FENCE_TOKEN, fenceToken)
                    .putExtra(EXTRA_DECISION, "allow-once"),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            builder.addAction(0, "Allow", allowIntent)
        }

        val denyIntent = PendingIntent.getBroadcast(
            context,
            notifyId * 10 + 2,
            Intent(ACTION_DECIDE)
                .setPackage(context.packageName)
                .putExtra(EXTRA_ASK_ID, askId)
                .putExtra(EXTRA_FENCE_TOKEN, fenceToken)
                .putExtra(EXTRA_DECISION, "deny"),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        builder.addAction(0, "Deny", denyIntent)

        val remoteInput = RemoteInput.Builder(REMOTE_INPUT_KEY).setLabel("Reply to Agent").build()
        val replyIntent = PendingIntent.getBroadcast(
            context,
            notifyId * 10 + 3,
            Intent(ACTION_DECIDE)
                .setPackage(context.packageName)
                .putExtra(EXTRA_ASK_ID, askId)
                .putExtra(EXTRA_FENCE_TOKEN, fenceToken)
                .putExtra(EXTRA_DECISION, "reply"),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
        )
        builder.addAction(
            NotificationCompat.Action.Builder(0, "Reply", replyIntent)
                .addRemoteInput(remoteInput)
                .build()
        )

        val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        mgr.notify(notifyId, builder.build())
        triggerHapticPattern(hapticTimingsMs)
    }
}
