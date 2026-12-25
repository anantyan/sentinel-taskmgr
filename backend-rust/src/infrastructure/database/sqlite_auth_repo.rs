use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqlitePool};

use crate::domain::entities::auth::{AdminUser, RefreshTokenRecord};
use crate::domain::errors::DomainError;
use crate::domain::repositories::{AuthRepository, BoxFuture};

pub struct SqliteAuthRepository {
    pool: SqlitePool,
}

impl SqliteAuthRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct AdminUserRow {
    id: String,
    username: String,
    password_hash: String,
    pin_hash: String,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, FromRow)]
struct RefreshTokenRow {
    jti: String,
    user_id: String,
    family_id: String,
    revoked: i64,
    expires_at: String,
    created_at: String,
}

fn parse_ts(raw: &str) -> Result<DateTime<Utc>, DomainError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| DomainError::Database(format!("Invalid RFC3339 timestamp: {e}")))
}

impl TryFrom<AdminUserRow> for AdminUser {
    type Error = DomainError;

    fn try_from(r: AdminUserRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: r.id,
            username: r.username,
            password_hash: r.password_hash,
            pin_hash: r.pin_hash,
            created_at: parse_ts(r.created_at.as_str())?,
            updated_at: parse_ts(r.updated_at.as_str())?,
        })
    }
}

impl TryFrom<RefreshTokenRow> for RefreshTokenRecord {
    type Error = DomainError;

    fn try_from(r: RefreshTokenRow) -> Result<Self, Self::Error> {
        Ok(Self {
            jti: r.jti,
            user_id: r.user_id,
            family_id: r.family_id,
            revoked: r.revoked != 0,
            expires_at: parse_ts(r.expires_at.as_str())?,
            created_at: parse_ts(r.created_at.as_str())?,
        })
    }
}

impl AuthRepository for SqliteAuthRepository {
    fn count_users(&self) -> BoxFuture<'_, Result<i64, DomainError>> {
        Box::pin(async move {
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM admin_users")
                .fetch_one(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))
        })
    }

    fn find_by_username<'a>(
        &'a self,
        username: &'a str,
    ) -> BoxFuture<'a, Result<Option<AdminUser>, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query_as::<_, AdminUserRow>(
                "SELECT id, username, password_hash, pin_hash, created_at, updated_at
                 FROM admin_users WHERE lower(username) = lower(?)",
            )
            .bind(username)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            row.map(AdminUser::try_from).transpose()
        })
    }

    fn find_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, Result<Option<AdminUser>, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query_as::<_, AdminUserRow>(
                "SELECT id, username, password_hash, pin_hash, created_at, updated_at
                 FROM admin_users WHERE id = ?",
            )
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            row.map(AdminUser::try_from).transpose()
        })
    }

    fn create_user(&self, user: AdminUser) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO admin_users (id, username, password_hash, pin_hash, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(&user.id)
            .bind(&user.username)
            .bind(&user.password_hash)
            .bind(&user.pin_hash)
            .bind(user.created_at.to_rfc3339())
            .bind(user.updated_at.to_rfc3339())
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(())
        })
    }

    fn update_pin_hash<'a>(
        &'a self,
        user_id: &'a str,
        pin_hash: &'a str,
    ) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            let now = Utc::now().to_rfc3339();
            let result =
                sqlx::query("UPDATE admin_users SET pin_hash = ?, updated_at = ? WHERE id = ?")
                    .bind(pin_hash)
                    .bind(now)
                    .bind(user_id)
                    .execute(&self.pool)
                    .await
                    .map_err(|e| DomainError::Database(e.to_string()))?;
            if result.rows_affected() == 0 {
                return Err(DomainError::NotFound("Admin user not found".into()));
            }
            Ok(())
        })
    }

    fn save_refresh_token(
        &self,
        record: RefreshTokenRecord,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO refresh_tokens (jti, user_id, family_id, revoked, expires_at, created_at)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(&record.jti)
            .bind(&record.user_id)
            .bind(&record.family_id)
            .bind(if record.revoked { 1_i64 } else { 0_i64 })
            .bind(record.expires_at.to_rfc3339())
            .bind(record.created_at.to_rfc3339())
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(())
        })
    }

    fn find_refresh_token<'a>(
        &'a self,
        jti: &'a str,
    ) -> BoxFuture<'a, Result<Option<RefreshTokenRecord>, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query_as::<_, RefreshTokenRow>(
                "SELECT jti, user_id, family_id, revoked, expires_at, created_at
                 FROM refresh_tokens WHERE jti = ?",
            )
            .bind(jti)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            row.map(RefreshTokenRecord::try_from).transpose()
        })
    }

    fn revoke_refresh_token<'a>(&'a self, jti: &'a str) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            sqlx::query("UPDATE refresh_tokens SET revoked = 1 WHERE jti = ?")
                .bind(jti)
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(())
        })
    }

    fn revoke_refresh_family<'a>(
        &'a self,
        family_id: &'a str,
    ) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            sqlx::query("UPDATE refresh_tokens SET revoked = 1 WHERE family_id = ?")
                .bind(family_id)
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(())
        })
    }
}
