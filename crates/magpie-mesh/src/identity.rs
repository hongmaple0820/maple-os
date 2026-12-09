use std::fs;
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredMeshIdentity {
    environment_id: String,
    ed25519_seed_hex: String,
}

#[derive(Debug, Clone)]
pub struct MeshIdentity {
    pub environment_id: String,
    pub public_key_hex: String,
    pub tls_pin_sha256: String,
    pub cert_pem: String,
    pub key_pem: String,
    pub cert_der: Vec<u8>,
    signing_key: SigningKey,
}

fn decode_pem_block(pem: &str, begin_marker: &str) -> Result<Vec<u8>, String> {
    let mut in_block = false;
    let mut b64 = String::new();
    for line in pem.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with(begin_marker) {
            in_block = true;
            continue;
        }
        if in_block && trimmed.starts_with("-----END ") {
            break;
        }
        if in_block {
            b64.push_str(trimmed);
        }
    }
    if b64.is_empty() {
        return Err(format!("PEM block `{begin_marker}` not found"));
    }
    STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| format!("decode PEM base64 failed: {e}"))
}

pub fn cert_der_from_pem(pem: &str) -> Result<Vec<u8>, String> {
    decode_pem_block(pem, "-----BEGIN CERTIFICATE-----")
}

pub fn private_key_der_from_pem(pem: &str) -> Result<(Vec<u8>, &'static str), String> {
    if pem.contains("-----BEGIN PRIVATE KEY-----") {
        return Ok((
            decode_pem_block(pem, "-----BEGIN PRIVATE KEY-----")?,
            "pkcs8",
        ));
    }
    if pem.contains("-----BEGIN EC PRIVATE KEY-----") {
        return Ok((
            decode_pem_block(pem, "-----BEGIN EC PRIVATE KEY-----")?,
            "sec1",
        ));
    }
    if pem.contains("-----BEGIN RSA PRIVATE KEY-----") {
        return Ok((
            decode_pem_block(pem, "-----BEGIN RSA PRIVATE KEY-----")?,
            "pkcs1",
        ));
    }
    Err("Unsupported PEM private key format".to_string())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

impl MeshIdentity {
    /// Loads or creates persistent Ed25519 host keys and a Pinned self-signed TLS cert (or `MAGPIE_DECK_TLS_CERT/KEY`).
    pub fn load_or_create(
        deck_home: &Path,
        environment_id: &str,
        extra_sans: &[String],
    ) -> Result<Self, String> {
        fs::create_dir_all(deck_home).map_err(|e| format!("create deck_home failed: {e}"))?;

        let id_path = deck_home.join("mesh-identity.json");
        let signing_key = if id_path.exists() {
            let raw = fs::read_to_string(&id_path)
                .map_err(|e| format!("read mesh-identity.json failed: {e}"))?;
            let stored: StoredMeshIdentity = serde_json::from_str(&raw)
                .map_err(|e| format!("parse mesh-identity.json failed: {e}"))?;
            let seed_bytes = hex::decode(stored.ed25519_seed_hex.trim())
                .map_err(|e| format!("decode ed25519 seed failed: {e}"))?;
            let seed: [u8; 32] = seed_bytes
                .try_into()
                .map_err(|_| "ed25519 seed must be 32 bytes".to_string())?;
            SigningKey::from_bytes(&seed)
        } else {
            let mut seed = [0u8; 32];
            OsRng.fill_bytes(&mut seed);
            let sk = SigningKey::from_bytes(&seed);
            let stored = StoredMeshIdentity {
                environment_id: environment_id.to_string(),
                ed25519_seed_hex: hex::encode(seed),
            };
            let json = serde_json::to_string_pretty(&stored).map_err(|e| e.to_string())?;
            fs::write(&id_path, json).map_err(|e| format!("write mesh-identity.json failed: {e}"))?;
            sk
        };

        let public_key_hex = hex::encode(signing_key.verifying_key().to_bytes());

        // Optional external TLS cert (e.g. `tailscale cert`)
        if let (Ok(cert_file), Ok(key_file)) = (
            std::env::var("MAGPIE_DECK_TLS_CERT"),
            std::env::var("MAGPIE_DECK_TLS_KEY"),
        ) {
            if !cert_file.trim().is_empty() && !key_file.trim().is_empty() {
                let cert_pem = fs::read_to_string(cert_file.trim())
                    .map_err(|e| format!("read MAGPIE_DECK_TLS_CERT failed: {e}"))?;
                let key_pem = fs::read_to_string(key_file.trim())
                    .map_err(|e| format!("read MAGPIE_DECK_TLS_KEY failed: {e}"))?;
                let cert_der = cert_der_from_pem(&cert_pem)?;
                let tls_pin_sha256 = sha256_hex(&cert_der);
                return Ok(Self {
                    environment_id: environment_id.to_string(),
                    public_key_hex,
                    tls_pin_sha256,
                    cert_pem,
                    key_pem,
                    cert_der,
                    signing_key,
                });
            }
        }

        let cert_path = deck_home.join("mesh-tls.pem");
        let key_path = deck_home.join("mesh-tls.key");

        let (cert_pem, key_pem, cert_der) = if cert_path.exists() && key_path.exists() {
            let c = fs::read_to_string(&cert_path).map_err(|e| e.to_string())?;
            let k = fs::read_to_string(&key_path).map_err(|e| e.to_string())?;
            let der = cert_der_from_pem(&c)?;
            (c, k, der)
        } else {
            let mut sans = vec!["localhost".to_string(), "127.0.0.1".to_string()];
            for s in extra_sans {
                let clean = s.trim();
                if !clean.is_empty() && !sans.iter().any(|x| x == clean) {
                    sans.push(clean.to_string());
                }
            }
            let certified = rcgen::generate_simple_self_signed(sans)
                .map_err(|e| format!("generate self-signed TLS cert failed: {e}"))?;
            let c_pem = certified.cert.pem();
            let k_pem = certified.key_pair.serialize_pem();
            let c_der = certified.cert.der().to_vec();
            fs::write(&cert_path, &c_pem).map_err(|e| format!("write mesh-tls.pem failed: {e}"))?;
            fs::write(&key_path, &k_pem).map_err(|e| format!("write mesh-tls.key failed: {e}"))?;
            (c_pem, k_pem, c_der)
        };

        let tls_pin_sha256 = sha256_hex(&cert_der);
        Ok(Self {
            environment_id: environment_id.to_string(),
            public_key_hex,
            tls_pin_sha256,
            cert_pem,
            key_pem,
            cert_der,
            signing_key,
        })
    }

    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.signing_key.sign(message).to_bytes().to_vec()
    }

    pub fn verify_peer_signature(
        public_key_hex: &str,
        message: &[u8],
        signature_bytes: &[u8],
    ) -> Result<(), String> {
        let pk_raw = hex::decode(public_key_hex.trim())
            .map_err(|e| format!("invalid peer publicKeyHex: {e}"))?;
        let pk_arr: [u8; 32] = pk_raw
            .try_into()
            .map_err(|_| "peer publicKeyHex must be 32 bytes".to_string())?;
        let vk = VerifyingKey::from_bytes(&pk_arr)
            .map_err(|e| format!("invalid Ed25519 verifying key: {e}"))?;
        let sig_arr: [u8; 64] = signature_bytes
            .try_into()
            .map_err(|_| "Ed25519 signature must be 64 bytes".to_string())?;
        let sig = Signature::from_bytes(&sig_arr);
        vk.verify_strict(message, &sig)
            .map_err(|e| format!("Ed25519 challenge verification failed: {e}"))
    }
}
