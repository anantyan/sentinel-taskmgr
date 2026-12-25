use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::domain::entities::watchdog::{
    SpikeEvent, UpdateWatchdogRuleRequest, WatchdogAction, WatchdogMetric, WatchdogRule,
    WhitelistEntry,
};
use crate::domain::errors::DomainError;
use crate::domain::repositories::{BoxFuture, WatchdogRepository};

pub struct SqliteWatchdogRepository {
    pool: SqlitePool,
}

impl SqliteWatchdogRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(Debug, FromRow)]
struct WatchdogRuleRow {
    id: String,
    pc_id: String,
    name: String,
    enabled: i64,
    metric: String,
    threshold: f64,
    duration_secs: i64,
    process_pattern: Option<String>,
    action: String,
    cooldown_secs: i64,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, FromRow)]
struct WhitelistEntryRow {
    id: String,
    pc_id: String,
    process_name: String,
    reason: Option<String>,
    created_at: String,
}

#[derive(Debug, FromRow)]
struct SpikeEventRow {
    id: String,
    pc_id: String,
    rule_id: Option<String>,
    metric: String,
    observed_value: f64,
    process_name: Option<String>,
    pid: Option<i64>,
    action_taken: String,
    created_at: String,
}

fn parse_ts(raw: &str) -> Result<DateTime<Utc>, DomainError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| DomainError::Database(format!("Invalid RFC3339 timestamp: {e}")))
}

impl TryFrom<WatchdogRuleRow> for WatchdogRule {
    type Error = DomainError;

    fn try_from(r: WatchdogRuleRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: r.id,
            pc_id: r.pc_id,
            name: r.name,
            enabled: r.enabled != 0,
            metric: WatchdogMetric::from_db(r.metric.as_str()),
            threshold: r.threshold,
            duration_secs: r.duration_secs,
            process_pattern: r.process_pattern,
            action: WatchdogAction::from_db(r.action.as_str()),
            cooldown_secs: r.cooldown_secs,
            created_at: parse_ts(r.created_at.as_str())?,
            updated_at: parse_ts(r.updated_at.as_str())?,
        })
    }
}

impl TryFrom<WhitelistEntryRow> for WhitelistEntry {
    type Error = DomainError;

    fn try_from(r: WhitelistEntryRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: r.id,
            pc_id: r.pc_id,
            process_name: r.process_name,
            reason: r.reason,
            created_at: parse_ts(r.created_at.as_str())?,
        })
    }
}

impl TryFrom<SpikeEventRow> for SpikeEvent {
    type Error = DomainError;

    fn try_from(r: SpikeEventRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: r.id,
            pc_id: r.pc_id,
            rule_id: r.rule_id,
            metric: r.metric,
            observed_value: r.observed_value,
            process_name: r.process_name,
            pid: r.pid.and_then(|v| u32::try_from(v).ok()),
            action_taken: r.action_taken,
            created_at: parse_ts(r.created_at.as_str())?,
        })
    }
}

