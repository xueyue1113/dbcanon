use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::backend::StorageError;

pub const ENVELOPE_MAGIC: &[u8; 4] = b"DBC1";
pub const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;

pub fn derive_key_from_passphrase(passphrase: &str) -> [u8; KEY_LEN] {
    let mut hasher = Sha256::new();
    hasher.update(passphrase.as_bytes());
    let digest = hasher.finalize();
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&digest);
    key
}

pub fn encrypt_bytes(
    plaintext: &[u8],
    key_bytes: &[u8; KEY_LEN],
    nonce_bytes: &[u8; NONCE_LEN],
) -> Vec<u8> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key_bytes));
    let nonce = Nonce::from_slice(nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .unwrap_or_else(|_| Vec::new());
    let mut out = Vec::with_capacity(ENVELOPE_MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.extend_from_slice(nonce_bytes);
    out.extend_from_slice(&ciphertext);
    out
}

pub fn decrypt_bytes(blob: &[u8], key_bytes: &[u8; KEY_LEN]) -> Result<Vec<u8>, StorageError> {
    let header_len = ENVELOPE_MAGIC.len() + NONCE_LEN;
    if blob.len() < header_len || &blob[..4] != ENVELOPE_MAGIC {
        return Err(StorageError::Crypto(
            "invalid encrypted envelope header".to_string(),
        ));
    }
    let nonce = Nonce::from_slice(&blob[4..header_len]);
    let ciphertext = &blob[header_len..];
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key_bytes));
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| StorageError::Crypto("decryption authentication failed".to_string()))
}

pub fn encrypt_to_base64(
    plaintext: &[u8],
    key_bytes: &[u8; KEY_LEN],
    nonce_bytes: &[u8; NONCE_LEN],
) -> String {
    STANDARD.encode(encrypt_bytes(plaintext, key_bytes, nonce_bytes))
}

pub fn decrypt_from_base64(
    encoded: &str,
    key_bytes: &[u8; KEY_LEN],
) -> Result<Vec<u8>, StorageError> {
    let blob = STANDARD
        .decode(encoded.trim())
        .map_err(|e| StorageError::Crypto(format!("invalid base64 payload: {e}")))?;
    decrypt_bytes(&blob, key_bytes)
}
