use serde::{Deserialize, Serialize};
use validator::Validate;

#[derive(Debug, Deserialize, Validate)]
pub struct SetupRequest {
    #[validate(length(min = 3, max = 32, message = "Username must be 3-32 characters"))]
    pub username: String,
    #[validate(length(min = 8, max = 128, message = "Password must be at least 8 characters"))]
    pub password: String,
    #[validate(length(min = 4, max = 6, message = "Action PIN must be 4-6 digits"))]
    pub action_pin: String,
}

#[derive(Debug, Deserialize, Validate)]
pub struct LoginRequest {
    #[validate(length(min = 1, max = 64, message = "Username is required"))]
    pub username: String,
    #[validate(length(min = 1, max = 128, message = "Password is required"))]
    pub password: String,
}

#[derive(Debug, Deserialize, Validate)]
pub struct UnlockActionsRequest {
    #[validate(length(min = 4, max = 6, message = "Action PIN must be 4-6 digits"))]
    pub pin: String,
}

#[derive(Debug, Deserialize, Validate)]
pub struct ChangePinRequest {
    #[validate(length(min = 4, max = 6, message = "Current PIN must be 4-6 digits"))]
    pub current_pin: String,
    #[validate(length(min = 4, max = 6, message = "New PIN must be 4-6 digits"))]
    pub new_pin: String,
}

#[derive(Debug, Serialize)]
pub struct AuthStatusResponse {
    pub initialized: bool,
    pub cookie_secure_mode: String,
    pub has_session_cookie: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthUserDto {
    pub id: String,
    pub username: String,
}

#[derive(Debug, Serialize)]
pub struct AuthSessionResponse {
    pub access_token: String,
    pub user: AuthUserDto,
}

#[derive(Debug, Serialize)]
pub struct AuthMeResponse {
    pub user: AuthUserDto,
    pub action_unlocked: bool,
    pub action_unlock_expires_at: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ActionUnlockResponse {
    pub action_token: String,
    pub expires_in_secs: i64,
    pub expires_at: i64,
}
