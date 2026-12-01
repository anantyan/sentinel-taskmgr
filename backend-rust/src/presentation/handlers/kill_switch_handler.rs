use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use uuid::Uuid;

use crate::domain::entities::pc_profile::ConnectionMode;
use crate::domain::entities::watchdog::{
    AddWhitelistRequest, AuditLogEntry, CreateWatchdogRuleRequest, EmergencyOffendersResponse,
    PanicReliefActionItem, PanicReliefMode, PanicReliefRequest, PanicReliefResult, SpikeEvent,
    UpdateWatchdogRuleRequest, WatchdogRule, WhitelistEntry, WhitelistResponse,
};
use crate::domain::errors::DomainError;
use crate::domain::policies::hard_whitelist::{
    hard_protected_process_names, is_hard_protected_process,
};
use crate::infrastructure::system::watchdog_engine::select_top_offenders;
use crate::infrastructure::system::{win32_controls, win32_perf};
use crate::presentation::handlers::profiles_handler::{
    decrypt_profile_token, resolve_target_profile,
};
use crate::presentation::handlers::telemetry_handler::PcTargetQuery;
use crate::presentation::middlewares::jwt_auth::{AuthenticatedAdmin, RequireActionUnlocked};
use crate::presentation::state::AppState;

#[derive(Debug, Deserialize)]
pub struct EventsQuery {
    #[serde(default = "default_limit")]
    pub limit: i64,
}

fn default_limit() -> i64 {
    100
}

pub async fn get_offenders(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<PcTargetQuery>,
) -> Result<Json<EmergencyOffendersResponse>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let frame = match target.profile.mode {
        ConnectionMode::Local => state.telemetry.latest_snapshot().snapshot,
        ConnectionMode::Reverse => state
            .remote_hub
            .get_reverse_snapshot(&target.profile.id)
            .map(|p| p.snapshot)
            .ok_or_else(|| {
                DomainError::Validation(format!(
                    "Reverse Agent '{}' sedang offline",
                    target.profile.name
                ))
            })?,
        ConnectionMode::Direct => {
            let endpoint = target.profile.endpoint_url.as_deref().ok_or_else(|| {
                DomainError::Validation("Endpoint URL kosong pada profile Direct Pull".into())
            })?;
            let tok = decrypt_profile_token(&state, &target)?;
            state
                .remote_hub
                .fetch_direct_snapshot(&target.profile.id, endpoint, tok.as_deref())
                .await?
                .snapshot
        }
    };

    let whitelist: HashSet<String> = state
        .watchdog_repo
        .list_whitelist(&target.profile.id)
        .await?
        .into_iter()
        .map(|w| w.process_name.to_ascii_lowercase())
        .collect();

    let offenders = select_top_offenders(&frame, &whitelist, std::process::id(), 15);
    Ok(Json(EmergencyOffendersResponse {
        host_cpu_pct: frame.cpu.total_usage_pct,
        host_memory_pct: frame.memory.usage_pct,
        offenders,
    }))
}

