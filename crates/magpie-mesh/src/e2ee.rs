//! Zero-Trust End-to-End Encryption (E2EE) handshake & AEAD envelope layer for MapleOS Relay.
//!
//! Cipher suite (aligned across Rust PC, Android Kotlin, iOS Swift CryptoKit, and WeChat MiniProgram JS):
//! - Identity & MITM protection: Ed25519 long-term host/client keys (from `MeshIdentity`)
//! - Forward-secret key agreement: Ephemeral X25519 ECDH (`ring::agreement::X25519`)
//! - Key derivation: HKDF-SHA256 -> directional 32-byte keys (`k_c2h`, `k_h2c`)
//! - Authenticated encryption: AES-256-GCM with 12-byte deterministic directional nonce (`4B dir || 8B seq_be`)
//! - Associated data (AAD): `v1|<sessionId>|<fromEnvId>|<toEnvId>|<seq>`
//! - Anti-replay: strictly monotonic inbound sequence counter per session

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{self, EphemeralPrivateKey, UnparsedPublicKey};
use ring::hkdf;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::identity::MeshIdentity;
use crate::protocol::MeshWireMessage;

pub const E2EE_PROTOCOL_VERSION: u8 = 1;
const INFO_C2H: &[u8] = b"maple-e2ee-v1:c2h";
const INFO_H2C: &[u8] = b"maple-e2ee-v1:h2c";
const DIR_PREFIX_C2H: [u8; 4] = [0x43, 0x32, 0x48, 0x01]; // "C2H\x01"
const DIR_PREFIX_H2C: [u8; 4] = [0x48, 0x32, 0x43, 0x01]; // "H2C\x01"
const MAX_ENVELOPE_PLAINTEXT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum E2eeRole {
    Client,
    Host,
}

/// Computes the privacy-preserving mailbox identifier derived from the host's Ed25519 public key.
/// `Base64URL_NoPad(SHA256("maple-mailbox:" || lower_hex(host_ed25519_pub)))`
pub fn compute_mailbox_id(host_ed25519_pub_hex: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"maple-mailbox:");
    hasher.update(host_ed25519_pub_hex.trim().to_ascii_lowercase().as_bytes());
    let digest = hasher.finalize();
    URL_SAFE_NO_PAD.encode(digest)
}

/// Builds the canonical 12-byte AES-256-GCM nonce: `4-byte direction prefix || 8-byte big-endian seq`.
pub fn build_nonce(sender_role: E2eeRole, seq: u64) -> [u8; 12] {
    let prefix = match sender_role {
        E2eeRole::Client => DIR_PREFIX_C2H,
        E2eeRole::Host => DIR_PREFIX_H2C,
    };
    let mut nonce = [0u8; 12];
    nonce[..4].copy_from_slice(&prefix);
    nonce[4..12].copy_from_slice(&seq.to_be_bytes());
    nonce
}

/// Builds canonical AEAD Associated Data binding version, session, routing endpoints, and sequence.
pub fn build_aad(
    version: u8,
    session_id: &str,
    from_env_id: &str,
    to_env_id: &str,
    seq: u64,
) -> Vec<u8> {
    format!("v{version}|{session_id}|{from_env_id}|{to_env_id}|{seq}").into_bytes()
}

struct KeyLen(usize);

impl hkdf::KeyType for KeyLen {
    fn len(&self) -> usize {
        self.0
    }
}

