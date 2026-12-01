use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Key, Nonce,
};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;

use crate::application::ports::crypto_port::CryptoPort;
use crate::domain::errors::DomainError;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
pub struct AesGcmCryptoAdapter {
    master_key: [u8; 32],
    hmac_secret: [u8; 32],
}

impl AesGcmCryptoAdapter {
    pub fn new(master_key_hex: &str, hmac_secret_hex: &str) -> Result<Self, DomainError> {
        let master_vec = hex::decode(master_key_hex.trim())
            .map_err(|_| DomainError::Crypto("Invalid hex in AES master key".into()))?;
        let hmac_vec = hex::decode(hmac_secret_hex.trim())
            .map_err(|_| DomainError::Crypto("Invalid hex in HMAC secret".into()))?;

        let master_key: [u8; 32] = master_vec
            .try_into()
            .map_err(|_| DomainError::Crypto("AES master key must be 32 bytes".into()))?;
        let hmac_secret: [u8; 32] = hmac_vec
            .try_into()
            .map_err(|_| DomainError::Crypto("HMAC secret must be 32 bytes".into()))?;

        Ok(Self {
            master_key,
            hmac_secret,
        })
    }
}

impl CryptoPort for AesGcmCryptoAdapter {
    fn encrypt(&self, plaintext: &str, aad_context: &str) -> Result<String, DomainError> {
        let key = Key::<Aes256Gcm>::from_slice(&self.master_key);
        let cipher = Aes256Gcm::new(key);

        let mut nonce_bytes = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let payload = Payload {
            msg: plaintext.as_bytes(),
            aad: aad_context.as_bytes(),
        };

        let ciphertext = cipher
            .encrypt(nonce, payload)
            .map_err(|_| DomainError::Crypto("AES-256-GCM encryption failed".into()))?;

        Ok(format!(
            "v1:{}:{}",
            hex::encode(nonce_bytes),
            hex::encode(ciphertext)
        ))
    }

    fn decrypt(&self, encrypted_payload: &str, aad_context: &str) -> Result<String, DomainError> {
        let parts: Vec<&str> = encrypted_payload.split(':').collect();
        if parts.len() != 3 || parts[0] != "v1" {
            return Err(DomainError::Crypto("Malformed ciphertext envelope".into()));
        }

        let nonce_bytes =
            hex::decode(parts[1]).map_err(|_| DomainError::Crypto("Invalid nonce hex".into()))?;
        let ciphertext = hex::decode(parts[2])
            .map_err(|_| DomainError::Crypto("Invalid ciphertext hex".into()))?;

        if nonce_bytes.len() != 12 {
            return Err(DomainError::Crypto("Invalid AES-GCM nonce length".into()));
        }

        let key = Key::<Aes256Gcm>::from_slice(&self.master_key);
        let cipher = Aes256Gcm::new(key);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let payload = Payload {
            msg: &ciphertext,
            aad: aad_context.as_bytes(),
        };

        let plaintext = cipher
            .decrypt(nonce, payload)
            .map_err(|_| DomainError::Crypto("AES-256-GCM decryption failed".into()))?;

        String::from_utf8(plaintext)
            .map_err(|_| DomainError::Crypto("Decrypted value is not valid UTF-8".into()))
    }

    fn compute_blind_index(&self, raw_value: &str) -> String {
        let normalized = raw_value.trim().to_lowercase();
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.hmac_secret)
            .expect("HMAC-SHA256 accepts fixed 32-byte key");
        mac.update(normalized.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    fn hash_secret(&self, secret: &str) -> Result<String, DomainError> {
        let salt = SaltString::generate(&mut OsRng);
        let params = Params::new(65536, 3, 4, None)
            .map_err(|_| DomainError::Crypto("Invalid Argon2id parameters".into()))?;
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);

        argon2
            .hash_password(secret.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|_| DomainError::Crypto("Argon2id hashing failed".into()))
    }

    fn verify_secret(&self, secret: &str, encoded_hash: &str) -> Result<bool, DomainError> {
        let parsed = PasswordHash::new(encoded_hash)
            .map_err(|_| DomainError::Unauthorized("Invalid credential hash".into()))?;
        Ok(Argon2::default()
            .verify_password(secret.as_bytes(), &parsed)
            .is_ok())
    }
}