pub async fn execute_panic_relief(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
    Json(req): Json<PanicReliefRequest>,
) -> Result<Json<PanicReliefResult>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    if target.profile.mode == ConnectionMode::Reverse {
        let payload = serde_json::to_value(&req)
            .map_err(|e| DomainError::Internal(format!("Invalid panic request: {e}")))?;
        let val = state
            .remote_hub
            .send_reverse_command(&target.profile.id, "panic", payload)
            .await?;
        let parsed: PanicReliefResult = serde_json::from_value(val)
            .map_err(|e| DomainError::Internal(format!("Invalid remote panic result: {e}")))?;
        return Ok(Json(parsed));
    }
    if target.profile.mode == ConnectionMode::Direct {
        let endpoint = target.profile.endpoint_url.as_deref().ok_or_else(|| {
            DomainError::Validation("Endpoint URL kosong pada profile Direct Pull".into())
        })?;
        let tok = decrypt_profile_token(&state, &target)?;
        let action_tok = headers.get("x-action-token").and_then(|v| v.to_str().ok());
        let body = serde_json::to_value(&req)
            .map_err(|e| DomainError::Internal(format!("Invalid panic request: {e}")))?;
        let val = state
            .remote_hub
            .proxy_direct_post(
                endpoint,
                "/api/v1/kill-switch/panic",
                tok.as_deref(),
                action_tok,
                Some(body),
            )
            .await?;
        let parsed: PanicReliefResult = serde_json::from_value(val)
            .map_err(|e| DomainError::Internal(format!("Invalid remote panic result: {e}")))?;
        return Ok(Json(parsed));
    }

    let frame = state.telemetry.latest_snapshot().snapshot;
    let whitelist: HashSet<String> = state
        .watchdog_repo
        .list_whitelist("local")
        .await?
        .into_iter()
        .map(|w| w.process_name.to_ascii_lowercase())
        .collect();
    let current_pid = std::process::id();

    let top_n = req.top_n.unwrap_or(3).clamp(1, 10);
    let candidate_pids: Vec<u32> = match req.target_pids {
        Some(pids) if !pids.is_empty() => pids,
        _ => select_top_offenders(&frame, &whitelist, current_pid, top_n)
            .into_iter()
            .map(|c| c.pid)
            .collect(),
    };

    let mode = req.mode;
    let tracker = state.control_tracker.clone();

    let result = tokio::task::spawn_blocking(move || {
        let mut affected = Vec::new();
        let mut skipped_protected = Vec::new();
        let mut trimmed_processes = 0_usize;
        let mut reclaimed_bytes = 0_u64;

        if matches!(mode, PanicReliefMode::TrimRam | PanicReliefMode::FullRelief) {
            let trim = win32_perf::trim_all_working_sets(current_pid);
            trimmed_processes = trim.trimmed_processes;
            reclaimed_bytes = trim.reclaimed_bytes;
        }

        if mode != PanicReliefMode::TrimRam {
            for pid in candidate_pids {
                let proc_name = frame
                    .processes
                    .iter()
                    .find(|p| p.pid == pid)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| format!("PID {pid}"));

                if is_hard_protected_process(&proc_name, pid, current_pid)
                    || whitelist.contains(&proc_name.to_ascii_lowercase())
                {
                    skipped_protected.push(pid);
                    continue;
                }

                match mode {
                    PanicReliefMode::ThrottleTop | PanicReliefMode::FullRelief => {
                        match win32_controls::set_process_efficiency_mode(
                            Some(&frame),
                            pid,
                            true,
                            current_pid,
                            &tracker,
                        ) {
                            Ok(ok) => affected.push(PanicReliefActionItem {
                                pid,
                                name: ok.process_name,
                                action: "throttle".into(),
                                outcome: "success".into(),
                                detail: "Efficiency Mode (EcoQoS)".into(),
                            }),
                            Err(e) => affected.push(PanicReliefActionItem {
                                pid,
                                name: proc_name,
                                action: "throttle".into(),
                                outcome: "error".into(),
                                detail: e.to_string(),
                            }),
                        }
                    }
                    PanicReliefMode::SuspendTop => {
                        match win32_controls::set_process_suspended(
                            Some(&frame),
                            pid,
                            true,
                            current_pid,
                            &tracker,
                        ) {
                            Ok(ok) => affected.push(PanicReliefActionItem {
                                pid,
                                name: ok.process_name,
                                action: "suspend".into(),
                                outcome: "success".into(),
                                detail: "Suspended".into(),
                            }),
                            Err(e) => affected.push(PanicReliefActionItem {
                                pid,
                                name: proc_name,
                                action: "suspend".into(),
                                outcome: "error".into(),
                                detail: e.to_string(),
                            }),
                        }
                    }
                    PanicReliefMode::KillTop => {
                        match win32_perf::terminate_process_native(pid, false, current_pid) {
                            Ok(ok) => affected.push(PanicReliefActionItem {
                                pid,
                                name: ok.process_name,
                                action: "kill".into(),
                                outcome: "success".into(),
                                detail: format!("Terminated {} PID", ok.terminated_pids.len()),
                            }),
                            Err(e) => affected.push(PanicReliefActionItem {
                                pid,
                                name: proc_name,
                                action: "kill".into(),
                                outcome: "error".into(),
                                detail: e.to_string(),
                            }),
                        }
                    }
                    PanicReliefMode::KillTreeTop => {
                        match win32_perf::terminate_process_native(pid, true, current_pid) {
                            Ok(ok) => affected.push(PanicReliefActionItem {
                                pid,
                                name: ok.process_name,
                                action: "kill_tree".into(),
                                outcome: "success".into(),
                                detail: format!(
                                    "Terminated {} PID(s)",
                                    ok.terminated_pids.len()
                                ),
                            }),
                            Err(e) => affected.push(PanicReliefActionItem {
                                pid,
                                name: proc_name,
                                action: "kill_tree".into(),
                                outcome: "error".into(),
                                detail: e.to_string(),
                            }),
                        }
                    }
                    PanicReliefMode::TrimRam => {}
                }
            }
        }

        PanicReliefResult {
            mode,
            affected,
            skipped_protected,
            trimmed_processes,
            reclaimed_bytes,
        }
    })
    .await
    .map_err(|e| DomainError::Internal(format!("Panic relief worker panicked: {e}")))?;

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "kill_switch.panic".into(),
            format!("{:?}", result.mode),
            "executed".into(),
            Some(
                json!({
                    "affected_count": result.affected.len(),
                    "skipped_protected": result.skipped_protected,
                    "reclaimed_bytes": result.reclaimed_bytes,
                })
                .to_string(),
            ),
        )
        .await;

    Ok(Json(result))
}

