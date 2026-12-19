/**
 * Pure JavaScript Zero-Trust E2EE Crypto Core for WeChat MiniProgram (`mp-weixin`) & Node.js.
 *
 * Uses audited pure-JS `@noble/curves`, `@noble/hashes`, and `@noble/ciphers` with zero
 * `node:crypto`, zero `Buffer`, and zero `atob/btoa` dependency so it executes identically
 * inside WeChat MiniProgram JS runtimes and Node.js automated test suites.
 *
 * Byte-for-byte aligned with:
 * - Rust: `crates/magpie-mesh/src/e2ee.rs`
 * - Android Kotlin: `packages/android-companion-core/.../crypto/MapleMeshCrypto.kt`
 * - Vectors: `fixtures/e2ee-golden-vectors.json`
 */

import { ed25519, x25519 } from "@noble/curves/ed25519.js";
import { sha256 } from "@noble/hashes/sha2.js";
import { hkdf } from "@noble/hashes/hkdf.js";
import { gcm } from "@noble/ciphers/aes.js";

const B64_ALPHA = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_REV = new Int16Array(128).fill(-1);
for (let i = 0; i < B64_ALPHA.length; i++) {
  B64_REV[B64_ALPHA.charCodeAt(i)] = i;
}

const INFO_C2H_BYTES = utf8ToBytes("maple-e2ee-v1:c2h");
const INFO_H2C_BYTES = utf8ToBytes("maple-e2ee-v1:h2c");

export function utf8ToBytes(str) {
  if (typeof TextEncoder !== "undefined") {
    return new TextEncoder().encode(str);
  }
  const out = [];
  for (let i = 0; i < str.length; i++) {
    let code = str.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff && i + 1 < str.length) {
      const low = str.charCodeAt(++i);
      code = 0x10000 + (((code - 0xd800) << 10) | (low - 0xdc00));
    }
    if (code < 0x80) {
      out.push(code);
    } else if (code < 0x800) {
      out.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
    } else if (code < 0x10000) {
      out.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
    } else {
      out.push(
        0xf0 | (code >> 18),
        0x80 | ((code >> 12) & 0x3f),
        0x80 | ((code >> 6) & 0x3f),
        0x80 | (code & 0x3f)
      );
    }
  }
  return new Uint8Array(out);
}

export function bytesToUtf8(bytes) {
  if (typeof TextDecoder !== "undefined") {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  }
  let out = "";
  let i = 0;
  while (i < bytes.length) {
    const b0 = bytes[i++];
    if (b0 < 0x80) {
      out += String.fromCharCode(b0);
    } else if ((b0 & 0xe0) === 0xc0) {
      const b1 = bytes[i++];
      out += String.fromCharCode(((b0 & 0x1f) << 6) | (b1 & 0x3f));
    } else if ((b0 & 0xf0) === 0xe0) {
      const b1 = bytes[i++];
      const b2 = bytes[i++];
      out += String.fromCharCode(((b0 & 0x0f) << 12) | ((b1 & 0x3f) << 6) | (b2 & 0x3f));
    } else {
      const b1 = bytes[i++];
      const b2 = bytes[i++];
      const b3 = bytes[i++];
      const cp = (((b0 & 0x07) << 18) | ((b1 & 0x3f) << 12) | ((b2 & 0x3f) << 6) | (b3 & 0x3f)) - 0x10000;
      out += String.fromCharCode(0xd800 + (cp >> 10), 0xdc00 + (cp & 0x3ff));
    }
  }
  return out;
}

export function hexToBytes(hex) {
  const clean = hex.trim();
  if (clean.length % 2 !== 0) {
    throw new Error("Hex string length must be even");
  }
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i++) {
    const v = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
    if (Number.isNaN(v)) throw new Error("Invalid hex character");
    out[i] = v;
  }
  return out;
}

export function bytesToHex(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; i++) {
    out += bytes[i].toString(16).padStart(2, "0");
  }
  return out;
}

