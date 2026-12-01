use chrono::{DateTime, Utc};
use sqlx::{Row, SqlitePool};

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

fn parse_ts(raw: &str) -> Result<DateTime<Utc>, DomainError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| DomainError::Database(format!("Invalid RFC3339 timestamp: {e}")))
}

impl AuthRepository for SqliteAuthRepository {
    fn count_users(&self) -> BoxFuture<'_, Result<i64, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query("SELECT COUNT(*) AS cnt FROM admin_users")
                .fetch_one(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(row.get::<i64, _>("cnt"))
        })
    }

    fn find_by_username<'a>(
        &'a self,
        username: &'a str,
    ) -> BoxFuture<'a, Result<Option<AdminUser>, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, username, password_hash, pin_hash, created_at, updated_at
                 FROM admin_users WHERE lower(username) = lower(?)",
            )
            .bind(username)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            match row {
                Some(r) => Ok(Some(AdminUser {
                    id: r.get("id"),
                    username: r.get("username"),
                    password_hash: r.get("password_hash"),
                    pin_hash: r.get("pin_hash"),
                    created_at: parse_ts(r.get::<String, _>("created_at").as_str())?,
                    updated_at: parse_ts(r.get::<String, _>("updated_at").as_str())?,
                })),
                None => Ok(None),
            }
        })
    }

    fn find_by_id<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, Result<Option<AdminUser>, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, username, password_hash, pin_hash, created_at, updated_at
                 FROM admin_users WHERE id = ?",
            )
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            match row {
                Some(r) => Ok(Some(AdminUser {
                    id: r.get("id"),
                    username: r.get("username"),
                    password_hash: r.get("password_hash"),
                    pin_hash: r.get("pin_hash"),
                    created_at: parse_ts(r.get::<String, _>("created_at").as_str())?,
                    updated_at: parse_ts(r.get::<String, _>("updated_at").as_str())?,
                })),
                None => Ok(None),
            }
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
            let row = sqlx::query(
                "SELECT jti, user_id, family_id, revoked, expires_at, created_at
                 FROM refresh_tokens WHERE jti = ?",
            )
            .bind(jti)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            match row {
                Some(r) => Ok(Some(RefreshTokenRecord {
                    jti: r.get("jti"),
                    user_id: r.get("user_id"),
                    family_id: r.get("family_id"),
                    revoked: r.get::<i64, _>("revoked") != 0,
                    expires_at: parse_ts(r.get::<String, _>("expires_at").as_str())?,
                    created_at: parse_ts(r.get::<String, _>("created_at").as_str())?,
                })),
                None => Ok(None),
            }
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
