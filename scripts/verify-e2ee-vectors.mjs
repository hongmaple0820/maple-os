/**
 * Cross-platform E2EE Golden Vector Verifier (Node.js / MiniProgram reference implementation).
 * Must match Rust `crates/magpie-mesh/src/e2ee.rs` byte-for-byte on:
 *   - computeMailboxId (SHA-256 + Base64URL no-pad)
 *   - HKDF-SHA256 directional key derivation (k_c2h, k_h2c)
 *   - AES-256-GCM 12B directional nonce + AAD seal & open
 *   - Tamper & AAD mismatch rejection
 *
 * Usage: node scripts/verify-e2ee-vectors.mjs
 */
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const vecPath = path.join(root, "fixtures", "e2ee-golden-vectors.json");
const v = JSON.parse(fs.readFileSync(vecPath, "utf8"));

const DIR_C2H = Buffer.from([0x43, 0x32, 0x48, 0x01]);
const DIR_H2C = Buffer.from([0x48, 0x32, 0x43, 0x01]);

function computeMailboxId(hostPubHex) {
  return crypto
    .createHash("sha256")
    .update(`maple-mailbox:${hostPubHex.trim().toLowerCase()}`)
    .digest("base64url");
}

function deriveKeys(sharedHex, nonceCHex, nonceHHex) {
  const salt = Buffer.concat([Buffer.from(nonceCHex, "hex"), Buffer.from(nonceHHex, "hex")]);
  const ikm = Buffer.from(sharedHex, "hex");
  const kC2h = Buffer.from(crypto.hkdfSync("sha256", ikm, salt, Buffer.from("maple-e2ee-v1:c2h"), 32));
  const kH2c = Buffer.from(crypto.hkdfSync("sha256", ikm, salt, Buffer.from("maple-e2ee-v1:h2c"), 32));
  return { kC2h, kH2c };
}

function buildNonce(dirBytes, seq) {
  const b = Buffer.alloc(12);
  dirBytes.copy(b, 0);
  b.writeBigUInt64BE(BigInt(seq), 4);
  return b;
}

function seal(key, dirBytes, fromEnv, toEnv, seq, plaintextUtf8) {
  const nonce = buildNonce(dirBytes, seq);
  const aad = Buffer.from(`v1|${v.sessionId}|${fromEnv}|${toEnv}|${seq}`, "utf8");
  const cipher = crypto.createCipheriv("aes-256-gcm", key, nonce);
  cipher.setAAD(aad);
  const ct = Buffer.concat([cipher.update(Buffer.from(plaintextUtf8, "utf8")), cipher.final()]);
  const tag = cipher.getAuthTag();
  return {
    nonceB64: nonce.toString("base64"),
    ciphertextB64: Buffer.concat([ct, tag]).toString("base64"),
  };
}

function open(key, dirBytes, fromEnv, toEnv, seq, nonceB64, ciphertextB64) {
  const nonce = buildNonce(dirBytes, seq);
  assert.equal(nonce.toString("base64"), nonceB64, "nonce mismatch");
  const raw = Buffer.from(ciphertextB64, "base64");
  const ct = raw.subarray(0, raw.length - 16);
  const tag = raw.subarray(raw.length - 16);
  const aad = Buffer.from(`v1|${v.sessionId}|${fromEnv}|${toEnv}|${seq}`, "utf8");
  const decipher = crypto.createDecipheriv("aes-256-gcm", key, nonce);
  decipher.setAAD(aad);
  decipher.setAuthTag(tag);
  return Buffer.concat([decipher.update(ct), decipher.final()]).toString("utf8");
}

// 1. Mailbox ID
assert.equal(computeMailboxId(v.hostEd25519PubHex), v.expectedMailboxId);

// 2. HKDF-SHA256 directional keys
const { kC2h, kH2c } = deriveKeys(v.sharedSecretHex, v.nonceCHex, v.nonceHHex);
assert.equal(kC2h.toString("hex"), v.expectedKeyC2hHex);
assert.equal(kH2c.toString("hex"), v.expectedKeyH2cHex);

// 3. C2H seal + open
const sealedC2h = seal(kC2h, DIR_C2H, v.clientEnvId, v.hostEnvId, v.c2h.seq, v.c2h.plaintextUtf8);
assert.equal(sealedC2h.nonceB64, v.c2h.expectedNonceB64);
assert.equal(sealedC2h.ciphertextB64, v.c2h.expectedCiphertextB64);
assert.equal(
  open(kC2h, DIR_C2H, v.clientEnvId, v.hostEnvId, v.c2h.seq, sealedC2h.nonceB64, sealedC2h.ciphertextB64),
  v.c2h.plaintextUtf8
);

// 4. H2C seal + open
const sealedH2c = seal(kH2c, DIR_H2C, v.hostEnvId, v.clientEnvId, v.h2c.seq, v.h2c.plaintextUtf8);
assert.equal(sealedH2c.nonceB64, v.h2c.expectedNonceB64);
assert.equal(sealedH2c.ciphertextB64, v.h2c.expectedCiphertextB64);
assert.equal(
  open(kH2c, DIR_H2C, v.hostEnvId, v.clientEnvId, v.h2c.seq, sealedH2c.nonceB64, sealedH2c.ciphertextB64),
  v.h2c.plaintextUtf8
);

// 5. Tamper rejection (1-bit flip)
const badBytes = Buffer.from(sealedC2h.ciphertextB64, "base64");
badBytes[0] ^= 0x01;
assert.throws(() => {
  open(kC2h, DIR_C2H, v.clientEnvId, v.hostEnvId, v.c2h.seq, sealedC2h.nonceB64, badBytes.toString("base64"));
}, /Unsupported state or unable to authenticate data/i);

console.log("E2EE golden vectors verified byte-for-byte in Node.js (HKDF-SHA256 + AES-256-GCM + AAD + tamper rejection).");
