package top.hongmaple.magpiedeck

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.RemoteInput
import top.hongmaple.magpiedeck.wearable.WearableCore
import top.hongmaple.magpiedeck.wearable.WearableQuickAction

class QuickReplyReceiver : BroadcastReceiver() {
    companion object {
        const val ACTION_QUICK_REPLY = "top.hongmaple.magpiedeck.ACTION_QUICK_REPLY"
        const val ACTION_DENY = "top.hongmaple.magpiedeck.ACTION_DENY"
        const val ACTION_ALLOW_ONCE = "top.hongmaple.magpiedeck.ACTION_ALLOW_ONCE"

        @Volatile
        var onReplyDispatched: ((String, Long, String) -> Unit)? = null
    }

    override fun onReceive(context: Context, intent: Intent) {
        val askId = intent.getStringExtra(WearableNotificationBridge.EXTRA_ASK_ID) ?: return
        val fenceToken = intent.getLongExtra(WearableNotificationBridge.EXTRA_FENCE_TOKEN, 0L)
        val riskRank = intent.getIntExtra(WearableNotificationBridge.EXTRA_RISK_RANK, 3)

        val replyText = when (intent.action) {
            ACTION_DENY -> "deny"
            ACTION_ALLOW_ONCE -> "allow-once"
            ACTION_QUICK_REPLY -> RemoteInput.getResultsFromIntent(intent)
                ?.getCharSequence(WearableNotificationBridge.KEY_QUICK_REPLY)
                ?.toString()
                ?: ""
            else -> ""
        }

        val action = WearableCore.classifyQuickReply(replyText, riskRank)
        if (action == WearableQuickAction.ALLOW_ONCE || action == WearableQuickAction.DENY) {
            val wireReply = if (action == WearableQuickAction.DENY) "deny" else "allow-once"
            onReplyDispatched?.invoke(askId, fenceToken, wireReply)
        }
        NotificationManagerCompat.from(context).cancel(askId.hashCode())
    }
}
