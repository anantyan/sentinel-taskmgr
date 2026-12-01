use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;

use crate::domain::entities::auth::{TokenClaims, TokenKind};
use crate::domain::errors::DomainError;
use crate::presentation::state::AppState;

#[derive(Debug, Clone)]
pub struct AuthenticatedAdmin {
    pub claims: TokenClaims,
}

impl FromRequestParts<AppState> for AuthenticatedAdmin {
    type Rejection = DomainError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| DomainError::Unauthorized("Missing Authorization header".into()))?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .or_else(|| auth_header.strip_prefix("bearer "))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| DomainError::Unauthorized("Invalid Bearer token format".into()))?;

        let claims = state.jwt.verify_token(token)?;
        if claims.token_type != TokenKind::Access {
            return Err(DomainError::Unauthorized(
                "Invalid token type for API access".into(),
            ));
        }

        Ok(Self { claims })
    }
}

#[derive(Debug, Clone)]
pub struct OptionalActionClaims(pub Option<TokenClaims>);

impl FromRequestParts<AppState> for OptionalActionClaims {
    type Rejection = DomainError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some(raw) = parts
            .headers
            .get("x-action-token")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|t| !t.is_empty())
        else {
            return Ok(Self(None));
        };

        match state.jwt.verify_token(raw) {
            Ok(claims) if claims.token_type == TokenKind::Action => Ok(Self(Some(claims))),
            _ => Ok(Self(None)),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RequireActionUnlocked {
    pub claims: TokenClaims,
}

impl FromRequestParts<AppState> for RequireActionUnlocked {
    type Rejection = DomainError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let raw = parts
            .headers
            .get("x-action-token")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                DomainError::PinRequired(
                    "Buka Action PIN Safety Lock terlebih dahulu untuk mengeksekusi kontrol OS".into(),
                )
            })?;

        let claims = state.jwt.verify_token(raw).map_err(|_| {
            DomainError::PinRequired("Action PIN kedaluwarsa atau tidak valid".into())
        })?;

        if claims.token_type != TokenKind::Action {
            return Err(DomainError::PinRequired(
                "Token otorisasi aksi tidak valid".into(),
            ));
        }

        Ok(Self { claims })
    }
}
