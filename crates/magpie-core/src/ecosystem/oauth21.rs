//! OAuth 2.1 + PKCE (`S256`) + RFC 8707 Resource Binding + RFC 7591 Dynamic Client Registration.
//!
//! Absorbs `local-mcp-hub/src/oauth-http.ts`:
//! - Mints scoped `maple_gw_*` Bearer tokens persisted into `Storage::create_gateway_client`
//!   so OAuth-issued tokens share the exact same `/mcp`-only enforcement, ToolProfile, permission
//!   ceiling, workspace containment, and one-click revocation/rotation as manually issued tokens.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::mcp_gateway::{generate_scoped_gateway_token, PermissionLevel, ToolProfile};
use crate::server::now_ms;
use crate::storage::{GatewayClientRecord, Storage};

const AUTH_CODE_TTL_MS: u64 = 120_000;
const CONSENT_TTL_MS: u64 = 300_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RegisteredOAuthClient {
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub grant_types: Vec<String>,
    pub response_types: Vec<String>,
    pub token_endpoint_auth_method: String,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingConsentRequest {
    pub consent_id: String,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub scope: String,
    pub state: Option<String>,
    pub resource: Option<String>,
    pub expires_at: u64,
}

#[derive(Debug, Clone)]
struct IssuedAuthCode {
    client_id: String,
    client_name: String,
    redirect_uri: String,
    code_challenge: String,
    resource: Option<String>,
    scope: String,
    tool_profile: ToolProfile,
    max_level: PermissionLevel,
    active_level: PermissionLevel,
    allowed_workspaces: Vec<String>,
    ttl_secs: u64,
    expires_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct OAuthTokenResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: u64,
    pub scope: String,
    pub client_id: String,
    pub gateway_client_id: String,
}

fn random_url_token(bytes_len: usize) -> String {
    let mut raw = vec![0u8; bytes_len];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    URL_SAFE_NO_PAD.encode(&raw)
}

pub fn is_allowed_redirect_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    trimmed.starts_with("https://")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://localhost")
        || trimmed.starts_with("http://[::1]")
}

/// Computes `BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))` per RFC 7636 S256.
pub fn compute_pkce_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ba = a.as_bytes();
    let bb = b.as_bytes();
    if ba.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ba.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub struct OAuth21Manager {
    clients: Mutex<HashMap<String, RegisteredOAuthClient>>,
    consents: Mutex<HashMap<String, PendingConsentRequest>>,
    codes: Mutex<HashMap<String, IssuedAuthCode>>,
}

impl Default for OAuth21Manager {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuth21Manager {
    pub fn new() -> Self {
        Self {
            clients: Mutex::new(HashMap::new()),
            consents: Mutex::new(HashMap::new()),
            codes: Mutex::new(HashMap::new()),
        }
    }

