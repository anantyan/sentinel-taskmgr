use crate::domain::entities::auth::TokenClaims;
use crate::domain::errors::DomainError;

pub trait JwtPort: Send + Sync {
    fn issue_access_token(
        &self,
        user_id: &str,
        username: &str,
    ) -> Result<(String, String), DomainError>;

    fn issue_refresh_token(
        &self,
        user_id: &str,
        username: &str,
        family_id: Option<String>,
    ) -> Result<(String, String, String, i64), DomainError>;

    fn issue_action_token(
        &self,
        user_id: &str,
        username: &str,
        ttl_secs: i64,
    ) -> Result<(String, i64), DomainError>;

    fn verify_token(&self, token: &str) -> Result<TokenClaims, DomainError>;
}
