use chrono::{DateTime, Utc};
use sqlx::{Row, SqlitePool};

use crate::domain::entities::pc_profile::{
    AppPreferences, ConnectionMode, PcProfile, PcProfileSecretRecord,
};
use crate::domain::errors::DomainError;
use crate::domain::repositories::{BoxFuture, PcProfileRepository};

pub struct SqlitePcProfileRepository {
    pool: SqlitePool,
}

impl SqlitePcProfileRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

fn parse_ts(raw: &str) -> Result<DateTime<Utc>, DomainError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| DomainError::Database(format!("Invalid RFC3339 timestamp: {e}")))
}

fn map_row(r: &sqlx::sqlite::SqliteRow) -> Result<PcProfile, DomainError> {
    let encrypted_token: Option<String> = r.get("encrypted_token");
    let mode = ConnectionMode::from_db(r.get::<String, _>("mode").as_str());
    Ok(PcProfile {
        id: r.get("id"),
        name: r.get("name"),
        mode,
        endpoint_url: r.get("endpoint_url"),
        has_token: encrypted_token.is_some(),
        rustdesk_id: r.get("rustdesk_id"),
        os_label: r.get("os_label"),
        cpu_label: r.get("cpu_label"),
        is_default: r.get::<i64, _>("is_default") != 0,
        is_online: mode == ConnectionMode::Local,
        created_at: parse_ts(r.get::<String, _>("created_at").as_str())?,
        updated_at: parse_ts(r.get::<String, _>("updated_at").as_str())?,
    })
}

fn map_secret_row(r: &sqlx::sqlite::SqliteRow) -> Result<PcProfileSecretRecord, DomainError> {
    let encrypted_token: Option<String> = r.get("encrypted_token");
    let token_blind_index: Option<String> = r.get("token_blind_index");
    let profile = map_row(r)?;
    Ok(PcProfileSecretRecord {
        profile,
        encrypted_token,
        token_blind_index,
    })
}