impl WatchdogRepository for SqliteWatchdogRepository {
    fn list_rules<'a>(
        &'a self,
        pc_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<WatchdogRule>, DomainError>> {
        Box::pin(async move {
            let rows = sqlx::query_as::<_, WatchdogRuleRow>(
                "SELECT id, pc_id, name, enabled, metric, threshold, duration_secs, process_pattern, action, cooldown_secs, created_at, updated_at
                 FROM watchdog_rules
                 WHERE pc_id = ?
                 ORDER BY created_at ASC",
            )
            .bind(pc_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            rows.into_iter().map(WatchdogRule::try_from).collect()
        })
    }

    fn create_rule(&self, rule: WatchdogRule) -> BoxFuture<'_, Result<WatchdogRule, DomainError>> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO watchdog_rules (id, pc_id, name, enabled, metric, threshold, duration_secs, process_pattern, action, cooldown_secs, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&rule.id)
            .bind(&rule.pc_id)
            .bind(&rule.name)
            .bind(if rule.enabled { 1_i64 } else { 0_i64 })
            .bind(rule.metric.as_str())
            .bind(rule.threshold)
            .bind(rule.duration_secs)
            .bind(&rule.process_pattern)
            .bind(rule.action.as_str())
            .bind(rule.cooldown_secs)
            .bind(rule.created_at.to_rfc3339())
            .bind(rule.updated_at.to_rfc3339())
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(rule)
        })
    }

    fn update_rule<'a>(
        &'a self,
        id: &'a str,
        req: UpdateWatchdogRuleRequest,
    ) -> BoxFuture<'a, Result<WatchdogRule, DomainError>> {
        Box::pin(async move {
            let row = sqlx::query_as::<_, WatchdogRuleRow>(
                "SELECT id, pc_id, name, enabled, metric, threshold, duration_secs, process_pattern, action, cooldown_secs, created_at, updated_at
                 FROM watchdog_rules WHERE id = ?",
            )
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?
            .ok_or_else(|| DomainError::NotFound(format!("Watchdog rule '{id}' tidak ditemukan")))?;

            let mut rule = WatchdogRule::try_from(row)?;
            if let Some(name) = req.name {
                let trimmed = name.trim();
                if trimmed.is_empty() {
                    return Err(DomainError::Validation("Nama rule tidak boleh kosong".into()));
                }
                rule.name = trimmed.to_owned();
            }
            if let Some(enabled) = req.enabled {
                rule.enabled = enabled;
            }
            if let Some(metric) = req.metric {
                rule.metric = metric;
            }
            if let Some(threshold) = req.threshold {
                if !threshold.is_finite() || threshold <= 0.0 {
                    return Err(DomainError::Validation("Threshold harus > 0".into()));
                }
                rule.threshold = threshold;
            }
            if let Some(duration_secs) = req.duration_secs {
                if duration_secs < 1 {
                    return Err(DomainError::Validation("Duration minimal 1 detik".into()));
                }
                rule.duration_secs = duration_secs;
            }
            if let Some(pattern) = req.process_pattern {
                let trimmed = pattern.trim().to_owned();
                rule.process_pattern = if trimmed.is_empty() { None } else { Some(trimmed) };
            }
            if let Some(action) = req.action {
                rule.action = action;
            }
            if let Some(cooldown_secs) = req.cooldown_secs {
                if cooldown_secs < 5 {
                    return Err(DomainError::Validation("Cooldown minimal 5 detik".into()));
                }
                rule.cooldown_secs = cooldown_secs;
            }
            rule.updated_at = Utc::now();

            sqlx::query(
                "UPDATE watchdog_rules
                 SET name = ?, enabled = ?, metric = ?, threshold = ?, duration_secs = ?, process_pattern = ?, action = ?, cooldown_secs = ?, updated_at = ?
                 WHERE id = ?",
            )
            .bind(&rule.name)
            .bind(if rule.enabled { 1_i64 } else { 0_i64 })
            .bind(rule.metric.as_str())
            .bind(rule.threshold)
            .bind(rule.duration_secs)
            .bind(&rule.process_pattern)
            .bind(rule.action.as_str())
            .bind(rule.cooldown_secs)
            .bind(rule.updated_at.to_rfc3339())
            .bind(&rule.id)
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            Ok(rule)
        })
    }

    fn delete_rule<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            let res = sqlx::query("DELETE FROM watchdog_rules WHERE id = ?")
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            if res.rows_affected() == 0 {
                return Err(DomainError::NotFound(format!("Watchdog rule '{id}' tidak ditemukan")));
            }
            Ok(())
        })
    }

    fn seed_default_rules_if_empty<'a>(
        &'a self,
        pc_id: &'a str,
    ) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            let count =
                sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM watchdog_rules WHERE pc_id = ?")
                    .bind(pc_id)
                    .fetch_one(&self.pool)
                    .await
                    .map_err(|e| DomainError::Database(e.to_string()))?;
            if count > 0 {
                return Ok(());
            }

            let now = Utc::now();
            let defaults = [
                WatchdogRule {
                    id: Uuid::now_v7().to_string(),
                    pc_id: pc_id.to_owned(),
                    name: "High CPU Spike Alert".into(),
                    enabled: true,
                    metric: WatchdogMetric::TotalCpu,
                    threshold: 92.0,
                    duration_secs: 15,
                    process_pattern: None,
                    action: WatchdogAction::Alert,
                    cooldown_secs: 60,
                    created_at: now,
                    updated_at: now,
                },
                WatchdogRule {
                    id: Uuid::now_v7().to_string(),
                    pc_id: pc_id.to_owned(),
                    name: "Runaway App Auto-Throttle (EcoQoS)".into(),
                    enabled: false,
                    metric: WatchdogMetric::ProcessCpu,
                    threshold: 75.0,
                    duration_secs: 20,
                    process_pattern: None,
                    action: WatchdogAction::Throttle,
                    cooldown_secs: 90,
                    created_at: now,
                    updated_at: now,
                },
            ];

            for rule in defaults {
                let _ = self.create_rule(rule).await?;
            }
            Ok(())
        })
    }

    fn list_whitelist<'a>(
        &'a self,
        pc_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<WhitelistEntry>, DomainError>> {
        Box::pin(async move {
            let rows = sqlx::query_as::<_, WhitelistEntryRow>(
                "SELECT id, pc_id, process_name, reason, created_at
                 FROM custom_whitelist
                 WHERE pc_id = ?
                 ORDER BY lower(process_name) ASC",
            )
            .bind(pc_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            rows.into_iter().map(WhitelistEntry::try_from).collect()
        })
    }

    fn add_whitelist(
        &self,
        entry: WhitelistEntry,
    ) -> BoxFuture<'_, Result<WhitelistEntry, DomainError>> {
        Box::pin(async move {
            let res = sqlx::query(
                "INSERT INTO custom_whitelist (id, pc_id, process_name, reason, created_at)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(&entry.id)
            .bind(&entry.pc_id)
            .bind(&entry.process_name)
            .bind(&entry.reason)
            .bind(entry.created_at.to_rfc3339())
            .execute(&self.pool)
            .await;

            match res {
                Ok(_) => Ok(entry),
                Err(e) => {
                    let msg = e.to_string();
                    if msg.contains("UNIQUE constraint") {
                        Err(DomainError::Conflict(format!(
                            "'{}' sudah ada di custom whitelist",
                            entry.process_name
                        )))
                    } else {
                        Err(DomainError::Database(msg))
                    }
                }
            }
        })
    }

    fn remove_whitelist<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            let res = sqlx::query("DELETE FROM custom_whitelist WHERE id = ?")
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Database(e.to_string()))?;
            if res.rows_affected() == 0 {
                return Err(DomainError::NotFound("Entry whitelist tidak ditemukan".into()));
            }
            Ok(())
        })
    }

    fn record_spike(&self, event: SpikeEvent) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO spike_events (id, pc_id, rule_id, metric, observed_value, process_name, pid, action_taken, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&event.id)
            .bind(&event.pc_id)
            .bind(&event.rule_id)
            .bind(&event.metric)
            .bind(event.observed_value)
            .bind(&event.process_name)
            .bind(event.pid.map(i64::from))
            .bind(&event.action_taken)
            .bind(event.created_at.to_rfc3339())
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;
            Ok(())
        })
    }

    fn list_spikes<'a>(
        &'a self,
        pc_id: &'a str,
        limit: i64,
    ) -> BoxFuture<'a, Result<Vec<SpikeEvent>, DomainError>> {
        Box::pin(async move {
            let capped = limit.clamp(1, 500);
            let rows = sqlx::query_as::<_, SpikeEventRow>(
                "SELECT id, pc_id, rule_id, metric, observed_value, process_name, pid, action_taken, created_at
                 FROM spike_events
                 WHERE pc_id = ?
                 ORDER BY created_at DESC
                 LIMIT ?",
            )
            .bind(pc_id)
            .bind(capped)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| DomainError::Database(e.to_string()))?;

            rows.into_iter().map(SpikeEvent::try_from).collect()
        })
    }
}
