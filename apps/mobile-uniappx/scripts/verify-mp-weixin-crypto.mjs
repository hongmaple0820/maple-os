/**
 * End-to-End Verification for WeChat MiniProgram Pure-JS Crypto Core (`crypto-core.mjs`).
 * Tests against `fixtures/e2ee-golden-vectors.json` byte-for-byte, plus full X25519 + Ed25519
 * handshake, AES-256-GCM AEAD roundtrip, tamper rejection, and nonce mismatch rejection.
 *
 * Usage: node apps/mobile-uniappx/scripts/verify-mp-weixin-crypto.mjs
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  aes256GcmOpen,
  aes256GcmSeal,
  base64ToBytes,
  bytesToBase64,
  bytesToBase64Url,
  computeMailboxId,
  decodeBase64UrlUtf8,
  ed25519PublicKeyFromSeedHex,
  hexToBytes,
  hkdfSha256DeriveKeys,
  signEd25519,
  utf8ToBytes,
  verifyEd25519,
  x25519GenerateKeyPair,
  x25519SharedSecret,
} from "../uni_modules/maple-mesh-crypto/utssdk/mp-weixin/crypto-core.mjs";

const appRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = join(appRoot, "..", "..");
const v = JSON.parse(readFileSync(join(repoRoot, "fixtures", "e2ee-golden-vectors.json"), "utf8"));

// 1. Base64URL UTF-8 decode roundtrip (with CJK characters)
const samplePairJson = JSON.stringify({ hostLabel: "鸿枫工作站", url: "wss://relay.maple-os.top/v1/ws" });
assert.equal(decodeBase64UrlUtf8(bytesToBase64Url(utf8ToBytes(samplePairJson))), samplePairJson);

// 2. Golden Vector: Mailbox ID
assert.equal(computeMailboxId(v.hostEd25519PubHex), v.expectedMailboxId);

// 3. Golden Vector: HKDF-SHA256 directional key derivation
const nonceHB64 = bytesToBase64(hexToBytes(v.nonceHHex));
const keys = hkdfSha256DeriveKeys(v.sharedSecretHex, v.nonceCHex, nonceHB64);
assert.equal(keys.keyC2hHex, v.expectedKeyC2hHex);
assert.equal(keys.keyH2cHex, v.expectedKeyH2cHex);

// 4. Golden Vector: C2H AES-256-GCM seal & open
const c2hNonceHex = "433248010000000000000001";
const sealedC2h = aes256GcmSeal(keys.keyC2hHex, c2hNonceHex, v.c2h.aadUtf8, v.c2h.plaintextUtf8);
assert.equal(sealedC2h.nonceB64, v.c2h.expectedNonceB64);
assert.equal(sealedC2h.ciphertextB64, v.c2h.expectedCiphertextB64);
assert.equal(
  aes256GcmOpen(keys.keyC2hHex, c2hNonceHex, sealedC2h.nonceB64, v.c2h.aadUtf8, sealedC2h.ciphertextB64),
  v.c2h.plaintextUtf8
);

// 5. Golden Vector: H2C AES-256-GCM seal & open
const h2cNonceHex = "483243010000000000000001";
const sealedH2c = aes256GcmSeal(keys.keyH2cHex, h2cNonceHex, v.h2c.aadUtf8, v.h2c.plaintextUtf8);
assert.equal(sealedH2c.nonceB64, v.h2c.expectedNonceB64);
assert.equal(sealedH2c.ciphertextB64, v.h2c.expectedCiphertextB64);
assert.equal(
  aes256GcmOpen(keys.keyH2cHex, h2cNonceHex, sealedH2c.nonceB64, v.h2c.aadUtf8, sealedH2c.ciphertextB64),
  v.h2c.plaintextUtf8
);

// 6. Tamper & Nonce mismatch rejection
const tampered = base64ToBytes(sealedC2h.ciphertextB64);
tampered[0] ^= 0x01;
assert.throws(
  () => aes256GcmOpen(keys.keyC2hHex, c2hNonceHex, sealedC2h.nonceB64, v.c2h.aadUtf8, bytesToBase64(tampered)),
  /E2EE_AUTH_FAILED/
);
assert.throws(
  () => aes256GcmOpen(keys.keyC2hHex, "433248010000000000000002", sealedC2h.nonceB64, v.c2h.aadUtf8, sealedC2h.ciphertextB64),
  /E2EE_NONCE_MISMATCH/
);

// 7. Ed25519 sign/verify + X25519 two-party ECDH + full simulated handshake
const clientSeed = "0a".repeat(32);
const hostSeed = "0b".repeat(32);
const clientPub = ed25519PublicKeyFromSeedHex(clientSeed);
const hostPub = ed25519PublicKeyFromSeedHex(hostSeed);
assert.equal(clientPub.length, 64);
assert.equal(hostPub.length, 64);

const kpClient = x25519GenerateKeyPair();
const kpHost = x25519GenerateKeyPair();
const initPayload = `maple-e2ee-v1:init|rs_wx_1|${computeMailboxId(hostPub)}|mob_wx|env_pc|${kpClient.publicKeyB64}|${kpClient.nonce16B64}`;
const initSig = signEd25519(clientSeed, initPayload);
assert.equal(verifyEd25519(clientPub, initPayload, initSig), true);
assert.equal(verifyEd25519(clientPub, initPayload + "x", initSig), false);

const ssClient = x25519SharedSecret(kpClient.privateKeyHex, kpHost.publicKeyB64);
const ssHost = x25519SharedSecret(kpHost.privateKeyHex, kpClient.publicKeyB64);
assert.equal(ssClient, ssHost);

const derivedC = hkdfSha256DeriveKeys(ssClient, kpClient.nonce16Hex, kpHost.nonce16B64);
const derivedH = hkdfSha256DeriveKeys(ssHost, kpClient.nonce16Hex, kpHost.nonce16B64);
assert.deepEqual(derivedC, derivedH);

const secretMsg = JSON.stringify({ type: "decide-ask", askId: "ask_wx_9", action: "allow-once" });
const aad = "v1|rs_wx_1|mob_wx|env_pc|1";
const sealedLive = aes256GcmSeal(derivedC.keyC2hHex, c2hNonceHex, aad, secretMsg);
const openedLive = aes256GcmOpen(derivedH.keyC2hHex, c2hNonceHex, sealedLive.nonceB64, aad, sealedLive.ciphertextB64);
assert.equal(openedLive, secretMsg);

console.log("WeChat MiniProgram (@noble/*) crypto-core verified OK: golden vectors byte-for-byte + Ed25519 + X25519 + AES-256-GCM + tamper/nonce guards.");
