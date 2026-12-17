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
import top.hongmaple.magpiedeck.companion.CompanionAppController
import top.hongmaple.magpiedeck.companion.CompanionSafetyGate
import top.hongmaple.magpiedeck.companion.MapleAccessibilityService
import top.hongmaple.magpiedeck.companion.MapleNotificationListener
import top.hongmaple.magpiedeck.companion.MobileHudOverlayService
import top.hongmaple.magpiedeck.wearable.WearableCore

class MainActivity : FlutterFragmentActivity() {
    private var companionChannel: MethodChannel? = null
    private var pendingInitialTab: Int? = null

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        dispatchInitialTabFromIntent(intent)
    }

    private fun dispatchInitialTabFromIntent(intent: Intent?) {
        val tabIdx = intent?.getIntExtra(MobileHudOverlayService.EXTRA_INITIAL_TAB, -1) ?: -1
        if (tabIdx >= 0) {
            pendingInitialTab = tabIdx
            intent?.removeExtra(MobileHudOverlayService.EXTRA_INITIAL_TAB)
            runOnUiThread {
                companionChannel?.invokeMethod(
                    "onOverlayNavigate",
                    mapOf("tabIndex" to tabIdx),
                )
            }
        }
    }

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

        val compChannel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "magpie.deck/companion")
        companionChannel = compChannel
        val launchTab = intent?.getIntExtra(MobileHudOverlayService.EXTRA_INITIAL_TAB, -1) ?: -1
        if (launchTab >= 0) {
            pendingInitialTab = launchTab
            intent?.removeExtra(MobileHudOverlayService.EXTRA_INITIAL_TAB)
        }
        compChannel.setMethodCallHandler { call, result ->
                when (call.method) {
                    "getStatus" -> result.success(
                        mapOf(
                            "platform" to "android",
                            "accessibilityEnabled" to MapleAccessibilityService.isEnabledInSettings(this),
                            "accessibilityConnected" to MapleAccessibilityService.isConnected(),
                            "notificationListenerEnabled" to MapleNotificationListener.isEnabledInSettings(this),
                            "notificationListenerConnected" to MapleNotificationListener.isConnected(),
                            "notificationCaptureEnabled" to MapleNotificationListener.isCaptureEnabled(),
                            "overlayPermissionGranted" to MobileHudOverlayService.canDrawOverlay(this),
                            "hudOverlayRunning" to MobileHudOverlayService.isRunning,
                            "hudOverlayMode" to MobileHudOverlayService.currentMode,
                            "hudOverlaySkin" to MobileHudOverlayService.currentSkin,
                            "hudOverlayMood" to MobileHudOverlayService.currentMood,
                            "hudOverlayAutoEdgeHide" to MobileHudOverlayService.autoEdgeHide,
                            "automationEnabled" to CompanionSafetyGate.isAutomationEnabled(),
                            "emergencyStopActive" to CompanionSafetyGate.isEmergencyStopped(),
                            "foregroundPackage" to MapleAccessibilityService.currentForegroundPackage,
                            "auditCount" to CompanionSafetyGate.auditCount(),
                        )
                    )
                    "consumeInitialTab" -> {
                        val tab = pendingInitialTab
                        pendingInitialTab = null
                        result.success(tab)
                    }
                    "setPolicy" -> {
                        call.argument<Boolean>("automationEnabled")?.let {
                            CompanionSafetyGate.setAutomationEnabled(it)
                        }
                        call.argument<Boolean>("emergencyStopActive")?.let { stop ->
                            if (stop) CompanionSafetyGate.triggerEmergencyStop("Halted from Companion settings")
                            else CompanionSafetyGate.clearEmergencyStop()
                        }
                        call.argument<Boolean>("notificationCaptureEnabled")?.let {
                            MapleNotificationListener.setCaptureEnabled(it)
                        }
                        call.argument<List<String>>("allowedNotificationPackages")?.let {
                            MapleNotificationListener.setAllowedPackages(it)
                        }
                        result.success(true)
                    }
                    "triggerEmergencyStop" -> {
                        val reason = call.argument<String>("reason") ?: "Emergency stop triggered from Flutter UI"
                        CompanionSafetyGate.triggerEmergencyStop(reason)
                        result.success(true)
                    }
                    "openSystemSetting" -> {
                        val target = call.argument<String>("target") ?: ""
                        result.success(CompanionAppController.openSystemSetting(this, target))
                    }
                    "captureUiTree" -> {
                        val maxNodes = (call.argument<Number>("maxNodes") ?: 60).toInt()
                        val maxDepth = (call.argument<Number>("maxDepth") ?: 8).toInt()
                        result.success(MapleAccessibilityService.captureSafeUiTree(maxNodes, maxDepth))
                    }
                    "executeAction" -> {
                        val action = call.argument<String>("action") ?: ""
                        @Suppress("UNCHECKED_CAST")
                        val params = (call.argument<Map<String, Any?>>("params") ?: emptyMap())
                        val confirmed = call.argument<Boolean>("confirmed") ?: false
                        result.success(MapleAccessibilityService.executeControlledAction(action, params, confirmed))
                    }
                    "listInstalledApps" -> {
                        val query = call.argument<String>("query")
                        val limit = (call.argument<Number>("limit") ?: 60).toInt()
                        result.success(CompanionAppController.listLaunchableApps(this, query, limit))
                    }
                    "launchApp" -> {
                        val pkg = call.argument<String>("packageName") ?: ""
                        val confirmed = call.argument<Boolean>("confirmed") ?: false
                        result.success(CompanionAppController.launchApp(this, pkg, confirmed))
                    }
                    "openDeepLink" -> {
                        val uri = call.argument<String>("uri") ?: ""
                        val confirmed = call.argument<Boolean>("confirmed") ?: false
                        result.success(CompanionAppController.openDeepLink(this, uri, confirmed))
                    }
                    "readClipboard" -> result.success(CompanionAppController.readClipboard(this))
                    "writeClipboard" -> {
                        val text = call.argument<String>("text") ?: ""
                        val confirmed = call.argument<Boolean>("confirmed") ?: false
                        result.success(CompanionAppController.writeClipboard(this, text, confirmed))
                    }
                    "getNotifications" -> {
                        val limit = (call.argument<Number>("limit") ?: 20).toInt()
                        result.success(MapleNotificationListener.listRecent(limit))
                    }
                    "clearNotifications" -> {
                        MapleNotificationListener.clearRecent()
                        result.success(true)
                    }
                    "setMobileHudOverlay" -> {
                        val enabled = call.argument<Boolean>("enabled") ?: false
                        val busy = (call.argument<Number>("busy") ?: 0).toInt()
                        val asks = (call.argument<Number>("asks") ?: 0).toInt()
                        val pendingDeviceTasks = (call.argument<Number>("pendingDeviceTasks") ?: 0).toInt()
                        val label = call.argument<String>("label") ?: "MapleOS"
                        val mode = call.argument<String>("mode") ?: MobileHudOverlayService.currentMode
                        val mood = call.argument<String>("mood")
                        val skin = call.argument<String>("skin") ?: MobileHudOverlayService.currentSkin
                        val bubble = call.argument<String>("bubble")
                        val autoEdgeHide = call.argument<Boolean>("autoEdgeHide")
                            ?: MobileHudOverlayService.autoEdgeHide
                        val svcIntent = Intent(this, MobileHudOverlayService::class.java).apply {
                            action = MobileHudOverlayService.ACTION_UPDATE
                            putExtra(MobileHudOverlayService.EXTRA_BUSY, busy)
                            putExtra(MobileHudOverlayService.EXTRA_ASKS, asks)
                            putExtra(MobileHudOverlayService.EXTRA_DEVICE_TASKS, pendingDeviceTasks)
                            putExtra(MobileHudOverlayService.EXTRA_LABEL, label)
                            putExtra(MobileHudOverlayService.EXTRA_MODE, mode)
                            putExtra(MobileHudOverlayService.EXTRA_SKIN, skin)
                            putExtra(MobileHudOverlayService.EXTRA_AUTO_EDGE_HIDE, autoEdgeHide)
                            if (!mood.isNullOrBlank()) {
                                putExtra(MobileHudOverlayService.EXTRA_MOOD, mood)
                            }
                            if (!bubble.isNullOrBlank()) {
                                putExtra(MobileHudOverlayService.EXTRA_BUBBLE, bubble)
                            }
                        }
                        if (enabled) {
                            if (!MobileHudOverlayService.canDrawOverlay(this)) {
                                result.success(mapOf("ok" to false, "code" to "OVERLAY_PERMISSION_MISSING"))
                            } else {
                                startService(svcIntent)
                                result.success(
                                    mapOf(
                                        "ok" to true,
                                        "running" to true,
                                        "mode" to mode,
                                        "skin" to skin,
                                    )
                                )
                            }
                        } else {
                            stopService(svcIntent)
                            result.success(mapOf("ok" to true, "running" to false))
                        }
                    }
                    "getAuditLog" -> {
                        val limit = (call.argument<Number>("limit") ?: 50).toInt()
                        result.success(CompanionSafetyGate.listAuditLog(limit))
                    }
                    else -> result.notImplemented()
                }
            }
    }
}
