use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{Duration, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::application::ports::jwt_port::JwtPort;
use crate::domain::entities::auth::{TokenClaims, TokenKind};
use crate::domain::errors::DomainError;

#[derive(Debug, Serialize, Deserialize)]
struct JwtHeader {
    alg: String,
    typ: String,
}

#[derive(Clone)]
pub struct Ed25519JwtAdapter {
    signing_key: SigningKey,
    verifying_key: VerifyingKey,
    issuer: String,
}

impl Ed25519JwtAdapter {
    pub fn new(seed_hex: &str, issuer: impl Into<String>) -> Result<Self, DomainError> {
        let seed_vec = hex::decode(seed_hex.trim())
            .map_err(|_| DomainError::Crypto("Invalid hex in Ed25519 seed".into()))?;
        let seed: [u8; 32] = seed_vec
            .try_into()
            .map_err(|_| DomainError::Crypto("Ed25519 seed must be 32 bytes".into()))?;

        let signing_key = SigningKey::from_bytes(&seed);
        let verifying_key = signing_key.verifying_key();

        Ok(Self {
            signing_key,
            verifying_key,
            issuer: issuer.into(),
        })
    }

    fn sign_claims(&self, claims: &TokenClaims) -> Result<String, DomainError> {
        let header = JwtHeader {
            alg: "EdDSA".into(),
            typ: "JWT".into(),
        };
        let header_json = serde_json::to_vec(&header)
            .map_err(|_| DomainError::Crypto("Failed to serialize JWT header".into()))?;
        let claims_json = serde_json::to_vec(claims)
            .map_err(|_| DomainError::Crypto("Failed to serialize JWT claims".into()))?;

        let signing_input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header_json),
            URL_SAFE_NO_PAD.encode(claims_json)
        );
        let signature: Signature = self.signing_key.sign(signing_input.as_bytes());

        Ok(format!(
            "{}.{}",
            signing_input,
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        ))
    }
}

impl JwtPort for Ed25519JwtAdapter {
    fn issue_access_token(
        &self,
        user_id: &str,
        username: &str,
    ) -> Result<(String, String), DomainError> {
        let now = Utc::now();
        let jti = Uuid::now_v7().to_string();
        let claims = TokenClaims {
            sub: user_id.to_owned(),
            username: username.to_owned(),
            jti: jti.clone(),
            family_id: None,
            token_type: TokenKind::Access,
            iss: self.issuer.clone(),
            iat: now.timestamp(),
            exp: (now + Duration::minutes(15)).timestamp(),
        };
        let token = self.sign_claims(&claims)?;
        Ok((token, jti))
    }

    fn issue_refresh_token(
        &self,
        user_id: &str,
        username: &str,
        family_id: Option<String>,
    ) -> Result<(String, String, String, i64), DomainError> {
        let now = Utc::now();
        let jti = Uuid::now_v7().to_string();
        let fam = family_id.unwrap_or_else(|| Uuid::now_v7().to_string());
        let exp = (now + Duration::days(7)).timestamp();

        let claims = TokenClaims {
            sub: user_id.to_owned(),
            username: username.to_owned(),
            jti: jti.clone(),
            family_id: Some(fam.clone()),
            token_type: TokenKind::Refresh,
            iss: self.issuer.clone(),
            iat: now.timestamp(),
            exp,
        };
        let token = self.sign_claims(&claims)?;
        Ok((token, jti, fam, exp))
    }

    fn issue_action_token(
        &self,
        user_id: &str,
        username: &str,
        ttl_secs: i64,
    ) -> Result<(String, i64), DomainError> {
        let now = Utc::now();
        let exp = (now + Duration::seconds(ttl_secs)).timestamp();
        let claims = TokenClaims {
            sub: user_id.to_owned(),
            username: username.to_owned(),
            jti: Uuid::now_v7().to_string(),
            family_id: None,
            token_type: TokenKind::Action,
            iss: self.issuer.clone(),
            iat: now.timestamp(),
            exp,
        };
        let token = self.sign_claims(&claims)?;
        Ok((token, exp))
    }

    fn verify_token(&self, token: &str) -> Result<TokenClaims, DomainError> {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return Err(DomainError::Unauthorized("Malformed JWT".into()));
        }

        let header_bytes = URL_SAFE_NO_PAD
            .decode(parts[0])
            .map_err(|_| DomainError::Unauthorized("Invalid JWT header encoding".into()))?;
        let header: JwtHeader = serde_json::from_slice(&header_bytes)
            .map_err(|_| DomainError::Unauthorized("Invalid JWT header JSON".into()))?;
        if header.alg != "EdDSA" || header.typ != "JWT" {
            return Err(DomainError::Unauthorized("Unsupported JWT algorithm".into()));
        }

        let sig_bytes = URL_SAFE_NO_PAD
            .decode(parts[2])
            .map_err(|_| DomainError::Unauthorized("Invalid JWT signature encoding".into()))?;
        let sig_array: [u8; 64] = sig_bytes
            .try_into()
            .map_err(|_| DomainError::Unauthorized("Invalid Ed25519 signature length".into()))?;
        let signature = Signature::from_bytes(&sig_array);

        let signing_input = format!("{}.{}", parts[0], parts[1]);
        self.verifying_key
            .verify(signing_input.as_bytes(), &signature)
            .map_err(|_| DomainError::Unauthorized("Invalid token signature".into()))?;

        let claims_bytes = URL_SAFE_NO_PAD
            .decode(parts[1])
            .map_err(|_| DomainError::Unauthorized("Invalid JWT claims encoding".into()))?;
        let claims: TokenClaims = serde_json::from_slice(&claims_bytes)
            .map_err(|_| DomainError::Unauthorized("Invalid JWT claims JSON".into()))?;

        if claims.iss != self.issuer {
            return Err(DomainError::Unauthorized("Token issuer mismatch".into()));
        }
        if claims.exp <= Utc::now().timestamp() {
            return Err(DomainError::Unauthorized("Token expired".into()));
        }

        Ok(claims)
    }
}
