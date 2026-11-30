//! Secret storage. Secrets (local SMTP passwords, SMTP keys, OAuth refresh tokens) never go to the database or the
//! logs: the database only holds references (keys) into a `SecretStore`.

use std::collections::HashMap;
use std::sync::Mutex;

use rand::RngExt;

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// In-memory store (tests, non-Windows builds).
#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().ok()?.get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.remove(key);
        Ok(())
    }
}

/// Windows Credential Manager (DPAPI-protected, per user).
#[cfg(windows)]
pub struct KeyringSecrets {
    service: String,
}

#[cfg(windows)]
impl KeyringSecrets {
    pub fn new(service: &str) -> Self {
        Self { service: service.into() }
    }
}

#[cfg(windows)]
impl SecretStore for KeyringSecrets {
    fn get(&self, key: &str) -> Option<String> {
        keyring::Entry::new(&self.service, key).ok()?.get_password().ok()
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        keyring::Entry::new(&self.service, key).map_err(|e| e.to_string())?.set_password(value).map_err(|e| e.to_string())
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        match keyring::Entry::new(&self.service, key).map_err(|e| e.to_string())?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Random password for the local SMTP login (no ambiguous characters, easy to copy into Sage).
pub fn generate_password() -> String {
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();
    (0..20).map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char).collect()
}

/// Random URL-safe token (OAuth `state`, PKCE verifier...).
pub fn random_token(bytes: usize) -> String {
    use base64::Engine;
    let mut rng = rand::rng();
    let buf: Vec<u8> = (0..bytes).map(|_| rng.random()).collect();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_roundtrip() {
        let s = MemorySecrets::default();
        assert!(s.get("k").is_none());
        s.set("k", "v").unwrap();
        assert_eq!(s.get("k").as_deref(), Some("v"));
        s.delete("k").unwrap();
        assert!(s.get("k").is_none());
    }

    #[test]
    fn passwords_are_long_and_distinct() {
        let (a, b) = (generate_password(), generate_password());
        assert_eq!(a.len(), 20);
        assert_ne!(a, b);
        assert!(random_token(32).len() >= 43);
    }
}