export function bytesToBase64(bytes) {
  let out = "";
  let i = 0;
  for (; i + 2 < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | (bytes[i + 1] << 8) | bytes[i + 2];
    out +=
      B64_ALPHA[(n >> 18) & 63] +
      B64_ALPHA[(n >> 12) & 63] +
      B64_ALPHA[(n >> 6) & 63] +
      B64_ALPHA[n & 63];
  }
  const rem = bytes.length - i;
  if (rem === 1) {
    const n = bytes[i] << 16;
    out += B64_ALPHA[(n >> 18) & 63] + B64_ALPHA[(n >> 12) & 63] + "==";
  } else if (rem === 2) {
    const n = (bytes[i] << 16) | (bytes[i + 1] << 8);
    out +=
      B64_ALPHA[(n >> 18) & 63] +
      B64_ALPHA[(n >> 12) & 63] +
      B64_ALPHA[(n >> 6) & 63] +
      "=";
  }
  return out;
}

export function bytesToBase64Url(bytes) {
  return bytesToBase64(bytes).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function base64ToBytes(b64) {
  const clean = b64.trim().replace(/-/g, "+").replace(/_/g, "/").replace(/\s+/g, "");
  const padLen = clean.endsWith("==") ? 2 : clean.endsWith("=") ? 1 : 0;
  const padded = clean.length % 4 === 0 ? clean : clean + "===".slice((clean.length + 3) % 4);
  const actualPad = padLen > 0 ? padLen : padded.length - clean.length;
  const outLen = (padded.length / 4) * 3 - actualPad;
  const out = new Uint8Array(outLen);
  let p = 0;
  for (let i = 0; i < padded.length; i += 4) {
    const c0 = B64_REV[padded.charCodeAt(i)];
    const c1 = B64_REV[padded.charCodeAt(i + 1)];
    const c2 = padded[i + 2] === "=" ? 0 : B64_REV[padded.charCodeAt(i + 2)];
    const c3 = padded[i + 3] === "=" ? 0 : B64_REV[padded.charCodeAt(i + 3)];
    if (c0 < 0 || c1 < 0 || c2 < 0 || c3 < 0) {
      throw new Error("Invalid base64 character");
    }
    const n = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
    if (p < outLen) out[p++] = (n >> 16) & 0xff;
    if (p < outLen) out[p++] = (n >> 8) & 0xff;
    if (p < outLen) out[p++] = n & 0xff;
  }
  return out;
}

function secureRandomBytes(length) {
  const buf = new Uint8Array(length);
  if (typeof globalThis !== "undefined" && globalThis.crypto && typeof globalThis.crypto.getRandomValues === "function") {
    globalThis.crypto.getRandomValues(buf);
    return buf;
  }
  if (typeof wx !== "undefined" && typeof wx.getRandomValues === "function") {
    const res = wx.getRandomValues({ length });
    if (res && res.randomValues) {
      return new Uint8Array(res.randomValues);
    }
  }
  throw new Error("CSPRNG_UNAVAILABLE: neither crypto.getRandomValues nor wx.getRandomValues is available");
}

function constantTimeEqual(a, b) {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a[i] ^ b[i];
  }
  return diff === 0;
}

export function decodeBase64UrlUtf8(b64url) {
  return bytesToUtf8(base64ToBytes(b64url));
}

export function computeMailboxId(hostEd25519PubHex) {
  const input = utf8ToBytes(`maple-mailbox:${hostEd25519PubHex.trim().toLowerCase()}`);
  return bytesToBase64Url(sha256(input));
}

export function ed25519PublicKeyFromSeedHex(seedHex) {
  const seed = hexToBytes(seedHex);
  if (seed.length !== 32) throw new Error("Ed25519 seed must be 32 bytes");
  return bytesToHex(ed25519.getPublicKey(seed));
}

export function signEd25519(seedHex, payloadUtf8) {
  const seed = hexToBytes(seedHex);
  if (seed.length !== 32) throw new Error("Ed25519 seed must be 32 bytes");
  const sig = ed25519.sign(utf8ToBytes(payloadUtf8), seed);
  return bytesToBase64(sig);
}

