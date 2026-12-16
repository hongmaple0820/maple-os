use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use magpie_im::ImChannelConfig;

const DPAPI_PREFIX: &str = "dpapi:";
const OBF1_PREFIX: &str = "obf1:";
const OBF1_KEY: &[u8] = b"magpie-deck-obf1-local-key-2026";

#[cfg(windows)]
mod win_dpapi {
    use std::ptr;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        let len_u32 = u32::try_from(plain.len())
            .map_err(|_| "secret exceeds maximum DPAPI buffer length".to_string())?;
        let in_blob = DataBlob {
            cb_data: len_u32,
            pb_data: plain.as_ptr() as *mut u8,
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            return Err(format!(
                "CryptProtectData failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let encrypted = if out_blob.pb_data.is_null() || out_blob.cb_data == 0 {
            Vec::new()
        } else {
            let slice =
                unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
            slice.to_vec()
        };
        if !out_blob.pb_data.is_null() {
            unsafe {
                LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
            }
        }
        Ok(encrypted)
    }

    pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        let len_u32 = u32::try_from(cipher.len())
            .map_err(|_| "cipher exceeds maximum DPAPI buffer length".to_string())?;
        let in_blob = DataBlob {
            cb_data: len_u32,
            pb_data: cipher.as_ptr() as *mut u8,
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            return Err(format!(
                "CryptUnprotectData failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let plain = if out_blob.pb_data.is_null() || out_blob.cb_data == 0 {
            Vec::new()
        } else {
            let slice =
                unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
            slice.to_vec()
        };
        if !out_blob.pb_data.is_null() {
            unsafe {
                LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
            }
        }
        Ok(plain)
    }
}

fn xor_obf1(bytes: &[u8]) -> Vec<u8> {
    bytes
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ OBF1_KEY[i % OBF1_KEY.len()])
        .collect()
}

fn encode_obf1(plain: &str) -> String {
    let xored = xor_obf1(plain.as_bytes());
    format!("{OBF1_PREFIX}{}", STANDARD.encode(xored))
}

/// Protects a plaintext secret for at-rest storage in SQLite.
/// Uses Windows DPAPI (`dpapi:<base64>`) on Windows, or `obf1:<base64>` on non-Windows.
pub fn protect_secret(plain: &str) -> String {
    if plain.is_empty() {
        return String::new();
    }
    #[cfg(windows)]
    {
        if let Ok(cipher) = win_dpapi::dpapi_protect(plain.as_bytes()) {
            return format!("{DPAPI_PREFIX}{}", STANDARD.encode(cipher));
        }
        encode_obf1(plain)
    }
    #[cfg(not(windows))]
    {
        encode_obf1(plain)
    }
}

/// Unprotects a stored secret. Backward compatible: values without `dpapi:` or `obf1:`
/// prefixes are returned as legacy plaintext cleanly.
pub fn unprotect_secret(stored: &str) -> Result<String, String> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    if let Some(b64) = stored.strip_prefix(DPAPI_PREFIX) {
        #[cfg(windows)]
        {
            let cipher = STANDARD
                .decode(b64.trim())
                .map_err(|e| format!("invalid dpapi base64: {e}"))?;
            let plain_bytes = win_dpapi::dpapi_unprotect(&cipher)?;
            return String::from_utf8(plain_bytes)
                .map_err(|e| format!("dpapi decrypted payload is not utf-8: {e}"));
        }
        #[cfg(not(windows))]
        {
            let _ = b64;
            return Err("dpapi-protected secret cannot be decrypted on non-Windows".to_string());
        }
    }
    if let Some(b64) = stored.strip_prefix(OBF1_PREFIX) {
        let xored = STANDARD
            .decode(b64.trim())
            .map_err(|e| format!("invalid obf1 base64: {e}"))?;
        let plain_bytes = xor_obf1(&xored);
        return String::from_utf8(plain_bytes)
            .map_err(|e| format!("obf1 decoded payload is not utf-8: {e}"));
    }
    Ok(stored.to_string())
}