/// Derives `(k_c2h, k_h2c)` 32-byte AES-256-GCM keys via HKDF-SHA256 from the X25519 shared secret.
pub fn derive_direction_keys(
    shared_secret: &[u8],
    nonce_c: &[u8],
    nonce_h: &[u8],
) -> Result<([u8; 32], [u8; 32]), String> {
    if shared_secret.len() != 32 {
        return Err("X25519 shared secret must be 32 bytes".to_string());
    }
    let mut salt_buf = Vec::with_capacity(nonce_c.len() + nonce_h.len());
    salt_buf.extend_from_slice(nonce_c);
    salt_buf.extend_from_slice(nonce_h);

    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt_buf);
    let prk = salt.extract(shared_secret);

    let mut k_c2h = [0u8; 32];
    prk.expand(&[INFO_C2H], KeyLen(32))
        .map_err(|_| "HKDF expand c2h failed".to_string())?
        .fill(&mut k_c2h)
        .map_err(|_| "HKDF fill c2h failed".to_string())?;

    let mut k_h2c = [0u8; 32];
    prk.expand(&[INFO_H2C], KeyLen(32))
        .map_err(|_| "HKDF expand h2c failed".to_string())?
        .fill(&mut k_h2c)
        .map_err(|_| "HKDF fill h2c failed".to_string())?;

    Ok((k_c2h, k_h2c))
}

fn handshake_init_sig_payload(
    session_id: &str,
    mailbox_id: &str,
    client_env_id: &str,
    host_env_id: &str,
    client_eph_pub_b64: &str,
    nonce_c_b64: &str,
) -> Vec<u8> {
    format!(
        "maple-e2ee-v1:init|{session_id}|{mailbox_id}|{client_env_id}|{host_env_id}|{client_eph_pub_b64}|{nonce_c_b64}"
    )
    .into_bytes()
}

struct HandshakeAcceptSigFields<'a> {
    session_id: &'a str,
    mailbox_id: &'a str,
    host_env_id: &'a str,
    client_env_id: &'a str,
    host_eph_pub_b64: &'a str,
    client_eph_pub_b64: &'a str,
    nonce_c_b64: &'a str,
    nonce_h_b64: &'a str,
}

fn handshake_accept_sig_payload(fields: HandshakeAcceptSigFields<'_>) -> Vec<u8> {
    let HandshakeAcceptSigFields {
        session_id,
        mailbox_id,
        host_env_id,
        client_env_id,
        host_eph_pub_b64,
        client_eph_pub_b64,
        nonce_c_b64,
        nonce_h_b64,
    } = fields;
    format!(
        "maple-e2ee-v1:accept|{session_id}|{mailbox_id}|{host_env_id}|{client_env_id}|{host_eph_pub_b64}|{client_eph_pub_b64}|{nonce_c_b64}|{nonce_h_b64}"
    )
    .into_bytes()
}

