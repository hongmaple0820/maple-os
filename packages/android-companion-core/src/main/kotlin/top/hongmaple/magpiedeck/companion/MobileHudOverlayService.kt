package top.hongmaple.magpiedeck.companion

import android.animation.ValueAnimator
import android.app.Service
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.provider.Settings
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.view.animation.DecelerateInterpolator
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.abs

/**
 * Clean-room Android floating Mobile HUD & Pet Mascot overlay service.
 *
 * Reuses a single `TYPE_APPLICATION_OVERLAY` window (requires explicit `SYSTEM_ALERT_WINDOW` grant)
 * and supports two switchable forms:
 * 1. `pet` (default): Native Canvas "小鹊 · Pip" mascot with reactive mood halo, badge, auto-fading
 *    speech bubble, double-tap affection burst, edge-snapping drag, idle half-hide, and expandable
 *    quick action bar (Approvals/Companion jump, mode toggle, one-tap Emergency STOP).
 * 2. `pill`: Compact glass HUD status capsule with live count, warning badge, mode toggle, and STOP.
 */
class MobileHudOverlayService : Service() {
    companion object {
        const val ACTION_UPDATE = "top.hongmaple.magpiedeck.ACTION_UPDATE_MOBILE_HUD"
        const val EXTRA_BUSY = "busy"
        const val EXTRA_ASKS = "asks"
        const val EXTRA_DEVICE_TASKS = "pending_device_tasks"
        const val EXTRA_LABEL = "label"
        const val EXTRA_MODE = "mode"
        const val EXTRA_MOOD = "mood"
        const val EXTRA_SKIN = "skin"
        const val EXTRA_BUBBLE = "bubble"
        const val EXTRA_AUTO_EDGE_HIDE = "auto_edge_hide"
        const val EXTRA_INITIAL_TAB = "initial_tab"
        const val EXTRA_URGENT_ASK_ID = "urgent_ask_id"

        const val TAB_COCKPIT = 0
        const val TAB_APPROVALS = 1
        const val TAB_COMPANION = 3

        private const val IDLE_DIM_DELAY_MS = 15_000L
        private const val BUBBLE_HIDE_DELAY_MS = 4_500L
        private const val DRAWER_AUTO_COLLAPSE_MS = 6_000L
        private const val DOUBLE_TAP_WINDOW_MS = 280L
        private const val LONG_PRESS_DELAY_MS = 520L

        @Volatile
        var isRunning: Boolean = false
            private set

        @Volatile
        var currentMode: String = "pet"
            private set

        @Volatile
        var currentSkin: String = "cyber"
            private set

        @Volatile
        var currentMood: String = "idle"
            private set

        @Volatile
        var autoEdgeHide: Boolean = true
            private set

        fun canDrawOverlay(context: Context): Boolean = Settings.canDrawOverlays(context)
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private var windowManager: WindowManager? = null
    private var rootView: LinearLayout? = null
    private var bubbleView: TextView? = null
    private var petRow: LinearLayout? = null
    private var petMascotView: MobilePetMascotView? = null
    private var petDrawer: LinearLayout? = null
    private var petDrawerStatus: TextView? = null
    private var petJumpBtn: TextView? = null
    private var pillRow: LinearLayout? = null
    private var pillStatusLabel: TextView? = null
    private var pillBadgeLabel: TextView? = null
    private var layoutParams: WindowManager.LayoutParams? = null
    private var snapAnimator: ValueAnimator? = null

    private var busyCount: Int = 0
    private var askCount: Int = 0
    private var deviceTaskCount: Int = 0
    private var hostLabel: String = "MapleOS"
    private var drawerExpanded: Boolean = false
    private var isIdleDimmed: Boolean = false
    private var dockedRight: Boolean = false
    private var lastTapUpAtMs: Long = 0L

    private val hideBubbleRunnable = Runnable {
        bubbleView?.visibility = View.GONE
    }

    private val collapseDrawerRunnable = Runnable {
        if (drawerExpanded) {
            setDrawerExpanded(false)
            scheduleIdleDimIfEligible()
        }
    }

    private val idleDimRunnable = Runnable {
        if (!autoEdgeHide || drawerExpanded || askCount > 0 || deviceTaskCount > 0) {
            return@Runnable
        }
        applyIdleDim(true)
    }

    override fun onCreate() {
        super.onCreate()
        if (!Settings.canDrawOverlays(this)) {
            stopSelf()
            return
        }
        windowManager = getSystemService(WindowManager::class.java)
        attachOverlay()
        isRunning = rootView != null
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!Settings.canDrawOverlays(this)) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (intent != null) {
            busyCount = intent.getIntExtra(EXTRA_BUSY, busyCount)
            askCount = intent.getIntExtra(EXTRA_ASKS, askCount)
            deviceTaskCount = intent.getIntExtra(EXTRA_DEVICE_TASKS, deviceTaskCount)
            intent.getStringExtra(EXTRA_LABEL)?.takeIf { it.isNotBlank() }?.let { hostLabel = it }
            intent.getStringExtra(EXTRA_MODE)?.let { mode ->
                currentMode = if (mode.equals("pill", ignoreCase = true)) "pill" else "pet"
            }
            intent.getStringExtra(EXTRA_SKIN)?.takeIf { it.isNotBlank() }?.let {
                currentSkin = it.lowercase()
            }
            if (intent.hasExtra(EXTRA_AUTO_EDGE_HIDE)) {
                autoEdgeHide = intent.getBooleanExtra(EXTRA_AUTO_EDGE_HIDE, true)
            }
            val explicitMood = intent.getStringExtra(EXTRA_MOOD)?.takeIf { it.isNotBlank() }
            currentMood = computeEffectiveMood(explicitMood)

            val bubble = intent.getStringExtra(EXTRA_BUBBLE)?.trim().orEmpty()
            if (bubble.isNotEmpty()) {
                showBubble(bubble)
            }
        } else {
            currentMood = computeEffectiveMood(null)
        }

        renderState()
        if (askCount > 0 || deviceTaskCount > 0 || CompanionSafetyGate.isEmergencyStopped()) {
            applyIdleDim(false)
        } else {
            scheduleIdleDimIfEligible()
        }
        return START_STICKY
    }

