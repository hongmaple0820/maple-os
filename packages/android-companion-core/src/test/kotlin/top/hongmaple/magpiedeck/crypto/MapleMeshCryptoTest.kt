package top.hongmaple.magpiedeck.crypto

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.File
import java.util.Base64

class MapleMeshCryptoTest {
    private fun loadGoldenVectors(): JSONObject {
        var dir: File? = File(System.getProperty("user.dir") ?: ".").absoluteFile
        for (i in 0..8) {
            val candidate = File(dir, "fixtures/e2ee-golden-vectors.json")
            if (candidate.exists()) {
                return JSONObject(candidate.readText(Charsets.UTF_8))
            }
            dir = dir?.parentFile
            if (dir == null) break
        }
        throw IllegalStateException("Could not locate fixtures/e2ee-golden-vectors.json from ${System.getProperty("user.dir")}")
    }

    @Test
    fun goldenVectorsMatchRustAndNodeByteForByte() {
        val v = loadGoldenVectors()

        // 1. Mailbox ID
        val mailboxId = MapleMeshCrypto.computeMailboxId(v.getString("hostEd25519PubHex"))
        assertEquals(v.getString("expectedMailboxId"), mailboxId)

        // 2. HKDF-SHA256 directional key derivation
        val shared = MapleMeshCrypto.hexToBytes(v.getString("sharedSecretHex"))
        val nonceC = MapleMeshCrypto.hexToBytes(v.getString("nonceCHex"))
        val nonceH = MapleMeshCrypto.hexToBytes(v.getString("nonceHHex"))
        val nonceHB64 = Base64.getEncoder().encodeToString(nonceH)

        val keys = MapleMeshCrypto.hkdfSha256DeriveKeys(
            v.getString("sharedSecretHex"),
            v.getString("nonceCHex"),
            nonceHB64,
        )
        assertEquals(v.getString("expectedKeyC2hHex"), keys["keyC2hHex"])
        assertEquals(v.getString("expectedKeyH2cHex"), keys["keyH2cHex"])

        // 3. C2H AES-256-GCM seal & open (dir prefix 0x43,0x32,0x48,0x01 + seq=1)
        val c2h = v.getJSONObject("c2h")
        val c2hNonceHex = "433248010000000000000001"
        val sealedC2h = MapleMeshCrypto.aes256GcmSeal(
            keys.getValue("keyC2hHex"),
            c2hNonceHex,
            c2h.getString("aadUtf8"),
            c2h.getString("plaintextUtf8"),
        )
        assertEquals(c2h.getString("expectedNonceB64"), sealedC2h["nonceB64"])
        assertEquals(c2h.getString("expectedCiphertextB64"), sealedC2h["ciphertextB64"])

        val openedC2h = MapleMeshCrypto.aes256GcmOpen(
            keys.getValue("keyC2hHex"),
            c2hNonceHex,
            sealedC2h.getValue("nonceB64"),
            c2h.getString("aadUtf8"),
            sealedC2h.getValue("ciphertextB64"),
        )
        assertEquals(c2h.getString("plaintextUtf8"), openedC2h)

        // 4. H2C AES-256-GCM seal & open (dir prefix 0x48,0x32,0x43,0x01 + seq=1)
        val h2c = v.getJSONObject("h2c")
        val h2cNonceHex = "483243010000000000000001"
        val sealedH2c = MapleMeshCrypto.aes256GcmSeal(
            keys.getValue("keyH2cHex"),
            h2cNonceHex,
            h2c.getString("aadUtf8"),
            h2c.getString("plaintextUtf8"),
        )
        assertEquals(h2c.getString("expectedNonceB64"), sealedH2c["nonceB64"])
        assertEquals(h2c.getString("expectedCiphertextB64"), sealedH2c["ciphertextB64"])

        val openedH2c = MapleMeshCrypto.aes256GcmOpen(
            keys.getValue("keyH2cHex"),
            h2cNonceHex,
            sealedH2c.getValue("nonceB64"),
            h2c.getString("aadUtf8"),
            sealedH2c.getValue("ciphertextB64"),
        )
        assertEquals(h2c.getString("plaintextUtf8"), openedH2c)

        // 5. Tamper rejection (1-bit flip)
        val badCt = Base64.getDecoder().decode(sealedC2h.getValue("ciphertextB64"))
        badCt[0] = (badCt[0].toInt() xor 0x01).toByte()
        try {
            MapleMeshCrypto.aes256GcmOpen(
                keys.getValue("keyC2hHex"),
                c2hNonceHex,
                sealedC2h.getValue("nonceB64"),
                c2h.getString("aadUtf8"),
                Base64.getEncoder().encodeToString(badCt),
            )
            fail("Expected tampered ciphertext to fail AEAD authentication")
        } catch (e: SecurityException) {
            assertTrue(e.message.orEmpty().contains("E2EE_AUTH_FAILED"))
        }

        // 6. Nonce mismatch rejection
        try {
            MapleMeshCrypto.aes256GcmOpen(
                keys.getValue("keyC2hHex"),
                "433248010000000000000002",
                sealedC2h.getValue("nonceB64"),
                c2h.getString("aadUtf8"),
                sealedC2h.getValue("ciphertextB64"),
            )
            fail("Expected nonce mismatch to throw")
        } catch (e: SecurityException) {
            assertTrue(e.message.orEmpty().contains("E2EE_NONCE_MISMATCH"))
        }
    }

