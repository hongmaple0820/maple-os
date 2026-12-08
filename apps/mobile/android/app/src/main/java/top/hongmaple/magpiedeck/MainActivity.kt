package top.hongmaple.magpiedeck

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject
import top.hongmaple.magpiedeck.wear.MagpieNotificationBridgeModule
import top.hongmaple.magpiedeck.wear.VelaInterconnectBridge
import top.hongmaple.magpiedeck.wear.WearEngineBridge
import java.util.concurrent.atomic.AtomicInteger

class MainActivity : Activity() {
    companion object {
        const val PREFS_NAME = "magpie_deck_prefs"
        const val KEY_SERVER_URL = "server_url"
        const val KEY_BEARER_TOKEN = "bearer_token"
        private const val REQ_POST_NOTIFICATIONS = 1001
        private val NEXT_NOTIFY_ID = AtomicInteger(400)

        /**
         * Parses either a pasted Cockpit URL (`http://100.x.x.x:3477/#token=...`) or a bare base URL.
         */
        fun parseConnectionInput(raw: String, fallbackToken: String = ""): Pair<String, String> {
            val trimmed = raw.trim()
            if (trimmed.isEmpty()) {
                return Pair("", fallbackToken.trim())
            }
            val hashIdx = trimmed.indexOf('#')
            val beforeHash = if (hashIdx >= 0) trimmed.substring(0, hashIdx) else trimmed
            val fragment = if (hashIdx >= 0) trimmed.substring(hashIdx + 1) else ""

            var extractedToken = ""
            if (fragment.isNotEmpty()) {
                for (part in fragment.split('&')) {
                    val eqIdx = part.indexOf('=')
                    if (eqIdx > 0 && part.substring(0, eqIdx).trim() == "token") {
                        extractedToken = part.substring(eqIdx + 1).trim()
                        break
                    }
                }
            }

            var cleanBase = beforeHash.trim().trimEnd('/')
            for (suffix in listOf("/cockpit.html", "/stage.html", "/stage-obs.html")) {
                if (cleanBase.endsWith(suffix)) {
                    cleanBase = cleanBase.substring(0, cleanBase.length - suffix.length).trimEnd('/')
                    break
                }
            }
            val finalToken = if (extractedToken.isNotEmpty()) extractedToken else fallbackToken.trim()
            return Pair(cleanBase, finalToken)
        }
    }

    private lateinit var notificationBridge: MagpieNotificationBridgeModule
    private lateinit var velaBridge: VelaInterconnectBridge
    private lateinit var wearEngineBridge: WearEngineBridge

    private lateinit var statusLabel: TextView
    private lateinit var setupScroll: ScrollView
    private lateinit var errorBanner: LinearLayout
    private lateinit var errorText: TextView
    private lateinit var webView: WebView

    private lateinit var pasteInput: EditText
    private lateinit var hostInput: EditText
    private lateinit var tokenInput: EditText
    private lateinit var testResultLabel: TextView

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        notificationBridge = MagpieNotificationBridgeModule(this)
        velaBridge = VelaInterconnectBridge(notificationBridge)
        wearEngineBridge = WearEngineBridge(notificationBridge)
        notificationBridge.ensureChannels()
        requestNotificationPermissionIfNeeded()

        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val extraUrl = intent?.getStringExtra("cockpitUrl")
        if (!extraUrl.isNullOrBlank()) {
            val (parsedUrl, parsedTok) = parseConnectionInput(extraUrl, prefs.getString(KEY_BEARER_TOKEN, "") ?: "")
            if (parsedUrl.isNotBlank()) {
                prefs.edit()
                    .putString(KEY_SERVER_URL, parsedUrl)
                    .putString(KEY_BEARER_TOKEN, parsedTok)
                    .apply()
            }
        }