/// Canonical payload signed by a node when registering its mailbox/session with `maple-relay`.
pub fn relay_register_sig_payload(
    mailbox_id: &str,
    env_id: &str,
    ts: u64,
    role: &str,
) -> Vec<u8> {
    format!("{mailbox_id}:{env_id}:{ts}:{role}").into_bytes()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct E2eeHandshakeInit {
    pub v: u8,
    pub session_id: String,
    pub mailbox_id: String,
    pub from_env_id: String,
    pub to_env_id: String,
    pub client_pub_hex: String,
    pub client_eph_pub_b64: String,
    pub nonce_c_b64: String,
    pub sig_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct E2eeHandshakeAccept {
    pub v: u8,
    pub session_id: String,
    pub mailbox_id: String,
    pub from_env_id: String,
    pub to_env_id: String,
    pub host_pub_hex: String,
    pub host_eph_pub_b64: String,
    pub nonce_h_b64: String,
    pub sig_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RelayEnvelope {
    pub v: u8,
    pub mailbox_id: String,
    pub session_id: String,
    pub from_env_id: String,
    pub to_env_id: String,
    pub seq: u64,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

/// Outer wire protocol exchanged with `maple-relay` WebSocket server.
/// The relay only inspects routing metadata (`mailboxId`, `fromEnvId`, `toEnvId`) and never
/// sees inner `MeshWireMessage` plaintexts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum RelayWireFrame {
    Register {
        role: String, // "host" | "client"
        mailbox_id: String,
        env_id: String,
        pub_key_hex: String,
        ts: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relay_token: Option<String>,
        sig_b64: String,
    },
    Registered {
        mailbox_id: String,
        env_id: String,
        role: String,
        host_online: bool,
    },
    HandshakeInit {
        payload: E2eeHandshakeInit,
    },
    HandshakeAccept {
        payload: E2eeHandshakeAccept,
    },
    Envelope {
        #[serde(flatten)]
        envelope: RelayEnvelope,
    },
    PeerStatus {
        mailbox_id: String,
        host_online: bool,
    },
    Error {
        code: String,
        message: String,
    },
    Ping {
        ts: u64,
    },
    Pong {
        ts: u64,
    },
}

/// Pending client-side X25519 ephemeral state awaiting `E2eeHandshakeAccept` from the host.
pub struct E2eePendingClient {
    session_id: String,
    mailbox_id: String,
    client_env_id: String,
    host_env_id: String,
    expected_host_pub_hex: String,
    client_eph_pub_b64: String,
    nonce_c: [u8; 16],
    nonce_c_b64: String,
    eph_priv: EphemeralPrivateKey,
}

/// Established directional AES-256-GCM E2EE session with strict anti-replay tracking.
pub struct E2eeSession {
    role: E2eeRole,
    session_id: String,
    mailbox_id: String,
    local_env_id: String,
    peer_env_id: String,
    tx_key: [u8; 32],
    rx_key: [u8; 32],
    next_tx_seq: u64,
    last_rx_seq: u64,
}

impl E2eePendingClient {
    /// Initiates a new forward-secret X25519 handshake signed by the client's Ed25519 identity.
    pub fn start(
        client_identity: &MeshIdentity,
        host_env_id: &str,
        expected_host_pub_hex: &str,
        session_id: String,
    ) -> Result<(Self, E2eeHandshakeInit), String> {
        let rng = SystemRandom::new();
        let eph_priv = EphemeralPrivateKey::generate(&agreement::X25519, &rng)
            .map_err(|_| "failed generating X25519 ephemeral key".to_string())?;
        let eph_pub = eph_priv
            .compute_public_key()
            .map_err(|_| "failed computing X25519 public key".to_string())?;
        let client_eph_pub_b64 = STANDARD.encode(eph_pub.as_ref());

        let mut nonce_c = [0u8; 16];
        rng.fill(&mut nonce_c)
            .map_err(|_| "failed generating client nonce".to_string())?;
        let nonce_c_b64 = STANDARD.encode(nonce_c);

        let mailbox_id = compute_mailbox_id(expected_host_pub_hex);
        let sig_payload = handshake_init_sig_payload(
            &session_id,
            &mailbox_id,
            &client_identity.environment_id,
            host_env_id,
            &client_eph_pub_b64,
            &nonce_c_b64,
        );
        let sig_b64 = STANDARD.encode(client_identity.sign(&sig_payload));

        let init = E2eeHandshakeInit {
            v: E2EE_PROTOCOL_VERSION,
            session_id: session_id.clone(),
            mailbox_id: mailbox_id.clone(),
            from_env_id: client_identity.environment_id.clone(),
            to_env_id: host_env_id.to_string(),
            client_pub_hex: client_identity.public_key_hex.clone(),
            client_eph_pub_b64: client_eph_pub_b64.clone(),
            nonce_c_b64: nonce_c_b64.clone(),
            sig_b64,
        };

        let pending = Self {
            session_id,
            mailbox_id,
            client_env_id: client_identity.environment_id.clone(),
            host_env_id: host_env_id.to_string(),
            expected_host_pub_hex: expected_host_pub_hex.trim().to_ascii_lowercase(),
            client_eph_pub_b64,
            nonce_c,
            nonce_c_b64,
            eph_priv,
        };
        Ok((pending, init))
    }

    /// Verifies the host's Ed25519-signed `E2eeHandshakeAccept` (blocking relay MITM)
    /// and derives the established `E2eeSession`.
    pub fn finish(self, accept: &E2eeHandshakeAccept) -> Result<E2eeSession, String> {
        if accept.v != E2EE_PROTOCOL_VERSION {
            return Err(format!("unsupported E2EE version {}", accept.v));
        }
        if accept.session_id != self.session_id || accept.mailbox_id != self.mailbox_id {
            return Err("E2EE handshake sessionId or mailboxId mismatch".to_string());
        }
        if accept.from_env_id != self.host_env_id || accept.to_env_id != self.client_env_id {
            return Err("E2EE handshake endpoint envId mismatch".to_string());
        }
        if accept.host_pub_hex.trim().to_ascii_lowercase() != self.expected_host_pub_hex {
            return Err("E2EE_SIG_MISMATCH: host public key does not match trusted peer".to_string());
        }

        let sig_bytes = STANDARD
            .decode(accept.sig_b64.as_bytes())
            .map_err(|e| format!("invalid accept sigB64: {e}"))?;
        let sig_payload = handshake_accept_sig_payload(HandshakeAcceptSigFields {
            session_id: &self.session_id,
            mailbox_id: &self.mailbox_id,
            host_env_id: &self.host_env_id,
            client_env_id: &self.client_env_id,
            host_eph_pub_b64: &accept.host_eph_pub_b64,
            client_eph_pub_b64: &self.client_eph_pub_b64,
            nonce_c_b64: &self.nonce_c_b64,
            nonce_h_b64: &accept.nonce_h_b64,
        });
        MeshIdentity::verify_peer_signature(&self.expected_host_pub_hex, &sig_payload, &sig_bytes)
            .map_err(|e| format!("E2EE_SIG_MISMATCH: {e}"))?;

        let host_eph_pub = STANDARD
            .decode(accept.host_eph_pub_b64.as_bytes())
            .map_err(|e| format!("invalid hostEphPubB64: {e}"))?;
        let nonce_h = STANDARD
            .decode(accept.nonce_h_b64.as_bytes())
            .map_err(|e| format!("invalid nonceHB64: {e}"))?;
        if nonce_h.len() != 16 {
            return Err("host nonce must be 16 bytes".to_string());
        }

        let peer_pub = UnparsedPublicKey::new(&agreement::X25519, &host_eph_pub);
        let shared = agreement::agree_ephemeral(self.eph_priv, &peer_pub, |secret| {
            let mut out = [0u8; 32];
            if secret.len() == 32 {
                out.copy_from_slice(secret);
                Ok(out)
            } else {
                Err("unexpected X25519 shared secret length".to_string())
            }
        })
        .map_err(|_| "X25519 key agreement failed".to_string())??;

        E2eeSession::from_shared_secret(
            E2eeRole::Client,
            self.session_id,
            self.mailbox_id,
            self.client_env_id,
            self.host_env_id,
            &shared,
            &self.nonce_c,
            &nonce_h,
        )
    }
}

impl E2eeSession {
    /// Host-side responder: verifies client's Ed25519 signature against `expected_client_pub_hex`,
    /// completes X25519 ECDH, signs `E2eeHandshakeAccept`, and returns `(session, accept)`.
    pub fn accept_handshake(
        host_identity: &MeshIdentity,
        expected_client_pub_hex: &str,
        init: &E2eeHandshakeInit,
    ) -> Result<(Self, E2eeHandshakeAccept), String> {
        if init.v != E2EE_PROTOCOL_VERSION {
            return Err(format!("unsupported E2EE version {}", init.v));
        }
        let expected_mailbox = compute_mailbox_id(&host_identity.public_key_hex);
        if init.mailbox_id != expected_mailbox || init.to_env_id != host_identity.environment_id {
            return Err("E2EE handshake target mailbox or host envId mismatch".to_string());
        }
        let clean_expected = expected_client_pub_hex.trim().to_ascii_lowercase();
        if init.client_pub_hex.trim().to_ascii_lowercase() != clean_expected {
            return Err("E2EE_SIG_MISMATCH: client public key does not match trusted peer".to_string());
        }

        let sig_bytes = STANDARD
            .decode(init.sig_b64.as_bytes())
            .map_err(|e| format!("invalid init sigB64: {e}"))?;
        let sig_payload = handshake_init_sig_payload(
            &init.session_id,
            &init.mailbox_id,
            &init.from_env_id,
            &init.to_env_id,
            &init.client_eph_pub_b64,
            &init.nonce_c_b64,
        );
        MeshIdentity::verify_peer_signature(&clean_expected, &sig_payload, &sig_bytes)
            .map_err(|e| format!("E2EE_SIG_MISMATCH: {e}"))?;

        let client_eph_pub = STANDARD
            .decode(init.client_eph_pub_b64.as_bytes())
            .map_err(|e| format!("invalid clientEphPubB64: {e}"))?;
        let nonce_c = STANDARD
            .decode(init.nonce_c_b64.as_bytes())
            .map_err(|e| format!("invalid nonceCB64: {e}"))?;
        if nonce_c.len() != 16 {
            return Err("client nonce must be 16 bytes".to_string());
        }

        let rng = SystemRandom::new();
        let eph_priv = EphemeralPrivateKey::generate(&agreement::X25519, &rng)
            .map_err(|_| "failed generating host X25519 key".to_string())?;
        let eph_pub = eph_priv
            .compute_public_key()
            .map_err(|_| "failed computing host X25519 public key".to_string())?;
        let host_eph_pub_b64 = STANDARD.encode(eph_pub.as_ref());

        let mut nonce_h = [0u8; 16];
        rng.fill(&mut nonce_h)
            .map_err(|_| "failed generating host nonce".to_string())?;
        let nonce_h_b64 = STANDARD.encode(nonce_h);

        let peer_pub = UnparsedPublicKey::new(&agreement::X25519, &client_eph_pub);
        let shared = agreement::agree_ephemeral(eph_priv, &peer_pub, |secret| {
            let mut out = [0u8; 32];
            if secret.len() == 32 {
                out.copy_from_slice(secret);
                Ok(out)
            } else {
                Err("unexpected X25519 shared secret length".to_string())
            }
        })
        .map_err(|_| "X25519 key agreement failed".to_string())??;

        let accept_sig_payload = handshake_accept_sig_payload(HandshakeAcceptSigFields {
            session_id: &init.session_id,
            mailbox_id: &init.mailbox_id,
            host_env_id: &host_identity.environment_id,
            client_env_id: &init.from_env_id,
            host_eph_pub_b64: &host_eph_pub_b64,
            client_eph_pub_b64: &init.client_eph_pub_b64,
            nonce_c_b64: &init.nonce_c_b64,
            nonce_h_b64: &nonce_h_b64,
        });
        let accept_sig_b64 = STANDARD.encode(host_identity.sign(&accept_sig_payload));

        let accept = E2eeHandshakeAccept {
            v: E2EE_PROTOCOL_VERSION,
            session_id: init.session_id.clone(),
            mailbox_id: init.mailbox_id.clone(),
            from_env_id: host_identity.environment_id.clone(),
            to_env_id: init.from_env_id.clone(),
            host_pub_hex: host_identity.public_key_hex.clone(),
            host_eph_pub_b64,
            nonce_h_b64,
            sig_b64: accept_sig_b64,
        };

        let session = Self::from_shared_secret(
            E2eeRole::Host,
            init.session_id.clone(),
            init.mailbox_id.clone(),
            host_identity.environment_id.clone(),
            init.from_env_id.clone(),
            &shared,
            &nonce_c,
            &nonce_h,
        )?;
        Ok((session, accept))
    }

    /// Deterministic constructor from a 32-byte shared secret and handshake nonces
    /// (used both after ECDH and by cross-platform golden vector tests).
    #[allow(clippy::too_many_arguments)]
    pub fn from_shared_secret(
        role: E2eeRole,
        session_id: String,
        mailbox_id: String,
        local_env_id: String,
        peer_env_id: String,
        shared_secret: &[u8; 32],
        nonce_c: &[u8],
        nonce_h: &[u8],
    ) -> Result<Self, String> {
        let (k_c2h, k_h2c) = derive_direction_keys(shared_secret, nonce_c, nonce_h)?;
        let (tx_key, rx_key) = match role {
            E2eeRole::Client => (k_c2h, k_h2c),
            E2eeRole::Host => (k_h2c, k_c2h),
        };
        Ok(Self {
            role,
            session_id,
            mailbox_id,
            local_env_id,
            peer_env_id,
            tx_key,
            rx_key,
            next_tx_seq: 1,
            last_rx_seq: 0,
        })
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn mailbox_id(&self) -> &str {
        &self.mailbox_id
    }

    pub fn role(&self) -> E2eeRole {
        self.role
    }

    pub fn next_tx_seq(&self) -> u64 {
        self.next_tx_seq
    }

    pub fn last_rx_seq(&self) -> u64 {
        self.last_rx_seq
    }

    /// Encrypts raw plaintext bytes into a `RelayEnvelope` with monotonic sequence and AEAD AAD.
    pub fn seal_bytes(&mut self, plaintext: &[u8]) -> Result<RelayEnvelope, String> {
        if plaintext.len() > MAX_ENVELOPE_PLAINTEXT_BYTES {
            return Err("E2EE plaintext exceeds 2 MiB budget".to_string());
        }
        let seq = self.next_tx_seq;
        self.next_tx_seq = self
            .next_tx_seq
            .checked_add(1)
            .ok_or_else(|| "E2EE tx sequence overflow".to_string())?;

        let nonce_bytes = build_nonce(self.role, seq);
        let aad_bytes = build_aad(
            E2EE_PROTOCOL_VERSION,
            &self.session_id,
            &self.local_env_id,
            &self.peer_env_id,
            seq,
        );

        let unbound = UnboundKey::new(&aead::AES_256_GCM, &self.tx_key)
            .map_err(|_| "invalid AES-256-GCM key".to_string())?;
        let key = LessSafeKey::new(unbound);
        let mut in_out = plaintext.to_vec();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(&aad_bytes),
            &mut in_out,
        )
        .map_err(|_| "AES-256-GCM seal failed".to_string())?;

        Ok(RelayEnvelope {
            v: E2EE_PROTOCOL_VERSION,
            mailbox_id: self.mailbox_id.clone(),
            session_id: self.session_id.clone(),
            from_env_id: self.local_env_id.clone(),
            to_env_id: self.peer_env_id.clone(),
            seq,
            nonce_b64: STANDARD.encode(nonce_bytes),
            ciphertext_b64: STANDARD.encode(&in_out),
        })
    }

    /// Decrypts and authenticates an inbound `RelayEnvelope`, rejecting replay, wrong AAD, or tampering.
    pub fn open_bytes(&mut self, envelope: &RelayEnvelope) -> Result<Vec<u8>, String> {
        if envelope.v != E2EE_PROTOCOL_VERSION {
            return Err(format!("E2EE_VERSION_MISMATCH: {}", envelope.v));
        }
        if envelope.session_id != self.session_id || envelope.mailbox_id != self.mailbox_id {
            return Err("E2EE_SESSION_MISMATCH".to_string());
        }
        if envelope.from_env_id != self.peer_env_id || envelope.to_env_id != self.local_env_id {
            return Err("E2EE_ENDPOINT_MISMATCH".to_string());
        }
        if envelope.seq == 0 || envelope.seq <= self.last_rx_seq {
            return Err(format!(
                "E2EE_REPLAY_REJECTED: seq {} <= last {}",
                envelope.seq, self.last_rx_seq
            ));
        }

        let sender_role = match self.role {
            E2eeRole::Client => E2eeRole::Host,
            E2eeRole::Host => E2eeRole::Client,
        };
        let expected_nonce = build_nonce(sender_role, envelope.seq);
        let wire_nonce = STANDARD
            .decode(envelope.nonce_b64.as_bytes())
            .map_err(|e| format!("invalid nonceB64: {e}"))?;
        if wire_nonce.as_slice() != expected_nonce.as_slice() {
            return Err("E2EE_NONCE_MISMATCH".to_string());
        }

        let mut ciphertext = STANDARD
            .decode(envelope.ciphertext_b64.as_bytes())
            .map_err(|e| format!("invalid ciphertextB64: {e}"))?;
        let aad_bytes = build_aad(
            envelope.v,
            &envelope.session_id,
            &envelope.from_env_id,
            &envelope.to_env_id,
            envelope.seq,
        );

        let unbound = UnboundKey::new(&aead::AES_256_GCM, &self.rx_key)
            .map_err(|_| "invalid AES-256-GCM rx key".to_string())?;
        let key = LessSafeKey::new(unbound);
        let plain = key
            .open_in_place(
                Nonce::assume_unique_for_key(expected_nonce),
                Aad::from(&aad_bytes),
                &mut ciphertext,
            )
            .map_err(|_| "E2EE_AUTH_FAILED: ciphertext or AAD tampered".to_string())?;

        self.last_rx_seq = envelope.seq;
        Ok(plain.to_vec())
    }

    pub fn seal_message(&mut self, msg: &MeshWireMessage) -> Result<RelayEnvelope, String> {
        let json = serde_json::to_vec(msg).map_err(|e| format!("serialize MeshWireMessage: {e}"))?;
        self.seal_bytes(&json)
    }

    pub fn open_message(&mut self, envelope: &RelayEnvelope) -> Result<MeshWireMessage, String> {
        let plain = self.open_bytes(envelope)?;
        serde_json::from_slice(&plain).map_err(|e| format!("parse MeshWireMessage: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp_identity(label: &str, env_id: &str) -> (MeshIdentity, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "maple-e2ee-test-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let id = MeshIdentity::load_or_create(&dir, env_id, &[]).expect("create identity");
        (id, dir)
    }

    #[test]
    fn x25519_ed25519_handshake_encrypts_messages_and_blocks_tamper_replay_and_mitm() {
        let (host_id, host_dir) = tmp_identity("host", "env_host_pc");
        let (client_id, client_dir) = tmp_identity("client", "mob_android_1");
        let (rogue_id, rogue_dir) = tmp_identity("rogue", "env_host_pc");

        let (pending, init) = E2eePendingClient::start(
            &client_id,
            &host_id.environment_id,
            &host_id.public_key_hex,
            "rs_test_01".to_string(),
        )
        .expect("client start");

        let (mut host_sess, accept) =
            E2eeSession::accept_handshake(&host_id, &client_id.public_key_hex, &init)
                .expect("host accept");

        // MITM check: forged accept signed by rogue key must be rejected
        let mut forged_accept = accept.clone();
        forged_accept.host_pub_hex = rogue_id.public_key_hex.clone();
        let (pending_mitm, _) = E2eePendingClient::start(
            &client_id,
            &host_id.environment_id,
            &host_id.public_key_hex,
            "rs_test_01".to_string(),
        )
        .unwrap();
        assert!(pending_mitm.finish(&forged_accept).is_err());

        let mut client_sess = pending.finish(&accept).expect("client finish");

        // Client -> Host encrypted MeshWireMessage
        let ping = MeshWireMessage::Ping { ts: 1_797_600_000 };
        let env = client_sess.seal_message(&ping).expect("seal ping");
        let decoded = host_sess.open_message(&env).expect("open ping");
        assert!(matches!(decoded, MeshWireMessage::Ping { ts: 1_797_600_000 }));

        // Replay must be rejected
        let replay_err = host_sess.open_message(&env).unwrap_err();
        assert!(replay_err.contains("E2EE_REPLAY_REJECTED"));

        // Host -> Client tamper check (flip 1 byte in ciphertext)
        let pong = MeshWireMessage::Pong { ts: 1_797_600_001 };
        let mut env_h2c = host_sess.seal_message(&pong).expect("seal pong");
        let mut raw_ct = STANDARD.decode(&env_h2c.ciphertext_b64).unwrap();
        raw_ct[0] ^= 0xFF;
        env_h2c.ciphertext_b64 = STANDARD.encode(&raw_ct);
        let tamper_err = client_sess.open_message(&env_h2c).unwrap_err();
        assert!(tamper_err.contains("E2EE_AUTH_FAILED"));

        let _ = std::fs::remove_dir_all(host_dir);
        let _ = std::fs::remove_dir_all(client_dir);
        let _ = std::fs::remove_dir_all(rogue_dir);
    }

    #[test]
    fn golden_vectors_match_deterministic_hkdf_and_aes_256_gcm() {
        let vector_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("e2ee-golden-vectors.json");
        let raw = std::fs::read_to_string(&vector_path)
            .expect("read fixtures/e2ee-golden-vectors.json");
        let v: serde_json::Value = serde_json::from_str(&raw).expect("parse golden vectors");

        let host_pub = v["hostEd25519PubHex"].as_str().unwrap();
        assert_eq!(compute_mailbox_id(host_pub), v["expectedMailboxId"].as_str().unwrap());

        let shared: [u8; 32] = hex::decode(v["sharedSecretHex"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let nonce_c = hex::decode(v["nonceCHex"].as_str().unwrap()).unwrap();
        let nonce_h = hex::decode(v["nonceHHex"].as_str().unwrap()).unwrap();
        let (k_c2h, k_h2c) = derive_direction_keys(&shared, &nonce_c, &nonce_h).unwrap();
        assert_eq!(hex::encode(k_c2h), v["expectedKeyC2hHex"].as_str().unwrap());
        assert_eq!(hex::encode(k_h2c), v["expectedKeyH2cHex"].as_str().unwrap());

        let session_id = v["sessionId"].as_str().unwrap().to_string();
        let mailbox_id = v["expectedMailboxId"].as_str().unwrap().to_string();
        let client_env = v["clientEnvId"].as_str().unwrap().to_string();
        let host_env = v["hostEnvId"].as_str().unwrap().to_string();

        let mut c_sess = E2eeSession::from_shared_secret(
            E2eeRole::Client,
            session_id.clone(),
            mailbox_id.clone(),
            client_env.clone(),
            host_env.clone(),
            &shared,
            &nonce_c,
            &nonce_h,
        )
        .unwrap();
        let mut h_sess = E2eeSession::from_shared_secret(
            E2eeRole::Host,
            session_id,
            mailbox_id,
            host_env,
            client_env,
            &shared,
            &nonce_c,
            &nonce_h,
        )
        .unwrap();

        let pt_c2h = v["c2h"]["plaintextUtf8"].as_str().unwrap().as_bytes();
        let env_c2h = c_sess.seal_bytes(pt_c2h).unwrap();
        assert_eq!(env_c2h.seq, 1);
        assert_eq!(env_c2h.nonce_b64, v["c2h"]["expectedNonceB64"].as_str().unwrap());
        assert_eq!(
            env_c2h.ciphertext_b64,
            v["c2h"]["expectedCiphertextB64"].as_str().unwrap()
        );
        assert_eq!(h_sess.open_bytes(&env_c2h).unwrap(), pt_c2h);

        let pt_h2c = v["h2c"]["plaintextUtf8"].as_str().unwrap().as_bytes();
        let env_h2c = h_sess.seal_bytes(pt_h2c).unwrap();
        assert_eq!(env_h2c.seq, 1);
        assert_eq!(env_h2c.nonce_b64, v["h2c"]["expectedNonceB64"].as_str().unwrap());
        assert_eq!(
            env_h2c.ciphertext_b64,
            v["h2c"]["expectedCiphertextB64"].as_str().unwrap()
        );
        assert_eq!(c_sess.open_bytes(&env_h2c).unwrap(), pt_h2c);
    }
}
