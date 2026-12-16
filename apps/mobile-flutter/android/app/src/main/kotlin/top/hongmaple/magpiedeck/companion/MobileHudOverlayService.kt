package top.hongmaple.magpiedeck.companion

import android.app.Service
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.TextView
import top.hongmaple.magpiedeck.MainActivity
import kotlin.math.abs

/**
 * Clean-room Android floating Mobile HUD capsule.
 *
 * Requires explicit `SYSTEM_ALERT_WINDOW` grant; displays live active Agent count,
 * pending cross-host approval badge, and a one-tap Emergency Stop control.
 */
class MobileHudOverlayService : Service() {
    companion object {
        const val ACTION_UPDATE = "top.hongmaple.magpiedeck.ACTION_UPDATE_MOBILE_HUD"
        const val EXTRA_BUSY = "busy"
        const val EXTRA_ASKS = "asks"
        const val EXTRA_LABEL = "label"

        @Volatile
        var isRunning: Boolean = false
            private set

        fun canDrawOverlay(context: Context): Boolean = Settings.canDrawOverlays(context)
    }

    private var windowManager: WindowManager? = null
    private var rootView: LinearLayout? = null
    private var statusLabel: TextView? = null
    private var badgeLabel: TextView? = null
    private var layoutParams: WindowManager.LayoutParams? = null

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
        val busy = intent?.getIntExtra(EXTRA_BUSY, 0) ?: 0
        val asks = intent?.getIntExtra(EXTRA_ASKS, 0) ?: 0
        val label = intent?.getStringExtra(EXTRA_LABEL) ?: "MapleOS"
        updatePillText(label, busy, asks)
        return START_STICKY
    }

    override fun onDestroy() {
        isRunning = false
        rootView?.let { v ->
            runCatching { windowManager?.removeView(v) }
        }
        rootView = null
        statusLabel = null
        badgeLabel = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun dp(value: Int): Int = TypedValue.applyDimension(
        TypedValue.COMPLEX_UNIT_DIP,
        value.toFloat(),
        resources.displayMetrics,
    ).toInt()

    private fun attachOverlay() {
        val wm = windowManager ?: return
        val bg = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(20).toFloat()
            setColor(Color.argb(232, 20, 22, 28))
            setStroke(dp(1), Color.argb(90, 255, 255, 255))
        }

        val container = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = bg
            setPadding(dp(12), dp(7), dp(8), dp(7))
            elevation = dp(6).toFloat()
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

        val stopBg = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(12).toFloat()
            setColor(Color.argb(55, 248, 113, 113))
            setStroke(dp(1), Color.argb(140, 248, 113, 113))
        }
        val stopBtn = TextView(this).apply {
            setTextColor(Color.parseColor("#FCA5A5"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 10.5f)
            background = stopBg
            setPadding(dp(7), dp(3), dp(7), dp(3))
            text = "STOP"
            setOnClickListener {
                CompanionSafetyGate.triggerEmergencyStop("Emergency stop tapped on Mobile HUD")
                updatePillText("HALTED", 0, 0)
            }
        }

        container.addView(statusTv)
        container.addView(badgeTv)
        container.addView(stopBtn)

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
            x = dp(16)
            y = dp(96)
        }

        var initialX = 0
        var initialY = 0
        var touchX = 0f
        var touchY = 0f
        var dragged = false

        container.setOnTouchListener { _, event ->
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    initialX = params.x
                    initialY = params.y
                    touchX = event.rawX
                    touchY = event.rawY
                    dragged = false
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = (event.rawX - touchX).toInt()
                    val dy = (event.rawY - touchY).toInt()
                    if (abs(dx) > 6 || abs(dy) > 6) {
                        dragged = true
                        params.x = initialX + dx
                        params.y = initialY + dy
                        runCatching { wm.updateViewLayout(container, params) }
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    if (!dragged) {
                        val openApp = Intent(this, MainActivity::class.java).apply {
                            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                        }
                        runCatching { startActivity(openApp) }
                    }
                    true
                }
                else -> false
            }
        }

        runCatching {
            wm.addView(container, params)
            rootView = container
            statusLabel = statusTv
            badgeLabel = badgeTv
            layoutParams = params
        }
    }

    private fun updatePillText(label: String, busy: Int, asks: Int) {
        val stopped = CompanionSafetyGate.isEmergencyStopped()
        statusLabel?.text = if (stopped) {
            "MapleOS · HALTED"
        } else if (busy > 0) {
            "$label · $busy live"
        } else {
            "$label · Ready"
        }
        badgeLabel?.apply {
            if (asks > 0 && !stopped) {
                text = "⚠ $asks"
                visibility = View.VISIBLE
            } else {
                visibility = View.GONE
            }
        }
    }
}