    pub fn register_client(
        &self,
        client_name: &str,
        redirect_uris: Vec<String>,
    ) -> Result<RegisteredOAuthClient, String> {
        let name = client_name.trim();
        if name.is_empty() || name.len() > 80 {
            return Err("client_name must be 1..=80 characters".to_string());
        }
        let clean_uris: Vec<String> = redirect_uris
            .into_iter()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .collect();
        if clean_uris.is_empty() {
            return Err("redirect_uris must include at least one valid URI".to_string());
        }
        for u in &clean_uris {
            if !is_allowed_redirect_uri(u) {
                return Err(format!(
                    "INVALID_REDIRECT_URI: `{u}` must use https:// or loopback http://"
                ));
            }
        }
        let rec = RegisteredOAuthClient {
            client_id: format!("moa_{}", &Uuid::new_v4().simple().to_string()[..12]),
            client_name: name.to_string(),
            redirect_uris: clean_uris,
            grant_types: vec!["authorization_code".to_string()],
            response_types: vec!["code".to_string()],
            token_endpoint_auth_method: "none".to_string(),
            created_at: now_ms(),
        };
        if let Ok(mut g) = self.clients.lock() {
            g.insert(rec.client_id.clone(), rec.clone());
        }
        Ok(rec)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_consent_request(
        &self,
        client_id: &str,
        redirect_uri: &str,
        response_type: &str,
        code_challenge: &str,
        code_challenge_method: &str,
        scope: Option<&str>,
        state: Option<String>,
        resource: Option<String>,
    ) -> Result<PendingConsentRequest, String> {
        if response_type != "code" {
            return Err("unsupported_response_type: only `code` is supported".to_string());
        }
        if !code_challenge_method.eq_ignore_ascii_case("S256") {
            return Err("invalid_request: PKCE S256 is mandatory in OAuth 2.1".to_string());
        }
        if code_challenge.trim().len() < 32 {
            return Err("invalid_request: code_challenge is missing or too short".to_string());
        }

        let client = self
            .clients
            .lock()
            .ok()
            .and_then(|g| g.get(client_id).cloned())
            .ok_or_else(|| format!("invalid_client: unknown client_id `{client_id}`"))?;

        if !client.redirect_uris.iter().any(|u| u == redirect_uri) {
            return Err(format!(
                "invalid_request: redirect_uri `{redirect_uri}` is not registered for `{client_id}`"
            ));
        }

        let now = now_ms();
        let req = PendingConsentRequest {
            consent_id: format!("cns_{}", random_url_token(12)),
            client_id: client.client_id,
            client_name: client.client_name,
            redirect_uri: redirect_uri.to_string(),
            code_challenge: code_challenge.trim().to_string(),
            scope: scope
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("mcp:tools")
                .to_string(),
            state,
            resource: resource
                .map(|r| r.trim().trim_end_matches('/').to_string())
                .filter(|r| !r.is_empty()),
            expires_at: now + CONSENT_TTL_MS,
        };

        if let Ok(mut g) = self.consents.lock() {
            g.retain(|_, v| v.expires_at > now);
            g.insert(req.consent_id.clone(), req.clone());
        }
        Ok(req)
    }

    pub fn approve_consent(
        &self,
        consent_id: &str,
        tool_profile: ToolProfile,
        max_level: PermissionLevel,
        active_level: PermissionLevel,
        allowed_workspaces: Vec<String>,
        ttl_secs: u64,
    ) -> Result<(String, String, Option<String>), String> {
        let now = now_ms();
        let consent = self
            .consents
            .lock()
            .ok()
            .and_then(|mut g| g.remove(consent_id))
            .ok_or_else(|| "invalid_grant: unknown or already-used consent_id".to_string())?;
        if consent.expires_at <= now {
            return Err("invalid_grant: consent request expired".to_string());
        }

        let code = format!("moc_{}", random_url_token(24));
        let issued = IssuedAuthCode {
            client_id: consent.client_id,
            client_name: consent.client_name,
            redirect_uri: consent.redirect_uri.clone(),
            code_challenge: consent.code_challenge,
            resource: consent.resource,
            scope: consent.scope,
            tool_profile,
            max_level,
            active_level: active_level.clamp(max_level),
            allowed_workspaces,
            ttl_secs: ttl_secs.clamp(300, 30 * 86_400),
            expires_at: now + AUTH_CODE_TTL_MS,
        };

        if let Ok(mut g) = self.codes.lock() {
            g.retain(|_, v| v.expires_at > now);
            g.insert(code.clone(), issued);
        }

        Ok((code, consent.redirect_uri, consent.state))
    }

    /// Atomically exchanges an authorization code + PKCE `code_verifier` (+ optional RFC 8707
    /// `resource`) for a real scoped `maple_gw_*` Bearer token persisted in `Storage`.
    pub fn exchange_code(
        &self,
        storage: &Storage,
        code: &str,
        client_id: &str,
        redirect_uri: &str,
        code_verifier: &str,
        resource: Option<&str>,
    ) -> Result<(OAuthTokenResponse, GatewayClientRecord), String> {
        let now = now_ms();
        let auth_code = self
            .codes
            .lock()
            .ok()
            .and_then(|mut g| g.remove(code))
            .ok_or_else(|| "invalid_grant: authorization code invalid or already consumed".to_string())?;

        if auth_code.expires_at <= now {
            return Err("invalid_grant: authorization code expired".to_string());
        }
        if auth_code.client_id != client_id {
            return Err("invalid_grant: client_id mismatch".to_string());
        }
        if auth_code.redirect_uri != redirect_uri {
            return Err("invalid_grant: redirect_uri mismatch".to_string());
        }

        // Strict RFC 7636 PKCE S256 check
        if code_verifier.len() < 43 || code_verifier.len() > 128 {
            return Err("invalid_grant: PKCE code_verifier length must be 43..=128".to_string());
        }
        let expected_challenge = compute_pkce_s256(code_verifier);
        if !constant_time_eq(&expected_challenge, &auth_code.code_challenge) {
            return Err("invalid_grant: PKCE S256 code_verifier verification failed".to_string());
        }

        // Strict RFC 8707 Resource Indicator check if bound at authorization time
        if let Some(ref bound_res) = auth_code.resource {
            let incoming = resource
                .map(|r| r.trim().trim_end_matches('/'))
                .unwrap_or("");
            if incoming != bound_res {
                return Err(format!(
                    "invalid_target: RFC 8707 resource mismatch (expected `{bound_res}`)"
                ));
            }
        }

        // Mint real scoped `maple_gw_*` token stored as SHA-256 hash in `gateway_clients`
        let (raw_token, token_hash, token_prefix) = generate_scoped_gateway_token();
        let expires_at = now.saturating_add(auth_code.ttl_secs.saturating_mul(1000));
        let gw_client = GatewayClientRecord {
            client_id: format!("gwc_{}", &Uuid::new_v4().simple().to_string()[..12]),
            name: format!("{} (OAuth 2.1)", auth_code.client_name),
            token_prefix,
            max_level: auth_code.max_level.as_str().to_string(),
            active_level: auth_code.active_level.as_str().to_string(),
            tool_profile: auth_code.tool_profile.as_str().to_string(),
            allowed_workspaces: auth_code.allowed_workspaces,
            disabled_tools: Vec::new(),
            revoked: false,
            expires_at: Some(expires_at),
            last_used_at: None,
            request_count: 0,
            created_at: now,
            updated_at: now,
        };
        storage.create_gateway_client(&gw_client, &token_hash)?;

        let resp = OAuthTokenResponse {
            access_token: raw_token,
            token_type: "Bearer".to_string(),
            expires_in: auth_code.ttl_secs,
            scope: auth_code.scope,
            client_id: auth_code.client_id,
            gateway_client_id: gw_client.client_id.clone(),
        };
        Ok((resp, gw_client))
    }

    pub fn list_registered_clients(&self) -> Vec<RegisteredOAuthClient> {
        self.clients
            .lock()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_computes_rfc7636_test_vector_and_validates_redirects() {
        // RFC 7636 Appendix B test vector
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = compute_pkce_s256(verifier);
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");

        assert!(is_allowed_redirect_uri("http://127.0.0.1:49200/cb"));
        assert!(is_allowed_redirect_uri("http://localhost:3000/oauth/callback"));
        assert!(is_allowed_redirect_uri("https://claude.ai/api/mcp/auth_callback"));
        assert!(!is_allowed_redirect_uri("http://evil.example.com/cb"));
        assert!(!is_allowed_redirect_uri("javascript:alert(1)"));
    }
}
