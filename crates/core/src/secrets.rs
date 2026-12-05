//! Stockage des secrets. Les secrets (mots de passe SMTP locaux, clés SMTP, jetons de renouvellement OAuth) ne vont jamais dans la
//! base ni dans les journaux : la base ne contient que des références (clés) vers un `SecretStore`.

use std::collections::HashMap;
use std::sync::Mutex;

use rand::RngExt;

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// Stockage en mémoire (tests, compilations hors Windows).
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

/// Marqueur stocké à la place d'un secret qu'il a fallu découper en plusieurs entrées.
const CHUNK_MARKER: &str = "mailbridge-chunked:";

/// Enveloppe un stockage avec une taille maximale par entrée (le Gestionnaire d'identifiants de Windows refuse les blocs de plus de
/// 2560 octets, soit environ 1280 caractères une fois stockés en UTF-16, ce qu'un jeton OAuth dépasse facilement). Les secrets plus
/// longs sont découpés en `key#0`, `key#1`… et `key` contient un marqueur avec le nombre de parties. Les secrets courts sont stockés tels quels.
pub struct ChunkedSecrets<S: SecretStore> {
    inner: S,
    max_chars: usize,
}

impl<S: SecretStore> ChunkedSecrets<S> {
    pub fn new(inner: S, max_chars: usize) -> Self {
        Self { inner, max_chars: max_chars.max(16) }
    }

    fn parts(&self, key: &str) -> usize {
        self.inner.get(key).and_then(|v| v.strip_prefix(CHUNK_MARKER).and_then(|n| n.parse().ok())).unwrap_or(0)
    }

    fn remove_parts(&self, key: &str, count: usize) {
        for i in 0..count {
            let _ = self.inner.delete(&format!("{key}#{i}"));
        }
    }
}

impl<S: SecretStore> SecretStore for ChunkedSecrets<S> {
    fn get(&self, key: &str) -> Option<String> {
        let head = self.inner.get(key)?;
        let Some(n) = head.strip_prefix(CHUNK_MARKER).and_then(|n| n.parse::<usize>().ok()) else { return Some(head) };
        let mut out = String::new();
        for i in 0..n {
            out.push_str(&self.inner.get(&format!("{key}#{i}"))?);
        }
        Some(out)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let old = self.parts(key);
        let chars: Vec<char> = value.chars().collect();
        if chars.len() <= self.max_chars {
            self.inner.set(key, value)?;
            self.remove_parts(key, old);
            return Ok(());
        }
        let pieces: Vec<String> = chars.chunks(self.max_chars).map(|c| c.iter().collect()).collect();
        for (i, p) in pieces.iter().enumerate() {
            self.inner.set(&format!("{key}#{i}"), p)?;
        }
        self.inner.set(key, &format!("{CHUNK_MARKER}{}", pieces.len()))?;
        self.remove_parts_from(key, pieces.len(), old);
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let n = self.parts(key);
        self.inner.delete(key)?;
        self.remove_parts(key, n);
        Ok(())
    }
}

impl<S: SecretStore> ChunkedSecrets<S> {
    /// Supprime les parties restantes quand un secret passe de `old` parties à `new` parties.
    fn remove_parts_from(&self, key: &str, new: usize, old: usize) {
        for i in new..old {
            let _ = self.inner.delete(&format!("{key}#{i}"));
        }
    }
}

/// Une entrée du Gestionnaire d'identifiants par clé, sans découpage (utilisé sous `ChunkedSecrets`).
#[cfg(windows)]
pub struct RawKeyring {
    service: String,
}

#[cfg(windows)]
impl SecretStore for RawKeyring {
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

/// Gestionnaire d'identifiants de Windows (protégé par DPAPI, par utilisateur), avec les longs secrets découpés en plusieurs entrées.
#[cfg(windows)]
pub struct KeyringSecrets(ChunkedSecrets<RawKeyring>);

#[cfg(windows)]
impl KeyringSecrets {
    pub fn new(service: &str) -> Self {
        // 1000 caractères = 2000 octets en UTF-16, sous la limite de 2560 octets d'une entrée du Gestionnaire d'identifiants.
        Self(ChunkedSecrets::new(RawKeyring { service: service.into() }, 1000))
    }
}

#[cfg(windows)]
impl SecretStore for KeyringSecrets {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.set(key, value)
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.delete(key)
    }
}

/// Mot de passe aléatoire pour l'identifiant SMTP local (sans caractères ambigus, facile à copier dans Sage).
pub fn generate_password() -> String {
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();
    (0..20).map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char).collect()
}

/// Jeton aléatoire sûr pour les URL (`state` OAuth, vérificateur PKCE…).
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

    /// Stockage qui refuse les valeurs au-delà d'une limite, comme le Gestionnaire d'identifiants de Windows.
    struct Limited(MemorySecrets, usize);
    impl SecretStore for Limited {
        fn get(&self, k: &str) -> Option<String> {
            self.0.get(k)
        }
        fn set(&self, k: &str, v: &str) -> Result<(), String> {
            if v.chars().count() > self.1 {
                return Err(format!("attribute is longer than platform limit of {}", self.1));
            }
            self.0.set(k, v)
        }
        fn delete(&self, k: &str) -> Result<(), String> {
            self.0.delete(k)
        }
    }

    #[test]
    fn long_secrets_are_split_and_reassembled() {
        let raw = Limited(MemorySecrets::default(), 50);
        assert!(raw.set("k", &"x".repeat(51)).is_err(), "the raw store has a limit");
        let s = ChunkedSecrets::new(raw, 50);
        let token: String = (0..400).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        s.set("rt", &token).unwrap();
        assert_eq!(s.get("rt").as_deref(), Some(token.as_str()));
        // Les caractères multi-octets survivent au découpage.
        let accents = "é€ü".repeat(60);
        s.set("acc", &accents).unwrap();
        assert_eq!(s.get("acc").as_deref(), Some(accents.as_str()));
    }

    #[test]
    fn short_secrets_are_stored_directly_and_shrinking_cleans_old_parts() {
        let s = ChunkedSecrets::new(Limited(MemorySecrets::default(), 50), 50);
        s.set("k", "short").unwrap();
        assert_eq!(s.inner.get("k").as_deref(), Some("short"));
        s.set("k", &"y".repeat(200)).unwrap();
        assert!(s.inner.get("k#3").is_some());
        s.set("k", &"z".repeat(60)).unwrap();
        assert!(s.inner.get("k#2").is_none(), "parts beyond the new length are removed");
        assert_eq!(s.get("k").unwrap().len(), 60);
        s.set("k", "tiny").unwrap();
        assert!(s.inner.get("k#0").is_none() && s.get("k").as_deref() == Some("tiny"));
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