pub async fn list_watchdog_rules(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
) -> Result<Json<Vec<WatchdogRule>>, DomainError> {
    let rules = state.watchdog_repo.list_rules("local").await?;
    Ok(Json(rules))
}

pub async fn create_watchdog_rule(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Json(req): Json<CreateWatchdogRuleRequest>,
) -> Result<(StatusCode, Json<WatchdogRule>), DomainError> {
    let name = req.name.trim().to_owned();
    if name.len() < 2 {
        return Err(DomainError::Validation("Nama rule minimal 2 karakter".into()));
    }
    if !req.threshold.is_finite() || req.threshold <= 0.0 {
        return Err(DomainError::Validation("Threshold harus > 0".into()));
    }
    if req.duration_secs < 1 {
        return Err(DomainError::Validation("Duration minimal 1 detik".into()));
    }
    if req.cooldown_secs < 5 {
        return Err(DomainError::Validation("Cooldown minimal 5 detik".into()));
    }

    let now = Utc::now();
    let rule = WatchdogRule {
        id: Uuid::now_v7().to_string(),
        pc_id: "local".into(),
        name: name.clone(),
        enabled: req.enabled,
        metric: req.metric,
        threshold: req.threshold,
        duration_secs: req.duration_secs,
        process_pattern: req
            .process_pattern
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty()),
        action: req.action,
        cooldown_secs: req.cooldown_secs,
        created_at: now,
        updated_at: now,
    };

    let saved = state.watchdog_repo.create_rule(rule).await?;
    state.watchdog.notify_rules_changed();

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "watchdog.rule.create".into(),
            name,
            "success".into(),
            None,
        )
        .await;

    Ok((StatusCode::CREATED, Json(saved)))
}

pub async fn update_watchdog_rule(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
    Json(req): Json<UpdateWatchdogRuleRequest>,
) -> Result<Json<WatchdogRule>, DomainError> {
    let updated = state.watchdog_repo.update_rule(&id, req).await?;
    state.watchdog.notify_rules_changed();

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "watchdog.rule.update".into(),
            updated.name.clone(),
            "success".into(),
            None,
        )
        .await;

    Ok(Json(updated))
}

pub async fn delete_watchdog_rule(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, DomainError> {
    state.watchdog_repo.delete_rule(&id).await?;
    state.watchdog.notify_rules_changed();

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "watchdog.rule.delete".into(),
            id,
            "success".into(),
            None,
        )
        .await;

    Ok(Json(json!({ "ok": true })))
}

pub async fn get_whitelist(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
) -> Result<Json<WhitelistResponse>, DomainError> {
    let custom = state.watchdog_repo.list_whitelist("local").await?;
    let hard_locked = hard_protected_process_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    Ok(Json(WhitelistResponse {
        hard_locked,
        custom,
    }))
}

pub async fn add_whitelist_entry(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Json(req): Json<AddWhitelistRequest>,
) -> Result<(StatusCode, Json<WhitelistEntry>), DomainError> {
    let process_name = req.process_name.trim().to_owned();
    if process_name.is_empty() {
        return Err(DomainError::Validation("Nama proses wajib diisi".into()));
    }

    let entry = WhitelistEntry {
        id: Uuid::now_v7().to_string(),
        pc_id: "local".into(),
        process_name: process_name.clone(),
        reason: req
            .reason
            .map(|r| r.trim().to_owned())
            .filter(|r| !r.is_empty()),
        created_at: Utc::now(),
    };

    let saved = state.watchdog_repo.add_whitelist(entry).await?;
    state.watchdog.notify_rules_changed();

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "whitelist.add".into(),
            process_name,
            "success".into(),
            None,
        )
        .await;

    Ok((StatusCode::CREATED, Json(saved)))
}

pub async fn delete_whitelist_entry(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, DomainError> {
    state.watchdog_repo.remove_whitelist(&id).await?;
    state.watchdog.notify_rules_changed();

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "whitelist.remove".into(),
            id,
            "success".into(),
            None,
        )
        .await;

    Ok(Json(json!({ "ok": true })))
}

pub async fn list_spike_events(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<EventsQuery>,
) -> Result<Json<Vec<SpikeEvent>>, DomainError> {
    let events = state.watchdog_repo.list_spikes("local", query.limit).await?;
    Ok(Json(events))
}

pub async fn list_audit_logs(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<EventsQuery>,
) -> Result<Json<Vec<AuditLogEntry>>, DomainError> {
    let logs = state.audit_repo.list_audits("local", query.limit).await?;
    Ok(Json(logs))
}
