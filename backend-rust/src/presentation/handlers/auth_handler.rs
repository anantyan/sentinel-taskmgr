use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde_json::json;

use crate::application::dtos::auth_dto::{
    ActionUnlockResponse, AuthMeResponse, AuthSessionResponse, AuthStatusResponse, AuthUserDto,
    ChangePinRequest, LoginRequest, SetupRequest, UnlockActionsRequest,
};
use crate::application::use_cases::auth_use_cases;
use crate::config::CookieSecureMode;
use crate::domain::errors::DomainError;
use crate::presentation::middlewares::jwt_auth::{AuthenticatedAdmin, OptionalActionClaims};
use crate::presentation::state::AppState;

pub const REFRESH_COOKIE_NAME: &str = "sentinel_refresh";

fn resolve_cookie_secure(mode: CookieSecureMode, headers: &HeaderMap) -> bool {
    match mode {
        CookieSecureMode::True => true,
        CookieSecureMode::False => false,
        CookieSecureMode::Auto => {
            if let Some(proto) = headers
                .get("x-forwarded-proto")
                .and_then(|v| v.to_str().ok())
            {
                if proto
                    .split(',')
                    .any(|p| p.trim().eq_ignore_ascii_case("https"))
                {
                    return true;
                }
            }
            if let Some(fwd) = headers.get("forwarded").and_then(|v| v.to_str().ok()) {
                if fwd.to_ascii_lowercase().contains("proto=https") {
                    return true;
                }
            }
            false
        }
    }
}

fn build_refresh_cookie(
    token: String,
    max_age_secs: i64,
    secure: bool,
) -> Cookie<'static> {
    Cookie::build((REFRESH_COOKIE_NAME, token))
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(secure)
        .path("/api/v1/auth")
        .max_age(time::Duration::seconds(max_age_secs))
        .build()
}

fn clear_refresh_cookie(secure: bool) -> Cookie<'static> {
    Cookie::build((REFRESH_COOKIE_NAME, ""))
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(secure)
        .path("/api/v1/auth")
        .max_age(time::Duration::seconds(0))
        .build()
}

pub async fn get_auth_status(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<AuthStatusResponse>, DomainError> {
    let count = state.auth_repo.count_users().await?;
    Ok(Json(AuthStatusResponse {
        initialized: count > 0,
        cookie_secure_mode: state.config.cookie_secure.as_str().to_owned(),
        has_session_cookie: jar.get(REFRESH_COOKIE_NAME).is_some(),
    }))
}

pub async fn setup_admin(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(payload): Json<SetupRequest>,
) -> Result<(StatusCode, CookieJar, Json<AuthSessionResponse>), DomainError> {
    let issued = auth_use_cases::setup_initial_admin(
        state.auth_repo.as_ref(),
        state.audit_repo.as_ref(),
        state.crypto.as_ref(),
        state.jwt.as_ref(),
        payload,
    )
    .await?;

    let secure = resolve_cookie_secure(state.config.cookie_secure, &headers);
    let updated_jar = jar.add(build_refresh_cookie(
        issued.refresh_token,
        issued.refresh_max_age_secs,
        secure,
    ));

    Ok((StatusCode::CREATED, updated_jar, Json(issued.response)))
}

pub async fn login_admin(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(payload): Json<LoginRequest>,
) -> Result<(CookieJar, Json<AuthSessionResponse>), DomainError> {
    let issued = auth_use_cases::login_admin(
        state.auth_repo.as_ref(),
        state.audit_repo.as_ref(),
        state.crypto.as_ref(),
        state.jwt.as_ref(),
        payload,
    )
    .await?;

    let secure = resolve_cookie_secure(state.config.cookie_secure, &headers);
    let updated_jar = jar.add(build_refresh_cookie(
        issued.refresh_token,
        issued.refresh_max_age_secs,
        secure,
    ));

    Ok((updated_jar, Json(issued.response)))
}

pub async fn refresh_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<(CookieJar, Json<AuthSessionResponse>), DomainError> {
    let raw_refresh = jar
        .get(REFRESH_COOKIE_NAME)
        .map(|c| c.value().to_owned())
        .ok_or_else(|| DomainError::Unauthorized("Missing refresh cookie".into()))?;

    let issued = auth_use_cases::refresh_session(
        state.auth_repo.as_ref(),
        state.jwt.as_ref(),
        &raw_refresh,
    )
    .await?;

    let secure = resolve_cookie_secure(state.config.cookie_secure, &headers);
    let updated_jar = jar.add(build_refresh_cookie(
        issued.refresh_token,
        issued.refresh_max_age_secs,
        secure,
    ));

    Ok((updated_jar, Json(issued.response)))
}

pub async fn logout_admin(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<(CookieJar, Json<serde_json::Value>), DomainError> {
    let raw_refresh = jar.get(REFRESH_COOKIE_NAME).map(|c| c.value().to_owned());
    auth_use_cases::logout_session(
        state.auth_repo.as_ref(),
        state.jwt.as_ref(),
        raw_refresh.as_deref(),
    )
    .await?;

    let secure = resolve_cookie_secure(state.config.cookie_secure, &headers);
    let updated_jar = jar.add(clear_refresh_cookie(secure));
    Ok((updated_jar, Json(json!({ "ok": true }))))
}

pub async fn get_me(
    auth: AuthenticatedAdmin,
    action_claims: OptionalActionClaims,
) -> Json<AuthMeResponse> {
    let (action_unlocked, action_unlock_expires_at) = match action_claims.0 {
        Some(c) if c.sub == auth.claims.sub => (true, Some(c.exp)),
        _ => (false, None),
    };

    Json(AuthMeResponse {
        user: AuthUserDto {
            id: auth.claims.sub,
            username: auth.claims.username,
        },
        action_unlocked,
        action_unlock_expires_at,
    })
}

pub async fn unlock_actions(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    Json(payload): Json<UnlockActionsRequest>,
) -> Result<Json<ActionUnlockResponse>, DomainError> {
    let res = auth_use_cases::unlock_destructive_actions(
        state.auth_repo.as_ref(),
        state.audit_repo.as_ref(),
        state.crypto.as_ref(),
        state.jwt.as_ref(),
        &auth.claims.sub,
        payload,
    )
    .await?;
    Ok(Json(res))
}

pub async fn change_pin(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    Json(payload): Json<ChangePinRequest>,
) -> Result<Json<serde_json::Value>, DomainError> {
    auth_use_cases::change_action_pin(
        state.auth_repo.as_ref(),
        state.audit_repo.as_ref(),
        state.crypto.as_ref(),
        &auth.claims.sub,
        payload,
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}
