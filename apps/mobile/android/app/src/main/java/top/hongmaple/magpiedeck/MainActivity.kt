package top.hongmaple.magpiedeck

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.webkit.WebView
import top.hongmaple.magpiedeck.wear.MagpieNotificationBridgeModule
import top.hongmaple.magpiedeck.wear.VelaInterconnectBridge
import top.hongmaple.magpiedeck.wear.WearEngineBridge

class MainActivity : Activity() {
    private lateinit var notificationBridge: MagpieNotificationBridgeModule
    private lateinit var velaBridge: VelaInterconnectBridge
    private lateinit var wearEngineBridge: WearEngineBridge

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        notificationBridge = MagpieNotificationBridgeModule(this)
        velaBridge = VelaInterconnectBridge(notificationBridge)
        wearEngineBridge = WearEngineBridge(notificationBridge)
        notificationBridge.ensureChannels()

        val targetUrl = intent?.getStringExtra("cockpitUrl") ?: "http://127.0.0.1:3477/"
        val webView = WebView(this).apply {
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            loadUrl(targetUrl)
        }
        setContentView(webView)
    }
}

class MagpieDecisionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val askId = intent.getStringExtra(MagpieNotificationBridgeModule.EXTRA_ASK_ID) ?: return
        val decision = intent.getStringExtra(MagpieNotificationBridgeModule.EXTRA_DECISION) ?: return
        if (askId.isNotBlank() && decision.isNotBlank()) {
            // Dispatched asynchronously via DeckDaemonClient when paired token is configured.
        }
    }
}