impl PcProfileRepository for SqlitePcProfileRepository {
    fn list_profiles(&self) -> BoxFuture<'_, Result<Vec<PcProfile>, DomainError>> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT id, name, mode, endpoint_url, encrypted_token, rustdesk_id, os_label, cpu_label, is_default, created_at, updated_at
                 FROM pc_profiles
                 ORDER BY is_default DESC, created_at ASC",
            )
            .fetch_all(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            rows.iter().map(map_row).collect()
        })
    }

    fn ensure_local_profile(
        &self,
        name: String,
        os_label: String,
        cpu_label: String,
    ) -> BoxFuture<'_, Result<PcProfile, DomainError>> {
        Box::pin(async move {
            let now = Utc::now().to_rfc3339();
            let existing = sqlx::query("SELECT id FROM pc_profiles WHERE id = 'local'")
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;

            if existing.is_some() {
                sqlx::query(
                    "UPDATE pc_profiles SET os_label = ?, cpu_label = ?, updated_at = ? WHERE id = 'local'",
                )
                .bind(&os_label)
                .bind(&cpu_label)
                .bind(&now)
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            } else {
                sqlx::query(
                    "INSERT INTO pc_profiles (id, name, mode, endpoint_url, encrypted_token, token_blind_index, rustdesk_id, os_label, cpu_label, is_default, created_at, updated_at)
                     VALUES ('local', ?, 'local', NULL, NULL, NULL, NULL, ?, ?, 1, ?, ?)",
                )
                .bind(&name)
                .bind(&os_label)
                .bind(&cpu_label)
                .bind(&now)
                .bind(&now)
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            }

            let row = sqlx::query(
                "SELECT id, name, mode, endpoint_url, encrypted_token, rustdesk_id, os_label, cpu_label, is_default, created_at, updated_at
                 FROM pc_profiles WHERE id = 'local'",
            )
            .fetch_one(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            map_row(&row)
        })
    }

    fn get_profile_secret<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, Result<Option<PcProfileSecretRecord>, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, name, mode, endpoint_url, encrypted_token, token_blind_index, rustdesk_id, os_label, cpu_label, is_default, created_at, updated_at
                 FROM pc_profiles WHERE id = ?",
            )
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            row.as_ref().map(map_secret_row).transpose()
        })
    }

    fn find_by_token_blind_index<'a>(
        &'a self,
        blind_index: &'a str,
    ) -> BoxFuture<'a, Result<Option<PcProfileSecretRecord>, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, name, mode, endpoint_url, encrypted_token, token_blind_index, rustdesk_id, os_label, cpu_label, is_default, created_at, updated_at
                 FROM pc_profiles WHERE token_blind_index = ?",
            )
            .bind(blind_index)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            row.as_ref().map(map_secret_row).transpose()
        })
    }

    fn create_profile(
        &self,
        profile: PcProfile,
        encrypted_token: Option<String>,
        blind_index: Option<String>,
    ) -> BoxFuture<'_, Result<PcProfile, DomainError>> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO pc_profiles (id, name, mode, endpoint_url, encrypted_token, token_blind_index, rustdesk_id, os_label, cpu_label, is_default, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&profile.id)
            .bind(&profile.name)
            .bind(profile.mode.as_str())
            .bind(&profile.endpoint_url)
            .bind(&encrypted_token)
            .bind(&blind_index)
            .bind(&profile.rustdesk_id)
            .bind(&profile.os_label)
            .bind(&profile.cpu_label)
            .bind(if profile.is_default { 1_i64 } else { 0_i64 })
            .bind(profile.created_at.to_rfc3339())
            .bind(profile.updated_at.to_rfc3339())
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            Ok(PcProfile {
                has_token: encrypted_token.is_some(),
                ..profile
            })
        })
    }

    fn update_profile<'a>(
        &'a self,
        id: &'a str,
        name: String,
        mode: ConnectionMode,
        endpoint_url: Option<String>,
        rustdesk_id: Option<String>,
        encrypted_token: Option<Option<String>>,
        blind_index: Option<Option<String>>,
    ) -> BoxFuture<'a, Result<PcProfile, DomainError>> {
        Box::pin(async move {
            let now = Utc::now().to_rfc3339();
            let existing = self
                .get_profile_secret(id)
                .await?
                .ok_or_else(|| DomainError::NotFound(format!("PC profile '{id}' not found")))?;

            let next_enc_token = match encrypted_token {
                Some(inner) => inner,
                None => existing.encrypted_token,
            };
            let next_blind_idx = match blind_index {
                Some(inner) => inner,
                None => existing.token_blind_index,
            };

            let effective_mode = if id == "local" {
                ConnectionMode::Local
            } else {
                mode
            };

            sqlx::query(
                "UPDATE pc_profiles
                 SET name = ?, mode = ?, endpoint_url = ?, rustdesk_id = ?, encrypted_token = ?, token_blind_index = ?, updated_at = ?
                 WHERE id = ?",
            )
            .bind(&name)
            .bind(effective_mode.as_str())
            .bind(&endpoint_url)
            .bind(&rustdesk_id)
            .bind(&next_enc_token)
            .bind(&next_blind_idx)
            .bind(&now)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            let row = sqlx::query(
                "SELECT id, name, mode, endpoint_url, encrypted_token, rustdesk_id, os_label, cpu_label, is_default, created_at, updated_at
                 FROM pc_profiles WHERE id = ?",
            )
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            map_row(&row)
        })
    }

    fn update_profile_metadata<'a>(
        &'a self,
        id: &'a str,
        os_label: Option<String>,
        cpu_label: Option<String>,
    ) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            let now = Utc::now().to_rfc3339();
            sqlx::query(
                "UPDATE pc_profiles
                 SET os_label = COALESCE(?, os_label),
                     cpu_label = COALESCE(?, cpu_label),
                     updated_at = ?
                 WHERE id = ?",
            )
            .bind(&os_label)
            .bind(&cpu_label)
            .bind(&now)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(())
        })
    }

    fn delete_profile<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            if id == "local" {
                return Err(DomainError::Validation(
                    "Default local PC profile cannot be deleted".into(),
                ));
            }
            let res = sqlx::query("DELETE FROM pc_profiles WHERE id = ?")
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            if res.rows_affected() == 0 {
                return Err(DomainError::NotFound(format!("PC profile '{id}' not found")));
            }
            Ok(())
        })
    }

    fn get_preferences(&self) -> BoxFuture<'_, Result<AppPreferences, DomainError>> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT key, value FROM app_settings WHERE key IN ('default_start_page', 'update_speed')",
            )
            .fetch_all(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            let mut prefs = AppPreferences::default();
            for row in rows {
                let key: String = row.get("key");
                let val: String = row.get("value");
                match key.as_str() {
                    "default_start_page" => prefs.default_start_page = val,
                    "update_speed" => prefs.update_speed = val,
                    _ => {}
                }
            }
            Ok(prefs)
        })
    }

    fn save_preferences(
        &self,
        prefs: AppPreferences,
    ) -> BoxFuture<'_, Result<AppPreferences, DomainError>> {
        Box::pin(async move {
            let now = Utc::now().to_rfc3339();
            for (k, v) in [
                ("default_start_page", prefs.default_start_page.as_str()),
                ("update_speed", prefs.update_speed.as_str()),
            ] {
                sqlx::query(
                    "INSERT INTO app_settings (key, value, updated_at)
                     VALUES (?, ?, ?)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                )
                .bind(k)
                .bind(v)
                .bind(&now)
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            }
            Ok(prefs)
        })
    }
}
