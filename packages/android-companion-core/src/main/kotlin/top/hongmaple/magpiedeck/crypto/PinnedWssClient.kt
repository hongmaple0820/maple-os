package top.hongmaple.magpiedeck.crypto

import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import javax.net.ssl.HostnameVerifier
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSession
import javax.net.ssl.X509TrustManager

interface PinnedWssCallback {
    fun onOpen()
    fun onMessage(text: String)
    fun onClose(reason: String)
}

class PinnedWssHandle(private val ws: WebSocket) {
    fun send(text: String): Boolean = ws.send(text)
    fun close(code: Int = 1000, reason: String = "normal") {
        ws.close(code, reason)
    }
}

/**
 * OkHttp3 WebSocket client enforcing:
 * 1. Strict TLS (`wss://` only; loopback `ws://127.0.0.1` / `ws://localhost` allowed solely when unpinned).
 * 2. TOFU SHA-256 leaf certificate pinning (`tlsPinSha256`) for direct LAN/Tailscale connections to PC `magpie-deckd`.
 * 3. Standard system CA certificate & hostname verification when `tlsPinSha256` is null/blank (public E2EE Relay).
 */
object PinnedWssClient {
    fun validateWssUrl(url: String, allowLoopbackWs: Boolean = false): Boolean {
        val lower = url.trim().lowercase()
        if (lower.startsWith("wss://")) return true
        if (allowLoopbackWs && (
                lower.startsWith("ws://127.0.0.1") ||
                    lower.startsWith("ws://localhost") ||
                    lower.startsWith("ws://[::1]")
                )
        ) {
            return true
        }
        return false
    }

    fun sha256CertHex(certDer: ByteArray): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(certDer)
        return MapleMeshCrypto.bytesToHex(digest)
    }

    fun verifyCertificatePin(certDer: ByteArray, expectedPinSha256Hex: String): Boolean {
        val normalizedExpected = expectedPinSha256Hex.trim().lowercase().replace(":", "")
        if (normalizedExpected.length != 64) return false
        val actualHex = sha256CertHex(certDer)
        return MessageDigest.isEqual(
            actualHex.toByteArray(Charsets.US_ASCII),
            normalizedExpected.toByteArray(Charsets.US_ASCII),
        )
    }

    fun connect(
        url: String,
        tlsPinSha256: String?,
        callback: PinnedWssCallback,
    ): PinnedWssHandle {
        val pin = tlsPinSha256?.trim()?.lowercase()?.replace(":", "").orEmpty()
        val isPinnedDirect = pin.isNotEmpty()
        require(validateWssUrl(url, allowLoopbackWs = !isPinnedDirect)) {
            "TLS_DOWNGRADE_FORBIDDEN: remote mesh/relay URL must use wss://"
        }

        val builder = OkHttpClient.Builder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(0, TimeUnit.MILLISECONDS)
            .pingInterval(25, TimeUnit.SECONDS)

        if (isPinnedDirect) {
            require(pin.length == 64) { "Invalid tlsPinSha256: expected 64 hex chars" }
            val trustManager = object : X509TrustManager {
                override fun checkClientTrusted(chain: Array<X509Certificate>?, authType: String?) {
                    throw CertificateException("Client cert auth unused")
                }

                override fun checkServerTrusted(chain: Array<X509Certificate>?, authType: String?) {
                    val leaf = chain?.firstOrNull()
                        ?: throw CertificateException("TLS_PIN_MISMATCH: empty server certificate chain")
                    if (!verifyCertificatePin(leaf.encoded, pin)) {
                        throw CertificateException("TLS_PIN_MISMATCH: server certificate SHA-256 does not match pinned peer")
                    }
                }

                override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
            }

            val sslContext = SSLContext.getInstance("TLS")
            sslContext.init(null, arrayOf(trustManager), SecureRandom())
            builder.sslSocketFactory(sslContext.socketFactory, trustManager)
            builder.hostnameVerifier(HostnameVerifier { _: String, session: SSLSession ->
                try {
                    val leaf = session.peerCertificates.firstOrNull() as? X509Certificate ?: return@HostnameVerifier false
                    verifyCertificatePin(leaf.encoded, pin)
                } catch (_: Throwable) {
                    false
                }
            })
        }

        val client = builder.build()
        val request = Request.Builder().url(url).build()
        val ws = client.newWebSocket(
            request,
            object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    callback.onOpen()
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    callback.onMessage(text)
                }

                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                    callback.onClose(if (reason.isNotBlank()) reason else "closed:$code")
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    callback.onClose(t.message ?: t.javaClass.simpleName)
                }
            },
        )
        return PinnedWssHandle(ws)
    }
}
