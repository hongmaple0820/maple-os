package top.hongmaple.magpiedeck.crypto

import org.bouncycastle.crypto.agreement.X25519Agreement
import org.bouncycastle.crypto.params.Ed25519PrivateKeyParameters
import org.bouncycastle.crypto.params.Ed25519PublicKeyParameters
import org.bouncycastle.crypto.params.X25519PrivateKeyParameters
import org.bouncycastle.crypto.params.X25519PublicKeyParameters
import org.bouncycastle.crypto.signers.Ed25519Signer
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Cross-platform Zero-Trust E2EE cryptographic primitives for MapleOS Android & UniApp X UTS.
 *
 * Byte-for-byte compatible with:
 * - Rust: `crates/magpie-mesh/src/e2ee.rs`
 * - WeChat MiniProgram / Node.js: `uni_modules/maple-mesh-crypto/utssdk/mp-weixin/crypto-core.mjs`
 * - Shared test suite: `fixtures/e2ee-golden-vectors.json`
 *
 * Uses `java.util.Base64` (Android API 26+ & standard JVM) so all primitives run cleanly in
 * both on-device Android builds and host JVM unit tests.
 */
object MapleMeshCrypto {
    private const val INFO_C2H = "maple-e2ee-v1:c2h"
    private const val INFO_H2C = "maple-e2ee-v1:h2c"
    private val secureRandom = SecureRandom()

    fun hexToBytes(hex: String): ByteArray {
        val clean = hex.trim()
        require(clean.length % 2 == 0) { "Hex string length must be even" }
        val len = clean.length / 2
        val out = ByteArray(len)
        for (i in 0 until len) {
            out[i] = clean.substring(i * 2, i * 2 + 2).toInt(16).toByte()
        }
        return out
    }

    fun bytesToHex(bytes: ByteArray): String {
        val sb = StringBuilder(bytes.size * 2)
        for (b in bytes) {
            val v = b.toInt() and 0xff
            sb.append("0123456789abcdef"[v ushr 4])
            sb.append("0123456789abcdef"[v and 0x0f])
        }
        return sb.toString()
    }

    fun decodeBase64UrlUtf8(b64url: String): String {
        val raw = Base64.getUrlDecoder().decode(b64url.trim())
        return String(raw, StandardCharsets.UTF_8)
    }

    fun computeMailboxId(hostEd25519PubHex: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
        val input = "maple-mailbox:${hostEd25519PubHex.trim().lowercase()}"
        val hash = digest.digest(input.toByteArray(StandardCharsets.UTF_8))
        return Base64.getUrlEncoder().withoutPadding().encodeToString(hash)
    }

    fun ed25519PublicKeyFromSeedHex(seedHex: String): String {
        val seed = hexToBytes(seedHex)
        require(seed.size == 32) { "Ed25519 seed must be 32 bytes" }
        val priv = Ed25519PrivateKeyParameters(seed, 0)
        return bytesToHex(priv.generatePublicKey().encoded)
    }

    fun signEd25519(seedHex: String, payloadUtf8: String): String {
        val seed = hexToBytes(seedHex)
        require(seed.size == 32) { "Ed25519 seed must be 32 bytes" }
        val priv = Ed25519PrivateKeyParameters(seed, 0)
        val signer = Ed25519Signer()
        signer.init(true, priv)
        val msg = payloadUtf8.toByteArray(StandardCharsets.UTF_8)
        signer.update(msg, 0, msg.size)
        val sig = signer.generateSignature()
        return Base64.getEncoder().encodeToString(sig)
    }

    fun verifyEd25519(pubHex: String, payloadUtf8: String, sigB64: String): Boolean {
        return try {
            val pubBytes = hexToBytes(pubHex)
            if (pubBytes.size != 32) return false
            val sigBytes = Base64.getDecoder().decode(sigB64.trim())
            if (sigBytes.size != 64) return false
            val pub = Ed25519PublicKeyParameters(pubBytes, 0)
            val verifier = Ed25519Signer()
            verifier.init(false, pub)
            val msg = payloadUtf8.toByteArray(StandardCharsets.UTF_8)
            verifier.update(msg, 0, msg.size)
            verifier.verifySignature(sigBytes)
        } catch (_: Throwable) {
            false
        }
    }

    /**
     * Generates a fresh forward-secret X25519 ephemeral keypair and a 16-byte handshake nonce.
     */
    fun x25519GenerateKeyPair(): Map<String, String> {
        val priv = X25519PrivateKeyParameters(secureRandom)
        val pub = priv.generatePublicKey()
        val nonce = ByteArray(16)
        secureRandom.nextBytes(nonce)
        return mapOf(
            "privateKeyHex" to bytesToHex(priv.encoded),
            "publicKeyB64" to Base64.getEncoder().encodeToString(pub.encoded),
            "nonce16Hex" to bytesToHex(nonce),
            "nonce16B64" to Base64.getEncoder().encodeToString(nonce),
        )
    }

