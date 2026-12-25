use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::domain::entities::watchdog::AuditLogEntry;
use crate::domain::errors::DomainError;
use crate::domain::repositories::{AuditRepository, BoxFuture};

pub struct SqliteAuditRepository {
    pool: SqlitePool,
}

impl SqliteAuditRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct AuditLogRow {
    id: String,
    pc_id: String,
    actor: String,
    action: String,
    target: String,
    outcome: String,
    detail_json: Option<String>,
    created_at: String,
}

fn parse_ts(raw: &str) -> Result<DateTime<Utc>, DomainError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| DomainError::Database(format!("Invalid RFC3339 timestamp: {e}")))
}

impl TryFrom<AuditLogRow> for AuditLogEntry {
    type Error = DomainError;

    fn try_from(r: AuditLogRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: r.id,
            pc_id: r.pc_id,
            actor: r.actor,
            action: r.action,
            target: r.target,
            outcome: r.outcome,
            detail_json: r.detail_json,
            created_at: parse_ts(r.created_at.as_str())?,
        })
    }
}

impl AuditRepository for SqliteAuditRepository {
    fn record_audit(
        &self,
        pc_id: String,
        actor: String,
        action: String,
        target: String,
        outcome: String,
        detail_json: Option<String>,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            let id = Uuid::now_v7().to_string();
            let now = Utc::now().to_rfc3339();
            sqlx::query(
                "INSERT INTO audit_logs (id, pc_id, actor, action, target, outcome, detail_json, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(id)
            .bind(pc_id)
            .bind(actor)
            .bind(action)
            .bind(target)
            .bind(outcome)
            .bind(detail_json)
            .bind(now)
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(())
        })
    }

    fn list_audits<'a>(
        &'a self,
        pc_id: &'a str,
        limit: i64,
    ) -> BoxFuture<'a, Result<Vec<AuditLogEntry>, DomainError>> {
        Box::pin(async move {
            let capped = limit.clamp(1, 500);
            let rows = sqlx::query_as::<_, AuditLogRow>(
                "SELECT id, pc_id, actor, action, target, outcome, detail_json, created_at
                 FROM audit_logs
                 WHERE pc_id = ?
                 ORDER BY created_at DESC
                 LIMIT ?",
            )
            .bind(pc_id)
            .bind(capped)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            rows.into_iter().map(AuditLogEntry::try_from).collect()
        })
    }
}