    @Test
    fun bouncyCastleEd25519AndX25519RoundtripAndTamperRejection() {
        val seedHex = "07".repeat(32)
        val pubHex = MapleMeshCrypto.ed25519PublicKeyFromSeedHex(seedHex)
        assertEquals(64, pubHex.length)

        val msg = "maple-e2ee-v1:init|rs_1|mb_1|mob_1|env_1|eph|nonce"
        val sig = MapleMeshCrypto.signEd25519(seedHex, msg)
        assertTrue(MapleMeshCrypto.verifyEd25519(pubHex, msg, sig))
        assertFalse(MapleMeshCrypto.verifyEd25519(pubHex, "$msg!", sig))

        val kpA = MapleMeshCrypto.x25519GenerateKeyPair()
        val kpB = MapleMeshCrypto.x25519GenerateKeyPair()
        assertNotEquals(kpA["privateKeyHex"], kpB["privateKeyHex"])
        val ssA = MapleMeshCrypto.x25519SharedSecret(kpA.getValue("privateKeyHex"), kpB.getValue("publicKeyB64"))
        val ssB = MapleMeshCrypto.x25519SharedSecret(kpB.getValue("privateKeyHex"), kpA.getValue("publicKeyB64"))
        assertEquals(64, ssA.length)
        assertEquals(ssA, ssB)
    }

    @Test
    fun pinnedWssClientEnforcesTofuPinAndWssOnlyPolicy() {
        val fakeCertDer = "maple-os-self-signed-cert-der-bytes".toByteArray(Charsets.UTF_8)
        val expectedPin = PinnedWssClient.sha256CertHex(fakeCertDer)
        assertEquals(64, expectedPin.length)
        assertTrue(PinnedWssClient.verifyCertificatePin(fakeCertDer, expectedPin))
        assertTrue(PinnedWssClient.verifyCertificatePin(fakeCertDer, expectedPin.uppercase()))
        assertFalse(PinnedWssClient.verifyCertificatePin(fakeCertDer, "0".repeat(64)))

        assertTrue(PinnedWssClient.validateWssUrl("wss://relay.maple-os.top/v1/ws", allowLoopbackWs = false))
        assertFalse(PinnedWssClient.validateWssUrl("ws://192.168.1.50:3479/mesh/v1", allowLoopbackWs = false))
        assertFalse(PinnedWssClient.validateWssUrl("ws://127.0.0.1:3480/v1/ws", allowLoopbackWs = false))
        assertTrue(PinnedWssClient.validateWssUrl("ws://127.0.0.1:3480/v1/ws", allowLoopbackWs = true))
    }
}
