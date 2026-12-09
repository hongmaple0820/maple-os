package top.hongmaple.magpiedeck

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import top.hongmaple.magpiedeck.wearable.WearableCore

/**
 * Tier-1A high-signal mirroring + Tier-1B MessagingStyle RemoteInput bridge for all wrist wearables.
 */
object WearableNotificationBridge {
    const val CHANNEL_ID = "magpie_deck_approvals"
    const val KEY_QUICK_REPLY = "key_magpie_quick_reply"
    const val EXTRA_ASK_ID = "extra_ask_id"
    const val EXTRA_FENCE_TOKEN = "extra_fence_token"
    const val EXTRA_RISK_RANK = "extra_risk_rank"

    fun ensureChannel(context: Context) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val mgr = context.getSystemService(NotificationManager::class.java)
            mgr?.createNotificationChannel(
                NotificationChannel(
                    CHANNEL_ID,
                    "Agent Approvals & Alerts",
                    NotificationManager.IMPORTANCE_HIGH
                )
            )
        }
    }

    fun postApprovalNotification(
        context: Context,
        askId: String,
        fenceToken: Long,
        hostLabel: String,
        toolName: String,
        summary: String,
        riskRank: Int,
    ) {
        ensureChannel(context)
        val spec = WearableCore.buildTier1Spec(askId, fenceToken, hostLabel, toolName, summary, riskRank)
        val reqCodeBase = (askId.hashCode() and 0x7FFF) shl 2

        val replyIntent = Intent(context, QuickReplyReceiver::class.java).apply {
            action = QuickReplyReceiver.ACTION_QUICK_REPLY
            putExtra(EXTRA_ASK_ID, askId)
            putExtra(EXTRA_FENCE_TOKEN, fenceToken)
            putExtra(EXTRA_RISK_RANK, riskRank)
        }
        val replyPending = PendingIntent.getBroadcast(
            context,
            reqCodeBase + 1,
            replyIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
        )

        val remoteInput = RemoteInput.Builder(KEY_QUICK_REPLY)
            .setLabel("回复批准/拒绝")
            .setChoices(spec.quickReplies.toTypedArray())
            .build()

        val replyAction = NotificationCompat.Action.Builder(
            android.R.drawable.ic_menu_send,
            if (spec.highRiskBlocked) "仅可拒绝" else "快捷处置",
            replyPending
        ).addRemoteInput(remoteInput).build()

        val denyIntent = Intent(context, QuickReplyReceiver::class.java).apply {
            action = QuickReplyReceiver.ACTION_DENY
            putExtra(EXTRA_ASK_ID, askId)
            putExtra(EXTRA_FENCE_TOKEN, fenceToken)
            putExtra(EXTRA_RISK_RANK, riskRank)
        }
        val denyPending = PendingIntent.getBroadcast(
            context,
            reqCodeBase + 2,
            denyIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val sender = Person.Builder().setName(spec.title).build()
        val msgStyle = NotificationCompat.MessagingStyle(sender)
            .setConversationTitle(spec.title)
            .addMessage(spec.body, System.currentTimeMillis(), sender)

        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_warning)
            .setStyle(msgStyle)
            .setContentTitle(spec.title)
            .setContentText(spec.body)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .addAction(replyAction)
            .addAction(android.R.drawable.ic_delete, "拒绝", denyPending)

        if (spec.showApproveAction) {
            val allowIntent = Intent(context, QuickReplyReceiver::class.java).apply {
                action = QuickReplyReceiver.ACTION_ALLOW_ONCE
                putExtra(EXTRA_ASK_ID, askId)
                putExtra(EXTRA_FENCE_TOKEN, fenceToken)
                putExtra(EXTRA_RISK_RANK, riskRank)
            }
            val allowPending = PendingIntent.getBroadcast(
                context,
                reqCodeBase + 3,
                allowIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            builder.addAction(android.R.drawable.ic_input_add, "批准", allowPending)
        }

        NotificationManagerCompat.from(context).notify(askId.hashCode(), builder.build())
    }
}
