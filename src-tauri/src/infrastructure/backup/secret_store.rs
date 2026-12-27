use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rand::RngCore;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::ports::SecretStore;

const KEYRING_SERVICE: &str = "io.aethercore.studio";

/// Secure secret storage using OS Keyring first, with automatic AES-256-GCM encrypted local vault fallback.
pub struct HybridSecretStore {
    vault_dir: PathBuf,
    vault_lock: Mutex<()>,
}

impl HybridSecretStore {
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            vault_dir: app_data_dir.join("secrets"),
            vault_lock: Mutex::new(()),
        }
    }

    fn key_path(&self) -> PathBuf {
        self.vault_dir.join(".vault.key")
    }

    fn data_path(&self) -> PathBuf {
        self.vault_dir.join(".vault.enc")
    }

    fn load_or_create_master_key(&self) -> DomainResult<[u8; 32]> {
        std::fs::create_dir_all(&self.vault_dir)?;
        let kp = self.key_path();
        if kp.exists() {
            let bytes = std::fs::read(&kp)?;
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Ok(key);
            }
        }
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        std::fs::write(&kp, key)?;
        restrict_file_permissions(&kp);
        Ok(key)
    }

    fn read_vault_map(&self) -> DomainResult<HashMap<String, String>> {
        let dp = self.data_path();
        if !dp.exists() {
            return Ok(HashMap::new());
        }
        let encoded = std::fs::read_to_string(&dp)?;
        let raw = STANDARD
            .decode(encoded.trim())
            .map_err(|e| DomainError::Security(format!("Vault base64 decode error: {e}")))?;
        if raw.len() < 13 {
            return Ok(HashMap::new());
        }
        let key = self.load_or_create_master_key()?;
        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|e| DomainError::Security(format!("Vault cipher init failed: {e}")))?;
        let nonce = Nonce::from_slice(&raw[..12]);
        let plaintext = cipher
            .decrypt(nonce, &raw[12..])
            .map_err(|e| DomainError::Security(format!("Vault decryption failed: {e}")))?;
        serde_json::from_slice(&plaintext)
            .map_err(|e| DomainError::Security(format!("Vault JSON corrupt: {e}")))
    }

    fn write_vault_map(&self, map: &HashMap<String, String>) -> DomainResult<()> {
        let key = self.load_or_create_master_key()?;
        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|e| DomainError::Security(format!("Vault cipher init failed: {e}")))?;
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let plaintext = serde_json::to_vec(map)
            .map_err(|e| DomainError::Security(format!("Vault serialize failed: {e}")))?;
        let ciphertext = cipher
            .encrypt(nonce, plaintext.as_ref())
            .map_err(|e| DomainError::Security(format!("Vault encrypt failed: {e}")))?;

        let mut blob = Vec::with_capacity(12 + ciphertext.len());
        blob.extend_from_slice(&nonce_bytes);
        blob.extend_from_slice(&ciphertext);

        let dp = self.data_path();
        std::fs::write(&dp, STANDARD.encode(blob))?;
        restrict_file_permissions(&dp);
        Ok(())
    }
}

#[cfg(unix)]
fn restrict_file_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn restrict_file_permissions(_path: &Path) {}

impl SecretStore for HybridSecretStore {
    fn set_secret(&self, key: &str, value: &str) -> DomainResult<()> {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key) {
            if entry.set_password(value).is_ok() {
                return Ok(());
            }
        }
        let _guard = self
            .vault_lock
            .lock()
            .map_err(|e| DomainError::Security(format!("Vault lock poisoned: {e}")))?;
        let mut map = self.read_vault_map().unwrap_or_default();
        map.insert(key.to_string(), value.to_string());
        self.write_vault_map(&map)
    }

    fn get_secret(&self, key: &str) -> DomainResult<Option<String>> {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key) {
            match entry.get_password() {
                Ok(val) => return Ok(Some(val)),
                Err(keyring::Error::NoEntry) => {}
                Err(_) => {}
            }
        }
        let _guard = self
            .vault_lock
            .lock()
            .map_err(|e| DomainError::Security(format!("Vault lock poisoned: {e}")))?;
        let map = self.read_vault_map().unwrap_or_default();
        Ok(map.get(key).cloned())
    }

    fn delete_secret(&self, key: &str) -> DomainResult<()> {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key) {
            let _ = entry.delete_credential();
        }
        let _guard = self
            .vault_lock
            .lock()
            .map_err(|e| DomainError::Security(format!("Vault lock poisoned: {e}")))?;
        let mut map = self.read_vault_map().unwrap_or_default();
        if map.remove(key).is_some() {
            self.write_vault_map(&map)?;
        }
        Ok(())
    }
}
