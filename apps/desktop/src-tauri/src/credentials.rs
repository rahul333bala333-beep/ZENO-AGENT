//! API keys for optional cloud AI providers, in Windows Credential Manager
//! (SOP p. 12: "Store provider keys in Windows Credential Manager"). Keys are
//! never written to the database, preferences, logs or exports, and are
//! never sent back to the UI: the UI only learns whether a key exists.

const PREFIX: &str = "ZENO/ai/";

fn target(provider: &str) -> Result<String, String> {
    match provider {
        "claude" | "openai" | "gemini" | "email_imap" | "calendar_ics" => Ok(format!("{PREFIX}{provider}")),
        _ => Err("keys are only stored for Claude, OpenAI and Gemini".into()),
    }
}

#[cfg(windows)]
mod imp {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Security::Credentials::*;

    pub fn write(target: &str, secret: &str) -> Result<(), String> {
        let mut blob = secret.as_bytes().to_vec();
        let t = HSTRING::from(target);
        let user = HSTRING::from("ZENO");
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(t.as_ptr() as *mut _),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_ptr() as *mut _),
            ..Default::default()
        };
        let r = unsafe { CredWriteW(&cred, 0) };
        // Overwrite our copy of the secret.
        blob.iter_mut().for_each(|b| *b = 0);
        r.map_err(|e| format!("Credential Manager refused the key: {e}"))
    }

    pub fn read(target: &str) -> Option<String> {
        unsafe {
            let mut p: *mut CREDENTIALW = std::ptr::null_mut();
            CredReadW(&HSTRING::from(target), CRED_TYPE_GENERIC, None, &mut p).ok()?;
            if p.is_null() {
                return None;
            }
            let c = &*p;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
            CredFree(p as *const _);
            String::from_utf8(bytes).ok().filter(|s| !s.is_empty())
        }
    }

    pub fn delete(target: &str) -> bool {
        unsafe { CredDeleteW(&HSTRING::from(target), CRED_TYPE_GENERIC, None).is_ok() }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn write(_: &str, _: &str) -> Result<(), String> {
        Err("Credential Manager is Windows-only".into())
    }
    pub fn read(_: &str) -> Option<String> {
        None
    }
    pub fn delete(_: &str) -> bool {
        false
    }
}

pub fn save(provider: &str, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.len() < 8 || key.len() > 400 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("that doesn't look like an API key".into());
    }
    imp::write(&target(provider)?, key)
}

pub fn load(provider: &str) -> Option<String> {
    target(provider).ok().and_then(|t| imp::read(&t))
}

pub fn remove(provider: &str) -> bool {
    target(provider).map(|t| imp::delete(&t)).unwrap_or(false)
}

pub fn has(provider: &str) -> bool {
    load(provider).is_some()
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn roundtrip_uses_a_test_target_only() {
        let t = "ZENO/test/credential-roundtrip";
        super::imp::write(t, "test-value-123").unwrap();
        assert_eq!(super::imp::read(t).as_deref(), Some("test-value-123"));
        assert!(super::imp::delete(t));
        assert_eq!(super::imp::read(t), None);
    }

    #[test]
    fn only_known_providers_and_plausible_keys() {
        assert!(super::save("shell", "abcdefghijk").is_err());
        assert!(super::save("openai", "short").is_err());
        assert!(super::save("openai", "has space in it").is_err());
    }
}
