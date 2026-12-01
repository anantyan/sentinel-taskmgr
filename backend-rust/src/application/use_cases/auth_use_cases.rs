use chrono::{DateTime, Utc};
use uuid::Uuid;
use validator::Validate;

use crate::application::dtos::auth_dto::{
    ActionUnlockResponse, AuthSessionResponse, AuthUserDto, ChangePinRequest, LoginRequest,
    SetupRequest, UnlockActionsRequest,
};
use crate::application::ports::crypto_port::CryptoPort;
use crate::application::ports::jwt_port::JwtPort;
use crate::domain::entities::auth::{AdminUser, RefreshTokenRecord, TokenKind};
use crate::domain::errors::DomainError;
use crate::domain::repositories::{AuditRepository, AuthRepository};

pub struct IssuedSession {
    pub response: AuthSessionResponse,
    pub refresh_token: String,
    pub refresh_max_age_secs: i64,
}

fn validate_pin_digits(pin: &str) -> Result<(), DomainError> {
    if !(4..=6).contains(&pin.len()) || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err(DomainError::Validation(
            "Action PIN must be 4 to 6 numeric digits".into(),
        ));
    }
    Ok(())
}

pub async fn setup_initial_admin(
    auth_repo: &dyn AuthRepository,
    audit_repo: &dyn AuditRepository,
    crypto: &dyn CryptoPort,
    jwt: &dyn JwtPort,
    req: SetupRequest,
) -> Result<IssuedSession, DomainError> {
    req.validate()
        .map_err(|e| DomainError::Validation(e.to_string()))?;
    validate_pin_digits(&req.action_pin)?;

    let username = req.username.trim().to_owned();
    if username.len() < 3 {
        return Err(DomainError::Validation(
            "Username must be at least 3 characters".into(),
        ));
    }

    let existing_count = auth_repo.count_users().await?;
    if existing_count > 0 {
        return Err(DomainError::Conflict(
            "Sentinel Task Manager is already initialized".into(),
        ));
    }

    let now = Utc::now();
    let user_id = Uuid::now_v7().to_string();
    let password_hash = crypto.hash_secret(&req.password)?;
    let pin_hash = crypto.hash_secret(&req.action_pin)?;

    let user = AdminUser {
        id: user_id.clone(),
        username: username.clone(),
        password_hash,
        pin_hash,
        created_at: now,
        updated_at: now,
    };

    auth_repo.create_user(user.clone()).await?;
    let _ = audit_repo
        .record_audit(
            "local".into(),
            username.clone(),
            "auth.setup".into(),
            username.clone(),
            "success".into(),
            None,
        )
        .await;

    issue_tokens_for_user(auth_repo, jwt, &user, None).await
}

pub async fn login_admin(
    auth_repo: &dyn AuthRepository,
    audit_repo: &dyn AuditRepository,
    crypto: &dyn CryptoPort,
    jwt: &dyn JwtPort,
    req: LoginRequest,
) -> Result<IssuedSession, DomainError> {
    req.validate()
        .map_err(|e| DomainError::Validation(e.to_string()))?;

    let username = req.username.trim();
    let user = auth_repo
        .find_by_username(username)
        .await?
        .ok_or_else(|| DomainError::Unauthorized("Invalid username or password".into()))?;

    if !crypto.verify_secret(&req.password, &user.password_hash)? {
        let _ = audit_repo
            .record_audit(
                "local".into(),
                username.to_owned(),
                "auth.login".into(),
                username.to_owned(),
                "denied".into(),
                None,
            )
            .await;
        return Err(DomainError::Unauthorized(
            "Invalid username or password".into(),
        ));
    }

    let _ = audit_repo
        .record_audit(
            "local".into(),
            user.username.clone(),
            "auth.login".into(),
            user.username.clone(),
            "success".into(),
            None,
        )
        .await;

    issue_tokens_for_user(auth_repo, jwt, &user, None).await
}

pub async fn refresh_session(
    auth_repo: &dyn AuthRepository,
    jwt: &dyn JwtPort,
    raw_refresh_token: &str,
) -> Result<IssuedSession, DomainError> {
    let claims = jwt.verify_token(raw_refresh_token)?;
    if claims.token_type != TokenKind::Refresh {
        return Err(DomainError::Unauthorized("Invalid token type".into()));
    }

    let stored = auth_repo
        .find_refresh_token(&claims.jti)
        .await?
        .ok_or_else(|| DomainError::Unauthorized("Refresh session not found".into()))?;

    if stored.revoked {
        // Token reuse detected -> revoke entire token family
        auth_repo.revoke_refresh_family(&stored.family_id).await?;
        return Err(DomainError::Unauthorized(
            "Refresh token reuse detected; session revoked".into(),
        ));
    }

    if stored.expires_at <= Utc::now() {
        return Err(DomainError::Unauthorized("Refresh session expired".into()));
    }

    auth_repo.revoke_refresh_token(&stored.jti).await?;

    let user = auth_repo
        .find_by_id(&stored.user_id)
        .await?
        .ok_or_else(|| DomainError::Unauthorized("User account no longer exists".into()))?;

    issue_tokens_for_user(auth_repo, jwt, &user, Some(stored.family_id)).await
}

