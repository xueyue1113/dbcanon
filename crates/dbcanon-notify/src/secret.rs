use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::NotifyError;

pub const DEFAULT_SECRET_SERVICE: &str = "dbcanon-notify";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretRef {
    #[serde(default = "default_service")]
    pub service: String,
    pub account: String,
}

fn default_service() -> String {
    DEFAULT_SECRET_SERVICE.to_string()
}

impl SecretRef {
    pub fn new(service: impl Into<String>, account: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
        }
    }
}

pub trait SecretStore {
    fn get(&self, reference: &SecretRef) -> Result<String, NotifyError>;
}

pub struct KeyringSecretStore;

impl KeyringSecretStore {
    pub fn store(&self, reference: &SecretRef, secret: &str) -> Result<(), NotifyError> {
        let entry =
            keyring::Entry::new(&reference.service, &reference.account).map_err(|error| {
                NotifyError::Secret {
                    service: reference.service.clone(),
                    account: reference.account.clone(),
                    message: error.to_string(),
                }
            })?;
        entry
            .set_password(secret)
            .map_err(|error| NotifyError::Secret {
                service: reference.service.clone(),
                account: reference.account.clone(),
                message: error.to_string(),
            })
    }
}

impl SecretStore for KeyringSecretStore {
    fn get(&self, reference: &SecretRef) -> Result<String, NotifyError> {
        let entry =
            keyring::Entry::new(&reference.service, &reference.account).map_err(|error| {
                NotifyError::Secret {
                    service: reference.service.clone(),
                    account: reference.account.clone(),
                    message: error.to_string(),
                }
            })?;
        match entry.get_password() {
            Ok(secret) => Ok(secret),
            Err(keyring::Error::NoEntry) => Err(NotifyError::Secret {
                service: reference.service.clone(),
                account: reference.account.clone(),
                message: format!(
                    "no entry stored; run `dbcanon patrol secret-set --service {} --account {}` and paste the password",
                    reference.service, reference.account
                ),
            }),
            Err(error) => Err(NotifyError::Secret {
                service: reference.service.clone(),
                account: reference.account.clone(),
                message: error.to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MemorySecretStore {
    entries: BTreeMap<(String, String), String>,
}

impl MemorySecretStore {
    pub fn with(mut self, reference: &SecretRef, secret: &str) -> Self {
        self.entries.insert(
            (reference.service.clone(), reference.account.clone()),
            secret.to_string(),
        );
        self
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, reference: &SecretRef) -> Result<String, NotifyError> {
        self.entries
            .get(&(reference.service.clone(), reference.account.clone()))
            .cloned()
            .ok_or_else(|| NotifyError::Secret {
                service: reference.service.clone(),
                account: reference.account.clone(),
                message: "no entry stored in this process".to_string(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_returns_only_stored_entries() {
        let reference = SecretRef::new("service", "account");
        let store = MemorySecretStore::default().with(&reference, "s3cret");
        assert_eq!(store.get(&reference).unwrap(), "s3cret");
        let missing = SecretRef::new("service", "other");
        assert!(matches!(
            store.get(&missing),
            Err(NotifyError::Secret { .. })
        ));
    }
}