    fun x25519SharedSecret(localPrivHex: String, peerPubB64: String): String {
        val privBytes = hexToBytes(localPrivHex)
        require(privBytes.size == 32) { "X25519 private key must be 32 bytes" }
        val peerBytes = Base64.getDecoder().decode(peerPubB64.trim())
        require(peerBytes.size == 32) { "X25519 peer public key must be 32 bytes" }
        val priv = X25519PrivateKeyParameters(privBytes, 0)
        val pub = X25519PublicKeyParameters(peerBytes, 0)
        val agreement = X25519Agreement()
        agreement.init(priv)
        val shared = ByteArray(agreement.agreementSize)
        agreement.calculateAgreement(pub, shared, 0)
        // Reject all-zero low-order shared secret per RFC 7748 §6.1
        var acc = 0
        for (b in shared) acc = acc or (b.toInt() and 0xff)
        require(acc != 0) { "E2EE_LOW_ORDER_POINT: all-zero X25519 shared secret rejected" }
        return bytesToHex(shared)
    }

    private fun hkdfExpandSha256(prk: ByteArray, info: ByteArray, length: Int): ByteArray {
        require(length in 1..32) { "Single-block HKDF-SHA256 supports 1..32 bytes" }
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(prk, "HmacSHA256"))
        mac.update(info)
        mac.update(0x01.toByte())
        return mac.doFinal().copyOf(length)
    }

    fun hkdfSha256DeriveKeysFromBytes(
        sharedSecret: ByteArray,
        nonceC: ByteArray,
        nonceH: ByteArray,
    ): Map<String, String> {
        require(sharedSecret.size == 32) { "X25519 shared secret must be 32 bytes" }
        val salt = ByteArray(nonceC.size + nonceH.size)
        System.arraycopy(nonceC, 0, salt, 0, nonceC.size)
        System.arraycopy(nonceH, 0, salt, nonceC.size, nonceH.size)

        val extract = Mac.getInstance("HmacSHA256")
        extract.init(SecretKeySpec(salt, "HmacSHA256"))
        val prk = extract.doFinal(sharedSecret)

        val kC2h = hkdfExpandSha256(prk, INFO_C2H.toByteArray(StandardCharsets.UTF_8), 32)
        val kH2c = hkdfExpandSha256(prk, INFO_H2C.toByteArray(StandardCharsets.UTF_8), 32)
        return mapOf(
            "keyC2hHex" to bytesToHex(kC2h),
            "keyH2cHex" to bytesToHex(kH2c),
        )
    }

    fun hkdfSha256DeriveKeys(
        sharedSecretHex: String,
        nonceCHex: String,
        nonceHB64: String,
    ): Map<String, String> {
        val ikm = hexToBytes(sharedSecretHex)
        val nc = hexToBytes(nonceCHex)
        val nh = Base64.getDecoder().decode(nonceHB64.trim())
        return hkdfSha256DeriveKeysFromBytes(ikm, nc, nh)
    }

    fun aes256GcmSeal(
        keyHex: String,
        nonceHex: String,
        aadUtf8: String,
        plaintextUtf8: String,
    ): Map<String, String> {
        val keyBytes = hexToBytes(keyHex)
        require(keyBytes.size == 32) { "AES-256-GCM key must be 32 bytes" }
        val nonce = hexToBytes(nonceHex)
        require(nonce.size == 12) { "AES-256-GCM nonce must be 12 bytes" }

        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(keyBytes, "AES"), GCMParameterSpec(128, nonce))
        cipher.updateAAD(aadUtf8.toByteArray(StandardCharsets.UTF_8))
        val ctWithTag = cipher.doFinal(plaintextUtf8.toByteArray(StandardCharsets.UTF_8))
        return mapOf(
            "nonceB64" to Base64.getEncoder().encodeToString(nonce),
            "ciphertextB64" to Base64.getEncoder().encodeToString(ctWithTag),
        )
    }

    fun aes256GcmOpen(
        keyHex: String,
        expectedNonceHex: String,
        wireNonceB64: String,
        aadUtf8: String,
        ciphertextB64: String,
    ): String {
        val keyBytes = hexToBytes(keyHex)
        require(keyBytes.size == 32) { "AES-256-GCM key must be 32 bytes" }
        val expectedNonce = hexToBytes(expectedNonceHex)
        val wireNonce = Base64.getDecoder().decode(wireNonceB64.trim())
        if (!MessageDigest.isEqual(expectedNonce, wireNonce)) {
            throw SecurityException("E2EE_NONCE_MISMATCH")
        }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(keyBytes, "AES"), GCMParameterSpec(128, expectedNonce))
        cipher.updateAAD(aadUtf8.toByteArray(StandardCharsets.UTF_8))
        val plain = try {
            cipher.doFinal(Base64.getDecoder().decode(ciphertextB64.trim()))
        } catch (err: Throwable) {
            throw SecurityException("E2EE_AUTH_FAILED: ${err.message ?: "AEAD tag verification failed"}", err)
        }
        return String(plain, StandardCharsets.UTF_8)
    }
}