    override fun onDestroy() {
        isRunning = false
        mainHandler.removeCallbacksAndMessages(null)
        snapAnimator?.cancel()
        snapAnimator = null
        rootView?.let { v ->
            runCatching { windowManager?.removeView(v) }
        }
        rootView = null
        bubbleView = null
        petRow = null
        petMascotView = null
        petDrawer = null
        petDrawerStatus = null
        petJumpBtn = null
        pillRow = null
        pillStatusLabel = null
        pillBadgeLabel = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun dp(value: Int): Int = TypedValue.applyDimension(
        TypedValue.COMPLEX_UNIT_DIP,
        value.toFloat(),
        resources.displayMetrics,
    ).toInt()

    private fun computeEffectiveMood(explicit: String?): String {
        if (CompanionSafetyGate.isEmergencyStopped()) return "halted"
        if (deviceTaskCount > 0) return "alert"
        if (askCount > 0) return "waiting"
        if (!explicit.isNullOrBlank()) return explicit.lowercase()
        if (busyCount > 0) return "working"
        return "idle"
    }

    private fun resolveTargetTab(): Int = when {
        deviceTaskCount > 0 -> TAB_COMPANION
        askCount > 0 -> TAB_APPROVALS
        else -> TAB_COCKPIT
    }

    private fun openMainApp(tabIndex: Int = resolveTargetTab(), urgentAskId: String? = null) {
        val openApp = packageManager.getLaunchIntentForPackage(packageName)?.apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            putExtra(EXTRA_INITIAL_TAB, tabIndex)
            if (!urgentAskId.isNullOrBlank()) {
                putExtra(EXTRA_URGENT_ASK_ID, urgentAskId)
            }
        } ?: return
        runCatching { startActivity(openApp) }
    }