pub async fn logout_session(
    auth_repo: &dyn AuthRepository,
    jwt: &dyn JwtPort,
    raw_refresh_token: Option<&str>,
) -> Result<(), DomainError> {
    if let Some(token) = raw_refresh_token {
        if let Ok(claims) = jwt.verify_token(token) {
            if let Some(family_id) = claims.family_id {
                auth_repo.revoke_refresh_family(&family_id).await?;
            } else {
                auth_repo.revoke_refresh_token(&claims.jti).await?;
            }
        }
    }
    Ok(())
}

pub async fn unlock_destructive_actions(
    auth_repo: &dyn AuthRepository,
    audit_repo: &dyn AuditRepository,
    crypto: &dyn CryptoPort,
    jwt: &dyn JwtPort,
    user_id: &str,
    req: UnlockActionsRequest,
) -> Result<ActionUnlockResponse, DomainError> {
    req.validate()
        .map_err(|e| DomainError::Validation(e.to_string()))?;
    validate_pin_digits(&req.pin)?;

    let user = auth_repo
        .find_by_id(user_id)
        .await?
        .ok_or_else(|| DomainError::Unauthorized("Session user not found".into()))?;

    if !crypto.verify_secret(&req.pin, &user.pin_hash)? {
        let _ = audit_repo
            .record_audit(
                "local".into(),
                user.username.clone(),
                "auth.unlock_actions".into(),
                "action_pin".into(),
                "denied".into(),
                None,
            )
            .await;
        return Err(DomainError::Unauthorized("Incorrect Action PIN".into()));
    }

    const TTL_SECS: i64 = 300; // 5 minutes
    let (action_token, expires_at) = jwt.issue_action_token(&user.id, &user.username, TTL_SECS)?;

    let _ = audit_repo
        .record_audit(
            "local".into(),
            user.username,
            "auth.unlock_actions".into(),
            "action_pin".into(),
            "unlocked".into(),
            None,
        )
        .await;

    Ok(ActionUnlockResponse {
        action_token,
        expires_in_secs: TTL_SECS,
        expires_at,
    })
}

pub async fn change_action_pin(
    auth_repo: &dyn AuthRepository,
    audit_repo: &dyn AuditRepository,
    crypto: &dyn CryptoPort,
    user_id: &str,
    req: ChangePinRequest,
) -> Result<(), DomainError> {
    req.validate()
        .map_err(|e| DomainError::Validation(e.to_string()))?;
    validate_pin_digits(&req.current_pin)?;
    validate_pin_digits(&req.new_pin)?;

    let user = auth_repo
        .find_by_id(user_id)
        .await?
        .ok_or_else(|| DomainError::Unauthorized("Session user not found".into()))?;

    if !crypto.verify_secret(&req.current_pin, &user.pin_hash)? {
        let _ = audit_repo
            .record_audit(
                "local".into(),
                user.username.clone(),
                "auth.change_pin".into(),
                "action_pin".into(),
                "denied".into(),
                None,
            )
            .await;
        return Err(DomainError::Unauthorized(
            "Current Action PIN is incorrect".into(),
        ));
    }

    let new_pin_hash = crypto.hash_secret(&req.new_pin)?;
    auth_repo.update_pin_hash(&user.id, &new_pin_hash).await?;

    let _ = audit_repo
        .record_audit(
            "local".into(),
            user.username,
            "auth.change_pin".into(),
            "action_pin".into(),
            "success".into(),
            None,
        )
        .await;

    Ok(())
}

async fn issue_tokens_for_user(
    auth_repo: &dyn AuthRepository,
    jwt: &dyn JwtPort,
    user: &AdminUser,
    family_id: Option<String>,
) -> Result<IssuedSession, DomainError> {
    let (access_token, _) = jwt.issue_access_token(&user.id, &user.username)?;
    let (refresh_token, refresh_jti, fam, refresh_exp_ts) =
        jwt.issue_refresh_token(&user.id, &user.username, family_id)?;

    let expires_at = DateTime::from_timestamp(refresh_exp_ts, 0)
        .ok_or_else(|| DomainError::Internal("Invalid refresh expiry timestamp".into()))?;
    let max_age = (expires_at - Utc::now()).num_seconds().max(0);

    auth_repo
        .save_refresh_token(RefreshTokenRecord {
            jti: refresh_jti,
            user_id: user.id.clone(),
            family_id: fam,
            revoked: false,
            expires_at,
            created_at: Utc::now(),
        })
        .await?;

    Ok(IssuedSession {
        response: AuthSessionResponse {
            access_token,
            user: AuthUserDto {
                id: user.id.clone(),
                username: user.username.clone(),
            },
        },
        refresh_token,
        refresh_max_age_secs: max_age,
    })
}
