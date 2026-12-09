package top.hongmaple.magpiedeck

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.provider.Settings
import androidx.core.content.ContextCompat
import io.flutter.embedding.android.FlutterFragmentActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import top.hongmaple.magpiedeck.wearable.WearableCore

class MainActivity : FlutterFragmentActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)

        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "magpie.deck/keepalive")
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "setKeepAlive" -> {
                        val enabled = call.argument<Boolean>("enabled") ?: false
                        val svcIntent = Intent(this, MagpieKeepAliveService::class.java)
                        if (enabled) {
                            ContextCompat.startForegroundService(this, svcIntent)
                        } else {
                            stopService(svcIntent)
                        }
                        result.success(true)
                    }
                    "requestBatteryExemption" -> {
                        val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                            data = Uri.parse("package:$packageName")
                        }
                        startActivity(intent)
                        result.success(true)
                    }
                    else -> result.notImplemented()
                }
            }

        val wearChannel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "magpie.deck/wearable")
        QuickReplyReceiver.onReplyDispatched = { askId, fenceToken, replyText ->
            runOnUiThread {
                wearChannel.invokeMethod(
                    "onQuickReply",
                    mapOf("askId" to askId, "fenceToken" to fenceToken, "replyText" to replyText)
                )
            }
        }

        wearChannel.setMethodCallHandler { call, result ->
            when (call.method) {
                "postTier1Ask" -> {
                    WearableNotificationBridge.postApprovalNotification(
                        context = this,
                        askId = call.argument<String>("askId") ?: "",
                        fenceToken = (call.argument<Number>("fenceToken") ?: 0).toLong(),
                        hostLabel = call.argument<String>("hostLabel") ?: "PC",
                        toolName = call.argument<String>("toolName") ?: "Tool",
                        summary = call.argument<String>("summary") ?: "",
                        riskRank = (call.argument<Number>("riskLevel") ?: 3).toInt(),
                    )
                    result.success(true)
                }
                "playHaptic" -> {
                    val waveform = call.argument<String>("waveform") ?: "task-completed"
                    val timings = WearableCore.phoneWaveformTimings(waveform)
                    val vibrator = getSystemService(Vibrator::class.java)
                    if (vibrator != null && vibrator.hasVibrator()) {
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                            vibrator.vibrate(VibrationEffect.createWaveform(timings, -1))
                        }
                    }
                    result.success(true)
                }
                "capabilities" -> result.success(
                    mapOf(
                        "tier1a" to true,
                        "tier1b" to true,
                        "tier2Vela" to (VelaInterconnectBridge.isVendorHostInstalled(this) && VelaInterconnectBridge.isVendorSdkLinked()),
                        "tier2VelaSdkLinked" to VelaInterconnectBridge.isVendorSdkLinked(),
                        "tier2Huawei" to (WearEngineBridge.isWearEngineAvailable(this) && WearEngineBridge.isVendorSdkLinked()),
                        "tier2HuaweiSdkLinked" to WearEngineBridge.isVendorSdkLinked(),
                    )
                )
                else -> result.notImplemented()
            }
        }

        val velaChannel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "magpie.deck/vela")
        VelaInterconnectBridge.onWatchAction = { payload ->
            runOnUiThread {
                velaChannel.invokeMethod("onWatchAction", payload)
            }
        }
        velaChannel.setMethodCallHandler { call, result ->
            when (call.method) {
                "sendFrame" -> {
                    val frame = call.argument<String>("frameJson") ?: ""
                    result.success(VelaInterconnectBridge.sendCompactFrame(this, frame))
                }
                "isAvailable" -> result.success(
                    VelaInterconnectBridge.isVendorHostInstalled(this) && VelaInterconnectBridge.isVendorSdkLinked()
                )
                else -> result.notImplemented()
            }
        }

        val huaweiChannel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "magpie.deck/huawei")
        WearEngineBridge.onWatchAction = { payload ->
            runOnUiThread {
                huaweiChannel.invokeMethod("onWatchAction", payload)
            }
        }
        huaweiChannel.setMethodCallHandler { call, result ->
            when (call.method) {
                "sendFrame" -> {
                    val frame = call.argument<String>("frameJson") ?: ""
                    result.success(WearEngineBridge.pushCompactFrame(this, frame))
                }
                "isAvailable" -> result.success(
                    WearEngineBridge.isWearEngineAvailable(this) && WearEngineBridge.isVendorSdkLinked()
                )
                else -> result.notImplemented()
            }
        }
    }
}