    private fun makeChipButton(
        text: String,
        textColorHex: String,
        bgColor: Int,
        strokeColor: Int,
        onClick: () -> Unit,
    ): TextView {
        val bg = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(12).toFloat()
            setColor(bgColor)
            setStroke(dp(1), strokeColor)
        }
        return TextView(this).apply {
            this.text = text
            setTextColor(Color.parseColor(textColorHex))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 10.5f)
            background = bg
            setPadding(dp(8), dp(4), dp(8), dp(4))
            setOnClickListener { onClick() }
        }
    }

    private fun attachOverlay() {
        val wm = windowManager ?: return

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.START
        }

        // 1. Auto-fading speech bubble above mascot/pill
        val bubbleBg = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(14).toFloat()
            setColor(Color.argb(236, 17, 20, 28))
            setStroke(dp(1), Color.argb(110, 52, 211, 153))
        }
        val bubbleTv = TextView(this).apply {
            background = bubbleBg
            setTextColor(Color.parseColor("#F4F4F7"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
            setPadding(dp(10), dp(5), dp(10), dp(5))
            maxWidth = dp(210)
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            visibility = View.GONE
            elevation = dp(5).toFloat()
        }
        val bubbleLp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
        ).apply {
            bottomMargin = dp(5)
        }
        root.addView(bubbleTv, bubbleLp)

        // 2. Pet mascot mode row: [MobilePetMascotView] + [Expandable Quick Action Drawer]
        val petContainer = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val mascot = MobilePetMascotView(this)
        petContainer.addView(mascot)

        val drawerBg = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(18).toFloat()
            setColor(Color.argb(236, 20, 22, 28))
            setStroke(dp(1), Color.argb(95, 255, 255, 255))
        }
        val drawer = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = drawerBg
            setPadding(dp(10), dp(6), dp(8), dp(6))
            elevation = dp(6).toFloat()
            visibility = View.GONE
        }
        val drawerLp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
        ).apply {
            marginStart = dp(6)
        }

        val drawerStatusTv = TextView(this).apply {
            setTextColor(Color.parseColor("#F4F4F7"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            setPadding(0, 0, dp(8), 0)
            text = "MapleOS"
        }

        val jumpBtn = makeChipButton(
            text = "打开",
            textColorHex = "#E2E8F0",
            bgColor = Color.argb(65, 59, 130, 246),
            strokeColor = Color.argb(140, 96, 165, 250),
        ) {
            setDrawerExpanded(false)
            openMainApp()
        }

        val modeSwitchBtn = makeChipButton(
            text = "胶囊",
            textColorHex = "#CBD5E1",
            bgColor = Color.argb(55, 148, 163, 184),
            strokeColor = Color.argb(110, 148, 163, 184),
        ) {
            currentMode = "pill"
            setDrawerExpanded(false)
            renderState()
            scheduleIdleDimIfEligible()
        }

        val petStopBtn = makeChipButton(
            text = "STOP",
            textColorHex = "#FCA5A5",
            bgColor = Color.argb(55, 248, 113, 113),
            strokeColor = Color.argb(150, 248, 113, 113),
        ) {
            CompanionSafetyGate.triggerEmergencyStop("Emergency stop tapped on Mobile Pet HUD")
            currentMood = "halted"
            setDrawerExpanded(false)
            showBubble("已急停锁定：本机自动化已切断")
            renderState()
        }

        val chipLp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
        ).apply {
            marginStart = dp(5)
        }
        drawer.addView(drawerStatusTv)
        drawer.addView(jumpBtn)
        drawer.addView(modeSwitchBtn, chipLp)
        drawer.addView(petStopBtn, chipLp)
        petContainer.addView(drawer, drawerLp)

        // 3. Compact Pill mode row
        val pillBg = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(20).toFloat()
            setColor(Color.argb(232, 20, 22, 28))
            setStroke(dp(1), Color.argb(90, 255, 255, 255))
        }
        val pillContainer = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = pillBg
            setPadding(dp(12), dp(7), dp(8), dp(7))
            elevation = dp(6).toFloat()
            visibility = View.GONE
        }
        val statusTv = TextView(this).apply {
            setTextColor(Color.parseColor("#F4F4F7"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            text = "MapleOS · Ready"
        }
        val badgeTv = TextView(this).apply {
            setTextColor(Color.parseColor("#F59E0B"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            setPadding(dp(8), 0, dp(6), 0)
            visibility = View.GONE
        }
        val toPetBtn = makeChipButton(
            text = "桌宠",
            textColorHex = "#A7F3D0",
            bgColor = Color.argb(50, 16, 185, 129),
            strokeColor = Color.argb(130, 52, 211, 153),
        ) {
            currentMode = "pet"
            renderState()
            scheduleIdleDimIfEligible()
        }
        val pillStopBtn = makeChipButton(
            text = "STOP",
            textColorHex = "#FCA5A5",
            bgColor = Color.argb(55, 248, 113, 113),
            strokeColor = Color.argb(140, 248, 113, 113),
        ) {
            CompanionSafetyGate.triggerEmergencyStop("Emergency stop tapped on Mobile HUD")
            currentMood = "halted"
            renderState()
        }
        pillContainer.addView(statusTv)
        pillContainer.addView(badgeTv)
        pillContainer.addView(toPetBtn, chipLp)
        pillContainer.addView(pillStopBtn, chipLp)

        root.addView(petContainer)
        root.addView(pillContainer)

        val windowType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
        } else {
            @Suppress("DEPRECATION")
            WindowManager.LayoutParams.TYPE_PHONE
        }

        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            windowType,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = dp(10)
            y = dp(108)
        }

        bindDragAndGestureListener(mascot, root, params, isPetMascot = true)
        bindDragAndGestureListener(pillContainer, root, params, isPetMascot = false)

        runCatching {
            wm.addView(root, params)
            rootView = root
            bubbleView = bubbleTv
            petRow = petContainer
            petMascotView = mascot
            petDrawer = drawer
            petDrawerStatus = drawerStatusTv
            petJumpBtn = jumpBtn
            pillRow = pillContainer
            pillStatusLabel = statusTv
            pillBadgeLabel = badgeTv
            layoutParams = params
            renderState()
            scheduleIdleDimIfEligible()
        }
    }

    private fun bindDragAndGestureListener(
        target: View,
        overlayRoot: View,
        params: WindowManager.LayoutParams,
        isPetMascot: Boolean,
    ) {
        var initialX = 0
        var initialY = 0
        var touchX = 0f
        var touchY = 0f
        var dragged = false
        var longPressed = false

        val longPressRunnable = Runnable {
            if (!dragged) {
                longPressed = true
                playGentleHaptic()
                openMainApp()
            }
        }

        target.setOnTouchListener { _, event ->
            val wm = windowManager ?: return@setOnTouchListener false
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    snapAnimator?.cancel()
                    applyIdleDim(false)
                    initialX = params.x
                    initialY = params.y
                    touchX = event.rawX
                    touchY = event.rawY
                    dragged = false
                    longPressed = false
                    mainHandler.postDelayed(longPressRunnable, LONG_PRESS_DELAY_MS)
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = (event.rawX - touchX).toInt()
                    val dy = (event.rawY - touchY).toInt()
                    if (abs(dx) > 8 || abs(dy) > 8) {
                        if (!dragged) {
                            dragged = true
                            mainHandler.removeCallbacks(longPressRunnable)
                        }
                        val maxY = (resources.displayMetrics.heightPixels - overlayRoot.height - dp(24))
                            .coerceAtLeast(dp(48))
                        params.x = initialX + dx
                        params.y = (initialY + dy).coerceIn(dp(24), maxY)
                        runCatching { wm.updateViewLayout(overlayRoot, params) }
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    mainHandler.removeCallbacks(longPressRunnable)
                    if (dragged) {
                        snapToNearestEdge(overlayRoot, params)
                    } else if (!longPressed) {
                        val now = System.currentTimeMillis()
                        if (isPetMascot && now - lastTapUpAtMs <= DOUBLE_TAP_WINDOW_MS) {
                            lastTapUpAtMs = 0L
                            petMascotView?.triggerHeartBurst()
                            playGentleHaptic()
                            showBubble("小鹊收到摸摸 ♥")
                        } else {
                            lastTapUpAtMs = now
                            if (isPetMascot) {
                                setDrawerExpanded(!drawerExpanded)
                            } else {
                                openMainApp()
                            }
                        }
                    }
                    scheduleIdleDimIfEligible()
                    true
                }
                MotionEvent.ACTION_CANCEL -> {
                    mainHandler.removeCallbacks(longPressRunnable)
                    scheduleIdleDimIfEligible()
                    true
                }
                else -> false
            }
        }
    }

    private fun snapToNearestEdge(overlayRoot: View, params: WindowManager.LayoutParams) {
        val wm = windowManager ?: return
        val screenW = resources.displayMetrics.widthPixels
        val viewW = overlayRoot.width.takeIf { it > 0 } ?: dp(64)
        val margin = dp(8)
        val centerX = params.x + viewW / 2
        dockedRight = centerX > screenW / 2
        val targetX = if (dockedRight) {
            (screenW - viewW - margin).coerceAtLeast(margin)
        } else {
            margin
        }
        val startX = params.x
        if (startX == targetX) return

        snapAnimator?.cancel()
        snapAnimator = ValueAnimator.ofInt(startX, targetX).apply {
            duration = 220L
            interpolator = DecelerateInterpolator()
            addUpdateListener { anim ->
                params.x = anim.animatedValue as Int
                runCatching { wm.updateViewLayout(overlayRoot, params) }
            }
            start()
        }
    }

    private fun setDrawerExpanded(expanded: Boolean) {
        drawerExpanded = expanded
        petDrawer?.visibility = if (expanded) View.VISIBLE else View.GONE
        mainHandler.removeCallbacks(collapseDrawerRunnable)
        if (expanded) {
            applyIdleDim(false)
            mainHandler.postDelayed(collapseDrawerRunnable, DRAWER_AUTO_COLLAPSE_MS)
        }
    }

    private fun showBubble(text: String) {
        val tv = bubbleView ?: return
        tv.text = text.take(80)
        tv.visibility = View.VISIBLE
        applyIdleDim(false)
        mainHandler.removeCallbacks(hideBubbleRunnable)
        mainHandler.postDelayed(hideBubbleRunnable, BUBBLE_HIDE_DELAY_MS)
    }

    private fun scheduleIdleDimIfEligible() {
        mainHandler.removeCallbacks(idleDimRunnable)
        if (!autoEdgeHide) {
            applyIdleDim(false)
            return
        }
        if (askCount == 0 && deviceTaskCount == 0 && !drawerExpanded && !CompanionSafetyGate.isEmergencyStopped()) {
            mainHandler.postDelayed(idleDimRunnable, IDLE_DIM_DELAY_MS)
        }
    }

    private fun applyIdleDim(dim: Boolean) {
        val root = rootView ?: return
        val params = layoutParams ?: return
        val wm = windowManager ?: return
        if (isIdleDimmed == dim) return
        isIdleDimmed = dim
        root.alpha = if (dim) 0.55f else 1.0f
        if (currentMode == "pet") {
            val screenW = resources.displayMetrics.widthPixels
            val viewW = root.width.takeIf { it > 0 } ?: dp(62)
            val edgeMargin = dp(8)
            val tuckOffset = dp(16)
            params.x = if (dim) {
                if (dockedRight) screenW - viewW + tuckOffset else -tuckOffset
            } else {
                if (dockedRight) (screenW - viewW - edgeMargin).coerceAtLeast(edgeMargin) else edgeMargin
            }
            runCatching { wm.updateViewLayout(root, params) }
        }
    }

    private fun playGentleHaptic() {
        val vibrator = getSystemService(Vibrator::class.java) ?: return
        if (!vibrator.hasVibrator()) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            vibrator.vibrate(VibrationEffect.createOneShot(24L, VibrationEffect.DEFAULT_AMPLITUDE))
        }
    }

    private fun renderState() {
        val stopped = CompanionSafetyGate.isEmergencyStopped()
        val totalUrgent = askCount + deviceTaskCount

        val isPet = currentMode != "pill"
        petRow?.visibility = if (isPet) View.VISIBLE else View.GONE
        pillRow?.visibility = if (isPet) View.GONE else View.VISIBLE

        petMascotView?.updateVisualState(
            skin = currentSkin,
            mood = currentMood,
            badgeCount = totalUrgent,
            urgentBadge = deviceTaskCount > 0 || stopped,
        )

        petDrawerStatus?.text = when {
            stopped -> "HALTED"
            deviceTaskCount > 0 -> "📱 $deviceTaskCount 控机待批"
            askCount > 0 -> "⚠ $askCount 待审批"
            busyCount > 0 -> "$busyCount 活跃"
            else -> "$hostLabel · Ready"
        }

        petJumpBtn?.text = when {
            deviceTaskCount > 0 -> "控机"
            askCount > 0 -> "待批"
            else -> "甲板"
        }

        pillStatusLabel?.text = when {
            stopped -> "MapleOS · HALTED"
            busyCount > 0 -> "$hostLabel · $busyCount live"
            else -> "$hostLabel · Ready"
        }
        pillBadgeLabel?.apply {
            if (totalUrgent > 0 && !stopped) {
                text = if (deviceTaskCount > 0) "📱$deviceTaskCount ⚠$askCount" else "⚠ $askCount"
                visibility = View.VISIBLE
            } else {
                visibility = View.GONE
            }
        }
    }
}