/// Returns a copy of `ImChannelConfig` with sensitive tokens protected for SQLite persistence.
pub fn protect_im_config(cfg: &ImChannelConfig) -> ImChannelConfig {
    let mut out = cfg.clone();
    out.wecom_token = protect_secret(&out.wecom_token);
    out.wecom_encoding_aes_key = protect_secret(&out.wecom_encoding_aes_key);
    out.wecom_corp_secret = protect_secret(&out.wecom_corp_secret);
    out.onebot_access_token = protect_secret(&out.onebot_access_token);
    out.qq_official_token = protect_secret(&out.qq_official_token);
    out.feishu_webhook_secret = protect_secret(&out.feishu_webhook_secret);
    out.feishu_verification_token = protect_secret(&out.feishu_verification_token);
    out.dingtalk_webhook_secret = protect_secret(&out.dingtalk_webhook_secret);
    out
}

/// Decrypts sensitive tokens inside `ImChannelConfig` loaded from SQLite.
pub fn unprotect_im_config(cfg: &mut ImChannelConfig) -> Result<(), String> {
    cfg.wecom_token = unprotect_secret(&cfg.wecom_token)?;
    cfg.wecom_encoding_aes_key = unprotect_secret(&cfg.wecom_encoding_aes_key)?;
    cfg.wecom_corp_secret = unprotect_secret(&cfg.wecom_corp_secret)?;
    cfg.onebot_access_token = unprotect_secret(&cfg.onebot_access_token)?;
    cfg.qq_official_token = unprotect_secret(&cfg.qq_official_token)?;
    cfg.feishu_webhook_secret = unprotect_secret(&cfg.feishu_webhook_secret)?;
    cfg.feishu_verification_token = unprotect_secret(&cfg.feishu_verification_token)?;
    cfg.dingtalk_webhook_secret = unprotect_secret(&cfg.dingtalk_webhook_secret)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_and_unprotect_roundtrip_and_legacy_plaintext() {
        let secret = "corp_secret_live_token_98765";
        let protected = protect_secret(secret);
        assert_ne!(protected, secret);
        #[cfg(windows)]
        assert!(
            protected.starts_with(DPAPI_PREFIX),
            "expected dpapi: prefix on Windows, got {protected}"
        );
        #[cfg(not(windows))]
        assert!(
            protected.starts_with(OBF1_PREFIX),
            "expected obf1: prefix on non-Windows, got {protected}"
        );

        let recovered = unprotect_secret(&protected).expect("unprotect roundtrip");
        assert_eq!(recovered, secret);

        // Legacy plaintext fallback
        assert_eq!(unprotect_secret("legacy-raw-token").unwrap(), "legacy-raw-token");
        // obf1 cross-platform envelope fallback
        let obf = encode_obf1("obf-secret");
        assert_eq!(unprotect_secret(&obf).unwrap(), "obf-secret");
        // Empty stays empty
        assert_eq!(protect_secret(""), "");
        assert_eq!(unprotect_secret("").unwrap(), "");
    }

    #[test]
    fn im_config_roundtrip_protects_only_sensitive_tokens() {
        let orig = ImChannelConfig {
            wecom_token: "wk_tok".to_string(),
            wecom_encoding_aes_key: "aes_key_43_chars".to_string(),
            wecom_corp_id: "ww123456".to_string(),
            wecom_corp_secret: "corp_secret_xyz".to_string(),
            wecom_agent_id: 1000002,
            onebot_ws_url: "ws://127.0.0.1:3001".to_string(),
            onebot_access_token: "ob_tok".to_string(),
            qq_official_token: "qq_bot_tok".to_string(),
            bilibili_room_id: 42,
            bilibili_dm_enabled: true,
            ..Default::default()
        };
        let mut protected = protect_im_config(&orig);
        assert_ne!(protected.wecom_token, orig.wecom_token);
        assert_ne!(protected.wecom_encoding_aes_key, orig.wecom_encoding_aes_key);
        assert_ne!(protected.wecom_corp_secret, orig.wecom_corp_secret);
        assert_ne!(protected.onebot_access_token, orig.onebot_access_token);
        assert_ne!(protected.qq_official_token, orig.qq_official_token);
        assert_eq!(protected.wecom_corp_id, orig.wecom_corp_id);
        assert_eq!(protected.onebot_ws_url, orig.onebot_ws_url);

        unprotect_im_config(&mut protected).expect("unprotect im config");
        assert_eq!(protected.wecom_token, orig.wecom_token);
        assert_eq!(protected.wecom_encoding_aes_key, orig.wecom_encoding_aes_key);
        assert_eq!(protected.wecom_corp_secret, orig.wecom_corp_secret);
        assert_eq!(protected.onebot_access_token, orig.onebot_access_token);
        assert_eq!(protected.qq_official_token, orig.qq_official_token);
    }
}
