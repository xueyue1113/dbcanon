use aes_gcm::aead::rand_core::RngCore;
use aes_gcm::aead::{Aead, OsRng};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine as _;
use gov_types::GovError;

pub const ENVELOPE_PREFIX: &str = "govenv1";
pub const AAD_PREFIX: &str = "gov-secret-v1";
pub const MASTER_KEY_SERVICE: &str = "gov.app.secret-store.v1";
pub const MASTER_KEY_ACCOUNT: &str = "master-key";
const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;

pub trait KeyProvider: Send + Sync {
    fn get_or_create(&self) -> Result<[u8; KEY_LEN], GovError>;
}

pub struct KeyringKeyProvider {
    service: String,
    account: String,
}

impl KeyringKeyProvider {
    pub fn new(service: impl Into<String>, account: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
        }
    }

    pub fn default_gov() -> Self {
        Self::new(MASTER_KEY_SERVICE, MASTER_KEY_ACCOUNT)
    }
}

impl KeyProvider for KeyringKeyProvider {
    fn get_or_create(&self) -> Result<[u8; KEY_LEN], GovError> {
        let entry = keyring::Entry::new(&self.service, &self.account)
            .map_err(|error| GovError::Io(format!("credential store unavailable: {error}")))?;
        match entry.get_password() {
            Ok(encoded) => decode_key(&encoded),
            Err(keyring::Error::NoEntry) => {
                let mut key = [0u8; KEY_LEN];
                OsRng.fill_bytes(&mut key);
                let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(key);
                entry.set_password(&encoded).map_err(|error| {
                    GovError::Io(format!(
                        "cannot write master key to credential store: {error}"
                    ))
                })?;
                Ok(key)
            }
            Err(error) => Err(GovError::Io(format!(
                "credential store unavailable: {error}"
            ))),
        }
    }
}

fn decode_key(encoded: &str) -> Result<[u8; KEY_LEN], GovError> {
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded.trim())
        .map_err(|error| GovError::Parse(format!("master key is not valid base64: {error}")))?;
    if bytes.len() != KEY_LEN {
        return Err(GovError::Parse(format!(
            "master key has wrong length: {}",
            bytes.len()
        )));
    }
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&bytes);
    Ok(key)
}

fn aad(namespace: &str, key: &str) -> Vec<u8> {
    format!("{AAD_PREFIX}\u{0}{namespace}\u{0}{key}").into_bytes()
}

pub struct SecretCodec {
    cipher: Aes256Gcm,
}

impl SecretCodec {
    pub fn from_key(key: [u8; KEY_LEN]) -> Self {
        Self {
            cipher: Aes256Gcm::new_from_slice(&key).expect("AES-256 key length is fixed"),
        }
    }

    pub fn from_provider(provider: &dyn KeyProvider) -> Result<Self, GovError> {
        Ok(Self::from_key(provider.get_or_create()?))
    }

    pub fn encrypt(&self, namespace: &str, key: &str, plaintext: &str) -> Result<String, GovError> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let bound = aad(namespace, key);
        let ciphertext = self
            .cipher
            .encrypt(
                nonce,
                aes_gcm::aead::Payload {
                    msg: plaintext.as_bytes(),
                    aad: &bound,
                },
            )
            .map_err(|_| GovError::Io("secret encryption failed".to_string()))?;
        Ok(format!(
            "{ENVELOPE_PREFIX}.{}.{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(nonce_bytes),
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(ciphertext)
        ))
    }

    pub fn decrypt(&self, namespace: &str, key: &str, envelope: &str) -> Result<String, GovError> {
        let mut parts = envelope.split('.');
        let prefix = parts.next().unwrap_or_default();
        if prefix != ENVELOPE_PREFIX {
            return Err(GovError::Parse(
                "secret envelope has an unknown prefix".to_string(),
            ));
        }
        let nonce_b64 = parts
            .next()
            .ok_or_else(|| GovError::Parse("secret envelope is missing the nonce".to_string()))?;
        let ct_b64 = parts.next().ok_or_else(|| {
            GovError::Parse("secret envelope is missing the ciphertext".to_string())
        })?;
        if parts.next().is_some() {
            return Err(GovError::Parse(
                "secret envelope has extra parts".to_string(),
            ));
        }
        let nonce_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(nonce_b64)
            .map_err(|error| GovError::Parse(format!("secret nonce is corrupt: {error}")))?;
        if nonce_bytes.len() != NONCE_LEN {
            return Err(GovError::Parse("secret nonce has wrong length".to_string()));
        }
        let ciphertext = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(ct_b64)
            .map_err(|error| GovError::Parse(format!("secret ciphertext is corrupt: {error}")))?;
        let nonce = Nonce::from_slice(&nonce_bytes);
        let bound = aad(namespace, key);
        let plaintext = self
            .cipher
            .decrypt(
                nonce,
                aes_gcm::aead::Payload {
                    msg: &ciphertext,
                    aad: &bound,
                },
            )
            .map_err(|_| {
                GovError::Parse("cannot decrypt secret; key or AAD changed".to_string())
            })?;
        String::from_utf8(plaintext)
            .map_err(|error| GovError::Parse(format!("secret is not utf-8: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codec() -> SecretCodec {
        SecretCodec::from_key([7u8; KEY_LEN])
    }

    #[test]
    fn envelope_round_trips_and_is_prefixed() {
        let sealed = codec().encrypt("conn-1", "password", "t0psecret").unwrap();
        assert!(sealed.starts_with("govenv1."), "{sealed}");
        assert!(!sealed.contains("t0psecret"), "{sealed}");
        assert_eq!(
            codec().decrypt("conn-1", "password", &sealed).unwrap(),
            "t0psecret"
        );
    }

    #[test]
    fn aad_binds_connection_and_field() {
        let sealed = codec().encrypt("conn-1", "password", "secret").unwrap();
        assert!(codec().decrypt("conn-2", "password", &sealed).is_err());
        assert!(codec().decrypt("conn-1", "ssh", &sealed).is_err());
    }

    #[test]
    fn different_master_key_cannot_decrypt() {
        let sealed = codec().encrypt("conn-1", "password", "secret").unwrap();
        let other = SecretCodec::from_key([9u8; KEY_LEN]);
        assert!(other.decrypt("conn-1", "password", &sealed).is_err());
    }

    #[test]
    fn malformed_envelope_is_rejected() {
        assert!(codec().decrypt("c", "password", "plaintext").is_err());
        assert!(codec().decrypt("c", "password", "govenv1.onlytwo").is_err());
    }
}
