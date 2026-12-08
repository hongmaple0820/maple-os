package top.hongmaple.magpiedeck

import java.net.HttpURLConnection
import java.net.URL

/**
 * Lightweight zero-dependency HTTP bridge client connecting Android / wearable bridges
 * to `magpie-deckd` over Tailscale HTTPS or local `adb reverse tcp:3477 tcp:3477`.
 */
class DeckDaemonClient(
    private val baseUrl: String,
    private val bearerToken: String
) {
    data class HttpResult(val statusCode: Int, val body: String)

    fun fetchHealth(): HttpResult = request("GET", "/health", null, includeAuth = false)

    fun fetchWearableFrame(vendor: String = "default", locale: String = "zh"): HttpResult =
        request("GET", "/api/wearable/frame?vendor=$vendor&locale=$locale", null, includeAuth = true)

    fun decideFromWrist(
        askId: String,
        fenceToken: Int,
        action: String,
        surface: String = "wear-notify"
    ): HttpResult {
        val payload = """{"askId":"$askId","fenceToken":$fenceToken,"action":"$action","surface":"$surface"}"""
        return request("POST", "/api/wearable/decide", payload, includeAuth = true)
    }

    fun isHighRiskCircuitBroken(riskRank: Int): Boolean = riskRank >= 2

    private fun request(method: String, path: String, jsonBody: String?, includeAuth: Boolean): HttpResult {
        val url = URL("${baseUrl.trimEnd('/')}$path")
        val conn = (url.openConnection() as HttpURLConnection).apply {
            requestMethod = method
            connectTimeout = 4000
            readTimeout = 4000
            if (includeAuth && bearerToken.isNotBlank()) {
                setRequestProperty("Authorization", "Bearer $bearerToken")
            }
            if (jsonBody != null) {
                doOutput = true
                setRequestProperty("Content-Type", "application/json; charset=utf-8")
            }
        }
        return try {
            if (jsonBody != null) {
                conn.outputStream.use { it.write(jsonBody.toByteArray(Charsets.UTF_8)) }
            }
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val body = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: ""
            HttpResult(code, body)
        } finally {
            conn.disconnect()
        }
    }
}