        val savedUrl = prefs.getString(KEY_SERVER_URL, "")?.trim() ?: ""
        val savedToken = prefs.getString(KEY_BEARER_TOKEN, "")?.trim() ?: ""

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#070B14"))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        // Top native toolbar
        val topBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.parseColor("#0F172A"))
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }

        val titleCol = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val appTitle = TextView(this).apply {
            text = "鹊枢 · Magpie Deck"
            setTextColor(Color.parseColor("#F8FAFC"))
            textSize = 15f
            setTypeface(null, Typeface.BOLD)
        }
        statusLabel = TextView(this).apply {
            text = if (savedUrl.isNotEmpty()) "连接中..." else "待配对 PC"
            setTextColor(Color.parseColor("#38BDF8"))
            textSize = 11f
        }
        titleCol.addView(appTitle)
        titleCol.addView(statusLabel)

        val configBtn = makeSmallButton("主机配置", "#1E293B") {
            toggleSetupPanel(setupScroll.visibility != View.VISIBLE)
        }
        val refreshBtn = makeSmallButton("刷新", "#1E293B") {
            loadSavedCockpit()
        }
        val wristTestBtn = makeSmallButton("推手环测试", "#0284C7") {
            triggerWearablePollNotification()
        }

        topBar.addView(titleCol)
        topBar.addView(configBtn)
        topBar.addView(spacer(6))
        topBar.addView(refreshBtn)
        topBar.addView(spacer(6))
        topBar.addView(wristTestBtn)

        // Error banner
        errorBanner = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.parseColor("#450A0A"))
            setPadding(dp(12), dp(8), dp(12), dp(8))
            visibility = View.GONE
        }
        errorText = TextView(this).apply {
            setTextColor(Color.parseColor("#FECACA"))
            textSize = 12f
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val reconfigBtn = makeSmallButton("重新配置", "#991B1B") {
            toggleSetupPanel(true)
        }
        errorBanner.addView(errorText)
        errorBanner.addView(reconfigBtn)

        // Native Host Pairing / Config Panel
        setupScroll = ScrollView(this).apply {
            setBackgroundColor(Color.parseColor("#0B1120"))
            visibility = if (savedUrl.isEmpty()) View.VISIBLE else View.GONE
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
        }
        val setupBox = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(14), dp(12), dp(14), dp(14))
        }
        setupBox.addView(makeLabel("1. 整串粘贴 PC 控制台连接 URL（自动提取主机与 Token）"))
        pasteInput = makeInput("例: http://100.82.139.92:3477/#token=...")
        setupBox.addView(pasteInput)

        setupBox.addView(makeLabel("2. PC 守护进程地址（Tailscale IP / 局域网 IP / ADB 127.0.0.1）"))
        hostInput = makeInput("http://127.0.0.1:3477").apply { setText(savedUrl) }
        setupBox.addView(hostInput)

        setupBox.addView(makeLabel("3. Bearer Token（若整串粘贴则自动填入）"))
        tokenInput = makeInput("粘贴 daemon.token").apply {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
            setText(savedToken)
        }
        setupBox.addView(tokenInput)

        val quickRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(6), 0, dp(6))
        }
        quickRow.addView(makeSmallButton("ADB 本机 127.0.0.1:3477", "#1E293B") {
            hostInput.setText("http://127.0.0.1:3477")
        })
        quickRow.addView(spacer(8))
        quickRow.addView(makeSmallButton("解析上方连接串", "#1E293B") {
            applyPastedConnection()
        })
        setupBox.addView(quickRow)

        testResultLabel = TextView(this).apply {
            text = "提示：若使用 Tailscale，请确认手机与 PC 已登入同一 Tailnet；若使用 USB，请先在 PC 运行 adb reverse tcp:3477 tcp:3477。"
            setTextColor(Color.parseColor("#94A3B8"))
            textSize = 11.5f
            setPadding(0, dp(4), 0, dp(8))
        }
        setupBox.addView(testResultLabel)

        val actionRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
        }
        val testBtn = makeSmallButton("测试连通 (/health)", "#334155") {
            testHealthConnectivity()
        }
        val saveBtn = makeSmallButton("保存并连接控制台", "#0EA5E9") {
            saveAndConnect()
        }
        actionRow.addView(testBtn)
        actionRow.addView(spacer(10))
        actionRow.addView(saveBtn)
        setupBox.addView(actionRow)
        setupScroll.addView(setupBox)

        // In-app WebView
        webView = WebView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
            setBackgroundColor(Color.parseColor("#070B14"))
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            addJavascriptInterface(AndroidJsBridge(), "MagpieAndroid")
            webChromeClient = WebChromeClient()
            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
                    return false
                }

                override fun onPageFinished(view: WebView?, url: String?) {
                    val tok = getPrefsToken()
                    if (tok.isNotEmpty() && view != null) {
                        val quoted = JSONObject.quote(tok)
                        view.evaluateJavascript("window.__MAGPIE_TOKEN__ = $quoted;", null)
                    }
                    if (errorBanner.visibility != View.VISIBLE) {
                        statusLabel.text = "已加载控制台"
                        statusLabel.setTextColor(Color.parseColor("#10B981"))
                    }
                }

                override fun onReceivedError(
                    view: WebView?,
                    request: WebResourceRequest?,
                    error: WebResourceError?
                ) {
                    if (request?.isForMainFrame == true) {
                        errorText.text = "连接失败 (${error?.errorCode}): ${error?.description}"
                        errorBanner.visibility = View.VISIBLE
                        statusLabel.text = "连接失败"
                        statusLabel.setTextColor(Color.parseColor("#F43F5E"))
                    }
                }
            }
        }

        root.addView(topBar)
        root.addView(errorBanner)
        root.addView(setupScroll)
        root.addView(webView)
        setContentView(root)

        if (savedUrl.isNotEmpty()) {
            loadSavedCockpit()
        }
    }

    private inner class AndroidJsBridge {
        @JavascriptInterface
        fun pushApprovalNotification(
            askId: String,
            fenceToken: Int,
            title: String,
            summary: String,
            riskRank: Int
        ) {
            runOnUiThread {
                val pattern = if (riskRank >= 2) longArrayOf(0, 280, 80, 280) else longArrayOf(0, 90, 60, 90)
                notificationBridge.postAgentAskNotification(
                    notifyId = NEXT_NOTIFY_ID.incrementAndGet(),
                    askId = askId,
                    fenceToken = fenceToken,
                    riskRank = riskRank,
                    senderTitle = title,
                    summaryText = summary,
                    hapticTimingsMs = pattern
                )
            }
        }

        @JavascriptInterface
        fun vibrate(ms: Long) {
            runOnUiThread {
                val clamped = ms.coerceIn(20L, 600L)
                notificationBridge.triggerHapticPattern(longArrayOf(0, clamped))
            }
        }
    }

    private fun applyPastedConnection(): Pair<String, String> {
        val pasted = pasteInput.text?.toString()?.trim() ?: ""
        val currentHost = hostInput.text?.toString()?.trim() ?: ""
        val currentTok = tokenInput.text?.toString()?.trim() ?: ""
        val raw = if (pasted.isNotEmpty()) pasted else currentHost
        val (resolvedUrl, resolvedTok) = parseConnectionInput(raw, currentTok)
        if (resolvedUrl.isNotEmpty()) hostInput.setText(resolvedUrl)
        if (resolvedTok.isNotEmpty()) tokenInput.setText(resolvedTok)
        return Pair(resolvedUrl, resolvedTok)
    }

    private fun testHealthConnectivity() {
        val (baseUrl, token) = applyPastedConnection()
        if (baseUrl.isEmpty()) {
            testResultLabel.text = "请先填写或粘贴 PC 地址。"
            testResultLabel.setTextColor(Color.parseColor("#F43F5E"))
            return
        }
        testResultLabel.text = "正在探测 $baseUrl/health ..."
        testResultLabel.setTextColor(Color.parseColor("#38BDF8"))
        Thread {
            val started = System.currentTimeMillis()
            val outcome = try {
                val res = DeckDaemonClient(baseUrl, token).fetchHealth()
                val elapsed = System.currentTimeMillis() - started
                Pair(res.statusCode == 200, "HTTP ${res.statusCode} (${elapsed}ms): ${res.body}")
            } catch (e: Exception) {
                Pair(false, "探测异常: ${e.message}")
            }
            runOnUiThread {
                testResultLabel.text = outcome.second
                testResultLabel.setTextColor(
                    Color.parseColor(if (outcome.first) "#10B981" else "#F43F5E")
                )
            }
        }.start()
    }

    private fun saveAndConnect() {
        val (baseUrl, token) = applyPastedConnection()
        if (baseUrl.isEmpty()) {
            testResultLabel.text = "请先填写 PC 连接地址或粘贴整串 URL。"
            testResultLabel.setTextColor(Color.parseColor("#F43F5E"))
            return
        }
        getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
            .putString(KEY_SERVER_URL, baseUrl)
            .putString(KEY_BEARER_TOKEN, token)
            .apply()
        toggleSetupPanel(false)
        loadSavedCockpit()
    }

    private fun loadSavedCockpit() {
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val url = prefs.getString(KEY_SERVER_URL, "")?.trim() ?: ""
        val tok = prefs.getString(KEY_BEARER_TOKEN, "")?.trim() ?: ""
        if (url.isEmpty()) {
            toggleSetupPanel(true)
            return
        }
        errorBanner.visibility = View.GONE
        statusLabel.text = "连接 $url ..."
        statusLabel.setTextColor(Color.parseColor("#38BDF8"))
        val fullUrl = if (tok.isNotEmpty()) "$url/#token=$tok" else "$url/"
        webView.loadUrl(fullUrl)
    }

    private fun triggerWearablePollNotification() {
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val url = prefs.getString(KEY_SERVER_URL, "")?.trim() ?: ""
        val tok = prefs.getString(KEY_BEARER_TOKEN, "")?.trim() ?: ""
        if (url.isEmpty() || tok.isEmpty()) {
            Toast.makeText(this, "请先配置并保存带 Token 的 PC 连接", Toast.LENGTH_SHORT).show()
            toggleSetupPanel(true)
            return
        }
        Thread {
            try {
                val res = DeckDaemonClient(url, tok).fetchWearableFrame("android", "zh")
                if (res.statusCode == 200) {
                    val json = JSONObject(res.body)
                    val frame = json.optJSONObject("frame") ?: json
                    val askObj = frame.optJSONObject("ask")
                    val askId = askObj?.optString("id")?.takeIf { it.isNotBlank() } ?: "ask_demo_low"
                    val fence = askObj?.optInt("ft", 1) ?: 1
                    val rk = askObj?.optInt("rk", 0) ?: 0
                    val sum = askObj?.optString("sum")?.takeIf { it.isNotBlank() }
                        ?: "busy=${frame.optInt("busy", 0)} · qMin=${frame.optInt("qMin", 0)}%"
                    runOnUiThread {
                        notificationBridge.postAgentAskNotification(
                            notifyId = NEXT_NOTIFY_ID.incrementAndGet(),
                            askId = askId,
                            fenceToken = fence,
                            riskRank = rk,
                            senderTitle = "鹊枢 · 手环联调帧",
                            summaryText = sum,
                            hapticTimingsMs = if (rk >= 2) longArrayOf(0, 280, 80, 280) else longArrayOf(0, 90, 60, 90)
                        )
                        Toast.makeText(this, "已触发原生通知与手环联动 ($askId)", Toast.LENGTH_SHORT).show()
                    }
                } else {
                    runOnUiThread {
                        Toast.makeText(this, "拉取手环帧失败 HTTP ${res.statusCode}", Toast.LENGTH_SHORT).show()
                    }
                }
            } catch (e: Exception) {
                runOnUiThread {
                    Toast.makeText(this, "手环拉取异常: ${e.message}", Toast.LENGTH_SHORT).show()
                }
            }
        }.start()
    }

    private fun toggleSetupPanel(show: Boolean) {
        setupScroll.visibility = if (show) View.VISIBLE else View.GONE
    }

    private fun getPrefsToken(): String {
        return getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getString(KEY_BEARER_TOKEN, "")?.trim() ?: ""
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT >= 33) {
            if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQ_POST_NOTIFICATIONS)
            }
        }
    }

    private fun makeLabel(text: String): TextView = TextView(this).apply {
        this.text = text
        setTextColor(Color.parseColor("#CBD5E1"))
        textSize = 11.5f
        setPadding(0, dp(6), 0, dp(3))
    }

    private fun makeInput(hintText: String): EditText = EditText(this).apply {
        hint = hintText
        setHintTextColor(Color.parseColor("#64748B"))
        setTextColor(Color.parseColor("#F8FAFC"))
        setBackgroundColor(Color.parseColor("#1E293B"))
        setPadding(dp(10), dp(8), dp(10), dp(8))
        textSize = 12.5f
        isSingleLine = true
    }

    private fun makeSmallButton(label: String, bgHex: String, onClick: () -> Unit): Button = Button(this).apply {
        text = label
        setTextColor(Color.parseColor("#F8FAFC"))
        setBackgroundColor(Color.parseColor(bgHex))
        textSize = 11.5f
        isAllCaps = false
        setPadding(dp(10), dp(4), dp(10), dp(4))
        setOnClickListener { onClick() }
    }

    private fun spacer(widthDp: Int): View = View(this).apply {
        layoutParams = LinearLayout.LayoutParams(dp(widthDp), 1)
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()
}

class MagpieDecisionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val askId = intent.getStringExtra(MagpieNotificationBridgeModule.EXTRA_ASK_ID) ?: return
        val decision = intent.getStringExtra(MagpieNotificationBridgeModule.EXTRA_DECISION) ?: return
        val fenceToken = intent.getIntExtra(MagpieNotificationBridgeModule.EXTRA_FENCE_TOKEN, 0)
        if (askId.isBlank() || decision.isBlank()) return

        val prefs = context.getSharedPreferences(MainActivity.PREFS_NAME, Context.MODE_PRIVATE)
        val baseUrl = prefs.getString(MainActivity.KEY_SERVER_URL, "")?.trim() ?: ""
        val token = prefs.getString(MainActivity.KEY_BEARER_TOKEN, "")?.trim() ?: ""
        if (baseUrl.isBlank() || token.isBlank()) return

        val pendingResult = goAsync()
        Thread {
            try {
                DeckDaemonClient(baseUrl, token).decideFromWrist(askId, fenceToken, decision, "wear-notify")
            } catch (_: Exception) {
                /* best-effort wrist notification callback */
            } finally {
                pendingResult.finish()
            }
        }.start()
    }
}
