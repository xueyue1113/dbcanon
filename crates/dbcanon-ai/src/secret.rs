use std::collections::HashMap;
use std::sync::Mutex;

pub const DEFAULT_KEYRING_SERVICE: &str = "dbcanon.ai";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretStoreError {
    pub message: String,
}

impl SecretStoreError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SecretStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SecretStoreError {}

pub trait SecretStore: Send + Sync {
    fn get_api_key(&self, account: &str) -> Result<Option<String>, SecretStoreError>;
    fn set_api_key(&self, account: &str, value: &str) -> Result<(), SecretStoreError>;
    fn delete_api_key(&self, account: &str) -> Result<(), SecretStoreError>;
}

#[derive(Debug)]
pub struct MemorySecretStore {
    values: Mutex<HashMap<String, String>>,
}

impl Default for MemorySecretStore {
    fn default() -> Self {
        Self {
            values: Mutex::new(HashMap::new()),
        }
    }
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_key(account: &str, value: &str) -> Self {
        let store = Self::default();
        store
            .set_api_key(account, value)
            .expect("memory secret store is infallible");
        store
    }
}

impl SecretStore for MemorySecretStore {
    fn get_api_key(&self, account: &str) -> Result<Option<String>, SecretStoreError> {
        let values = self
            .values
            .lock()
            .map_err(|_| SecretStoreError::new("secret store lock poisoned"))?;
        Ok(values.get(account).cloned())
    }

    fn set_api_key(&self, account: &str, value: &str) -> Result<(), SecretStoreError> {
        let mut values = self
            .values
            .lock()
            .map_err(|_| SecretStoreError::new("secret store lock poisoned"))?;
        values.insert(account.to_string(), value.to_string());
        Ok(())
    }

    fn delete_api_key(&self, account: &str) -> Result<(), SecretStoreError> {
        let mut values = self
            .values
            .lock()
            .map_err(|_| SecretStoreError::new("secret store lock poisoned"))?;
        values.remove(account);
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct KeyringSecretStore {
    service: String,
}

impl Default for KeyringSecretStore {
    fn default() -> Self {
        Self::new(DEFAULT_KEYRING_SERVICE)
    }
}

impl KeyringSecretStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    pub fn service(&self) -> &str {
        &self.service
    }

    fn entry(&self, account: &str) -> Result<keyring::Entry, SecretStoreError> {
        keyring::Entry::new(&self.service, account)
            .map_err(|error| SecretStoreError::new(format!("系统钥匙串不可用: {error}")))
    }
}

impl SecretStore for KeyringSecretStore {
    fn get_api_key(&self, account: &str) -> Result<Option<String>, SecretStoreError> {
        match self.entry(account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(SecretStoreError::new(format!(
                "读取钥匙串中的 API Key 失败: {error}"
            ))),
        }
    }

    fn set_api_key(&self, account: &str, value: &str) -> Result<(), SecretStoreError> {
        self.entry(account)?
            .set_password(value)
            .map_err(|error| SecretStoreError::new(format!("写入钥匙串失败: {error}")))
    }

    fn delete_api_key(&self, account: &str) -> Result<(), SecretStoreError> {
        match self.entry(account)?.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(SecretStoreError::new(format!(
                "删除钥匙串条目失败: {error}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trips_and_deletes() {
        let store = MemorySecretStore::new();
        assert!(store.get_api_key("acct").unwrap().is_none());
        store.set_api_key("acct", "sk-test").unwrap();
        assert_eq!(
            store.get_api_key("acct").unwrap().as_deref(),
            Some("sk-test")
        );
        store.delete_api_key("acct").unwrap();
        assert!(store.get_api_key("acct").unwrap().is_none());
    }

    #[test]
    fn memory_store_with_key_preloads_value() {
        let store = MemorySecretStore::with_key("acct", "sk-preloaded");
        assert_eq!(
            store.get_api_key("acct").unwrap().as_deref(),
            Some("sk-preloaded")
        );
    }

    #[test]
    fn keyring_store_defaults_to_product_service() {
        assert_eq!(
            KeyringSecretStore::default().service(),
            DEFAULT_KEYRING_SERVICE
        );
    }
}
