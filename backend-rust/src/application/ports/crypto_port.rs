use crate::domain::errors::DomainError;

pub trait CryptoPort: Send + Sync {
    fn encrypt(&self, plaintext: &str, aad_context: &str) -> Result<String, DomainError>;
    fn decrypt(&self, encrypted_payload: &str, aad_context: &str) -> Result<String, DomainError>;
    fn compute_blind_index(&self, raw_value: &str) -> String;
    fn hash_secret(&self, secret: &str) -> Result<String, DomainError>;
    fn verify_secret(&self, secret: &str, encoded_hash: &str) -> Result<bool, DomainError>;
}
