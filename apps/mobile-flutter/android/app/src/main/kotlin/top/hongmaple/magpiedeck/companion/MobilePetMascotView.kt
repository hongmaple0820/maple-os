package top.hongmaple.magpiedeck.companion

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.util.TypedValue
import android.view.View
import android.view.animation.DecelerateInterpolator
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

/**
 * Clean-room native Android Canvas mascot view for MapleOS "小鹊 · Pip".
 *
 * Uses zero extra FlutterEngine instances (< 2MB footprint) and supports:
 * - 4 theme skins aligned with desktop MapleOS: cyber, ink, spirit, pixel
 * - 6 reactive moods: idle, working, waiting, alert, halted, sleeping
 * - Smooth breathing / pulse halo, notification badge, and double-tap heart burst
 */
class MobilePetMascotView(context: Context) : View(context) {
    private data class SkinPalette(
        val bgColor: Int,
        val bodyColor: Int,
        val bellyColor: Int,
        val wingColor: Int,
        val accentColor: Int,
        val beakColor: Int,
    )

    private var skin: String = "cyber"
    private var mood: String = "idle"
    private var badgeCount: Int = 0
    private var urgentBadge: Boolean = false

    private var breathPhase: Float = 0f
    private var heartBurstProgress: Float = 0f
    private var breathAnimator: ValueAnimator? = null
    private var heartAnimator: ValueAnimator? = null

    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
    }
    private val bodyPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val bellyPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val wingPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val eyePaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val beakPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val badgeBgPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val badgeTextPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textAlign = Paint.Align.CENTER
        isFakeBoldText = true
    }
    private val heartPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#FB7185")
        textAlign = Paint.Align.CENTER
        isFakeBoldText = true
    }

    private val tmpRect = RectF()
    private val beakPath = Path()

    private fun dpF(value: Float): Float = TypedValue.applyDimension(
        TypedValue.COMPLEX_UNIT_DIP,
        value,
        resources.displayMetrics,
    )

    private fun paletteForSkin(name: String): SkinPalette = when (name.lowercase()) {
        "ink" -> SkinPalette(
            bgColor = Color.argb(238, 244, 241, 234),
            bodyColor = Color.parseColor("#1F242B"),
            bellyColor = Color.parseColor("#FAF8F2"),
            wingColor = Color.parseColor("#374151"),
            accentColor = Color.parseColor("#0F766E"),
            beakColor = Color.parseColor("#D97706"),
        )
        "spirit" -> SkinPalette(
            bgColor = Color.argb(236, 26, 20, 42),
            bodyColor = Color.parseColor("#4C1D95"),
            bellyColor = Color.parseColor("#F5F3FF"),
            wingColor = Color.parseColor("#7C3AED"),
            accentColor = Color.parseColor("#C084FC"),
            beakColor = Color.parseColor("#FBBF24"),
        )
        "pixel" -> SkinPalette(
            bgColor = Color.argb(242, 17, 24, 39),
            bodyColor = Color.parseColor("#0EA5E9"),
            bellyColor = Color.parseColor("#E0F2FE"),
            wingColor = Color.parseColor("#0284C7"),
            accentColor = Color.parseColor("#38BDF8"),
            beakColor = Color.parseColor("#FACC15"),
        )
        else -> SkinPalette( // cyber
            bgColor = Color.argb(238, 17, 20, 28),
            bodyColor = Color.parseColor("#1E293B"),
            bellyColor = Color.parseColor("#F1F5F9"),
            wingColor = Color.parseColor("#0F766E"),
            accentColor = Color.parseColor("#34D399"),
            beakColor = Color.parseColor("#F59E0B"),
        )
    }

    private fun moodRingColor(palette: SkinPalette): Int = when (mood) {
        "halted" -> Color.parseColor("#EF4444")
        "alert" -> Color.parseColor("#F97316")
        "waiting" -> Color.parseColor("#F59E0B")
        "working" -> Color.parseColor("#34D399")
        "sleeping" -> Color.parseColor("#64748B")
        else -> palette.accentColor
    }

    fun updateVisualState(
        skin: String = this.skin,
        mood: String = this.mood,
        badgeCount: Int = this.badgeCount,
        urgentBadge: Boolean = this.urgentBadge,
    ) {
        val normalizedSkin = skin.trim().lowercase().ifEmpty { "cyber" }
        val normalizedMood = mood.trim().lowercase().ifEmpty { "idle" }
        val moodChanged = normalizedMood != this.mood
        this.skin = normalizedSkin
        this.mood = normalizedMood
        this.badgeCount = badgeCount.coerceAtLeast(0)
        this.urgentBadge = urgentBadge
        if (moodChanged && isAttachedToWindow) {
            restartBreathAnimator()
        }
        invalidate()
    }

    fun triggerHeartBurst() {
        heartAnimator?.cancel()
        heartAnimator = ValueAnimator.ofFloat(0.01f, 1f).apply {
            duration = 750L
            interpolator = DecelerateInterpolator()
            addUpdateListener { anim ->
                heartBurstProgress = anim.animatedValue as Float
                invalidate()
            }
            addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    heartBurstProgress = 0f
                    invalidate()
                }
            })
            start()
        }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        restartBreathAnimator()
    }

    override fun onDetachedFromWindow() {
        breathAnimator?.cancel()
        breathAnimator = null
        heartAnimator?.cancel()
        heartAnimator = null
        super.onDetachedFromWindow()
    }

    private fun restartBreathAnimator() {
        breathAnimator?.cancel()
        val cycleMs = when (mood) {
            "alert", "waiting" -> 950L
            "working" -> 1250L
            "sleeping" -> 3200L
            "halted" -> 2600L
            else -> 2100L
        }
        breathAnimator = ValueAnimator.ofFloat(0f, (2.0 * PI).toFloat()).apply {
            duration = cycleMs
            repeatCount = ValueAnimator.INFINITE
            repeatMode = ValueAnimator.RESTART
            addUpdateListener { anim ->
                breathPhase = anim.animatedValue as Float
                invalidate()
            }
            start()
        }
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val size = dpF(62f).toInt()
        setMeasuredDimension(
            resolveSize(size, widthMeasureSpec),
            resolveSize(size, heightMeasureSpec),
        )
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        val cx = w * 0.5f
        val cy = h * 0.5f
        val baseRadius = (minOf(w, h) * 0.5f) - dpF(4f)

        val palette = paletteForSkin(skin)
        val ringColor = moodRingColor(palette)
        val pulse = sin(breathPhase.toDouble()).toFloat()
        val bobY = when (mood) {
            "working" -> pulse * dpF(2.2f)
            "alert", "waiting" -> pulse * dpF(2.8f)
            "sleeping" -> pulse * dpF(0.7f)
            else -> pulse * dpF(1.3f)
        } + if (heartBurstProgress > 0f) {
            -sin(heartBurstProgress * PI).toFloat() * dpF(5f)
        } else {
            0f
        }

        // 1. Translucent circular glass capsule background
        bgPaint.color = palette.bgColor
        canvas.drawCircle(cx, cy, baseRadius, bgPaint)

        // 2. Animated status halo ring
        ringPaint.color = ringColor
        ringPaint.strokeWidth = dpF(if (mood == "alert" || mood == "halted") 2.8f else 2.2f)
        val ringAlpha = when (mood) {
            "alert", "waiting", "working" -> (165 + (pulse * 70f).toInt()).coerceIn(95, 245)
            "halted" -> 235
            else -> 185
        }
        ringPaint.alpha = ringAlpha
        canvas.drawCircle(cx, cy, baseRadius - dpF(1f), ringPaint)

        // 3. Draw Pip the Magpie mascot
        canvas.save()
        canvas.translate(0f, bobY)

        val bodyRx = baseRadius * 0.58f
        val bodyRy = baseRadius * 0.54f
        val bodyCy = cy + dpF(2.2f)

        // Subtle wing flutter
        val wingLift = if (mood == "working" || mood == "alert") {
            cos(breathPhase.toDouble()).toFloat() * dpF(2.2f)
        } else {
            0f
        }
        wingPaint.color = palette.wingColor
        tmpRect.set(
            cx - bodyRx - dpF(3.5f),
            bodyCy - bodyRy * 0.25f - wingLift,
            cx - bodyRx * 0.35f,
            bodyCy + bodyRy * 0.65f - wingLift,
        )
        canvas.drawOval(tmpRect, wingPaint)
        tmpRect.set(
            cx + bodyRx * 0.35f,
            bodyCy - bodyRy * 0.25f + wingLift,
            cx + bodyRx + dpF(3.5f),
            bodyCy + bodyRy * 0.65f + wingLift,
        )
        canvas.drawOval(tmpRect, wingPaint)

        // Main body
        bodyPaint.color = palette.bodyColor
        tmpRect.set(cx - bodyRx, bodyCy - bodyRy, cx + bodyRx, bodyCy + bodyRy)
        if (skin == "pixel") {
            canvas.drawRoundRect(tmpRect, dpF(6f), dpF(6f), bodyPaint)
        } else {
            canvas.drawOval(tmpRect, bodyPaint)
        }

        // White belly patch
        bellyPaint.color = palette.bellyColor
        tmpRect.set(
            cx - bodyRx * 0.64f,
            bodyCy - bodyRy * 0.12f,
            cx + bodyRx * 0.64f,
            bodyCy + bodyRy * 0.88f,
        )
        canvas.drawOval(tmpRect, bellyPaint)

        // Head crest feather
        strokePaint.color = palette.accentColor
        strokePaint.strokeWidth = dpF(2.1f)
        canvas.drawLine(
            cx - dpF(2f),
            bodyCy - bodyRy + dpF(1f),
            cx - dpF(5f),
            bodyCy - bodyRy - dpF(4.5f),
            strokePaint,
        )
        canvas.drawLine(
            cx + dpF(1f),
            bodyCy - bodyRy + dpF(0.5f),
            cx + dpF(4.5f),
            bodyCy - bodyRy - dpF(4f),
            strokePaint,
        )

        // Eyes according to mood
        val eyeOffsetX = bodyRx * 0.38f
        val eyeY = bodyCy - bodyRy * 0.26f
        eyePaint.color = Color.WHITE
        strokePaint.color = Color.WHITE
        strokePaint.strokeWidth = dpF(1.8f)

        when (mood) {
            "sleeping" -> {
                canvas.drawLine(cx - eyeOffsetX - dpF(3f), eyeY, cx - eyeOffsetX + dpF(3f), eyeY, strokePaint)
                canvas.drawLine(cx + eyeOffsetX - dpF(3f), eyeY, cx + eyeOffsetX + dpF(3f), eyeY, strokePaint)
            }
            "halted" -> {
                strokePaint.color = Color.parseColor("#FCA5A5")
                val r = dpF(2.6f)
                canvas.drawLine(cx - eyeOffsetX - r, eyeY - r, cx - eyeOffsetX + r, eyeY + r, strokePaint)
                canvas.drawLine(cx - eyeOffsetX + r, eyeY - r, cx - eyeOffsetX - r, eyeY + r, strokePaint)
                canvas.drawLine(cx + eyeOffsetX - r, eyeY - r, cx + eyeOffsetX + r, eyeY + r, strokePaint)
                canvas.drawLine(cx + eyeOffsetX + r, eyeY - r, cx + eyeOffsetX - r, eyeY + r, strokePaint)
            }
            else -> {
                val eyeRadius = dpF(if (mood == "alert") 3.2f else 2.7f)
                canvas.drawCircle(cx - eyeOffsetX, eyeY, eyeRadius, eyePaint)
                canvas.drawCircle(cx + eyeOffsetX, eyeY, eyeRadius, eyePaint)
                eyePaint.color = Color.parseColor("#0F172A")
                val pupilR = dpF(1.35f)
                canvas.drawCircle(cx - eyeOffsetX + dpF(0.5f), eyeY, pupilR, eyePaint)
                canvas.drawCircle(cx + eyeOffsetX + dpF(0.5f), eyeY, pupilR, eyePaint)
            }
        }

        // Beak triangle
        beakPaint.color = palette.beakColor
        beakPath.reset()
        val beakTopY = eyeY + dpF(2.5f)
        beakPath.moveTo(cx - dpF(3.2f), beakTopY)
        beakPath.lineTo(cx + dpF(3.2f), beakTopY)
        beakPath.lineTo(cx, beakTopY + dpF(4.6f))
        beakPath.close()
        canvas.drawPath(beakPath, beakPaint)

        canvas.restore()

        // 4. Double-tap heart burst animation
        if (heartBurstProgress > 0f) {
            heartPaint.textSize = dpF(11f)
            heartPaint.alpha = ((1f - heartBurstProgress) * 255f).toInt().coerceIn(0, 255)
            val rise = heartBurstProgress * dpF(16f)
            canvas.drawText("♥", cx - dpF(11f), cy - dpF(10f) - rise, heartPaint)
            canvas.drawText("♥", cx + dpF(10f), cy - dpF(13f) - rise * 1.15f, heartPaint)
        }

        // 5. Top-right pending approval / urgent alert badge
        if (badgeCount > 0 || mood == "halted") {
            val bx = w - dpF(11f)
            val by = dpF(11f)
            val br = dpF(8.5f)
            badgeBgPaint.color = when {
                mood == "halted" -> Color.parseColor("#EF4444")
                urgentBadge -> Color.parseColor("#F97316")
                else -> Color.parseColor("#F59E0B")
            }
            canvas.drawCircle(bx, by, br, badgeBgPaint)
            val label = when {
                mood == "halted" -> "!"
                badgeCount > 9 -> "9+"
                else -> badgeCount.toString()
            }
            badgeTextPaint.textSize = dpF(9f)
            val textY = by - (badgeTextPaint.descent() + badgeTextPaint.ascent()) * 0.5f
            canvas.drawText(label, bx, textY, badgeTextPaint)
        }
    }
}