export function verifyEd25519(pubHex, payloadUtf8, sigB64) {
  try {
    const pub = hexToBytes(pubHex);
    const sig = base64ToBytes(sigB64);
    if (pub.length !== 32 || sig.length !== 64) return false;
    return ed25519.verify(sig, utf8ToBytes(payloadUtf8), pub);
  } catch {
    return false;
  }
}

export function x25519GenerateKeyPair() {
  const priv = secureRandomBytes(32);
  const pub = x25519.getPublicKey(priv);
  const nonce = secureRandomBytes(16);
  return {
    privateKeyHex: bytesToHex(priv),
    publicKeyB64: bytesToBase64(pub),
    nonce16Hex: bytesToHex(nonce),
    nonce16B64: bytesToBase64(nonce),
  };
}

export function x25519SharedSecret(localPrivHex, peerPubB64) {
  const priv = hexToBytes(localPrivHex);
  const peerPub = base64ToBytes(peerPubB64);
  if (priv.length !== 32 || peerPub.length !== 32) {
    throw new Error("X25519 keys must be 32 bytes");
  }
  const shared = x25519.getSharedSecret(priv, peerPub);
  let acc = 0;
  for (let i = 0; i < shared.length; i++) acc |= shared[i];
  if (acc === 0) {
    throw new Error("E2EE_LOW_ORDER_POINT: all-zero X25519 shared secret rejected");
  }
  return bytesToHex(shared);
}

export function hkdfSha256DeriveKeys(sharedSecretHex, nonceCHex, nonceHB64) {
  const ikm = hexToBytes(sharedSecretHex);
  if (ikm.length !== 32) throw new Error("X25519 shared secret must be 32 bytes");
  const nc = hexToBytes(nonceCHex);
  const nh = base64ToBytes(nonceHB64);
  const salt = new Uint8Array(nc.length + nh.length);
  salt.set(nc, 0);
  salt.set(nh, nc.length);

  const kC2h = hkdf(sha256, ikm, salt, INFO_C2H_BYTES, 32);
  const kH2c = hkdf(sha256, ikm, salt, INFO_H2C_BYTES, 32);
  return {
    keyC2hHex: bytesToHex(kC2h),
    keyH2cHex: bytesToHex(kH2c),
  };
}

export function aes256GcmSeal(keyHex, nonceHex, aadUtf8, plaintextUtf8) {
  const key = hexToBytes(keyHex);
  const nonce = hexToBytes(nonceHex);
  if (key.length !== 32) throw new Error("AES-256-GCM key must be 32 bytes");
  if (nonce.length !== 12) throw new Error("AES-256-GCM nonce must be 12 bytes");
  const cipher = gcm(key, nonce, utf8ToBytes(aadUtf8));
  const ctWithTag = cipher.encrypt(utf8ToBytes(plaintextUtf8));
  return {
    nonceB64: bytesToBase64(nonce),
    ciphertextB64: bytesToBase64(ctWithTag),
  };
}

export function aes256GcmOpen(keyHex, expectedNonceHex, wireNonceB64, aadUtf8, ciphertextB64) {
  const key = hexToBytes(keyHex);
  const expectedNonce = hexToBytes(expectedNonceHex);
  const wireNonce = base64ToBytes(wireNonceB64);
  if (key.length !== 32) throw new Error("AES-256-GCM key must be 32 bytes");
  if (!constantTimeEqual(expectedNonce, wireNonce)) {
    throw new Error("E2EE_NONCE_MISMATCH");
  }
  const cipher = gcm(key, expectedNonce, utf8ToBytes(aadUtf8));
  try {
    const plain = cipher.decrypt(base64ToBytes(ciphertextB64));
    return bytesToUtf8(plain);
  } catch (err) {
    throw new Error(`E2EE_AUTH_FAILED: ${err instanceof Error ? err.message : String(err)}`);
  }
}
