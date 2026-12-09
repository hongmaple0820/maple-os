use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error as RustlsError, ServerConfig, SignatureScheme};

use crate::identity::{cert_der_from_pem, private_key_der_from_pem, sha256_hex};

pub fn aws_lc_provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

pub fn build_server_config(cert_pem: &str, key_pem: &str) -> Result<Arc<ServerConfig>, String> {
    let cert_der = cert_der_from_pem(cert_pem)?;
    let (key_der, kind) = private_key_der_from_pem(key_pem)?;
    let key = match kind {
        "pkcs8" => PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der)),
        "sec1" => PrivateKeyDer::Sec1(PrivateSec1KeyDer::from(key_der)),
        "pkcs1" => PrivateKeyDer::Pkcs1(PrivatePkcs1KeyDer::from(key_der)),
        other => return Err(format!("unsupported key format `{other}`")),
    };

    let cfg = ServerConfig::builder_with_provider(aws_lc_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("rustls protocol versions failed: {e}"))?
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(cert_der)], key)
        .map_err(|e| format!("rustls single cert failed: {e}"))?;
    Ok(Arc::new(cfg))
}

#[derive(Debug)]
struct PinnedCertVerifier {
    expected_pin_sha256: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let actual_pin = sha256_hex(end_entity.as_ref());
        if actual_pin.eq_ignore_ascii_case(&self.expected_pin_sha256) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(RustlsError::General(format!(
                "TLS pin mismatch: expected {}, got {}",
                self.expected_pin_sha256, actual_pin
            )))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub fn build_pinned_client_config(expected_pin_sha256: &str) -> Result<Arc<ClientConfig>, String> {
    let clean = expected_pin_sha256.trim().to_ascii_lowercase();
    if clean.len() != 64 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("invalid TLS SHA-256 pin `{expected_pin_sha256}`"));
    }
    let provider = aws_lc_provider();
    let verifier = Arc::new(PinnedCertVerifier {
        expected_pin_sha256: clean,
        provider: provider.clone(),
    });
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("client tls protocol versions failed: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}
