use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::domain::entities::pc_profile::ConnectionMode;
use crate::domain::entities::win32_control::{
    ProcessControlResult, ProcessDetailItem, ServiceControlRequest, ServiceControlResult,
    SetAffinityRequest, SetEfficiencyRequest, SetPriorityRequest, StartupAppItem,
    SuspendResumeRequest, ToggleStartupRequest, WindowsServiceItem, WindowsUserSession,
};
use crate::domain::errors::DomainError;
use crate::infrastructure::system::win32_controls;
use crate::presentation::handlers::profiles_handler::{
    decrypt_profile_token, resolve_target_profile,
};
use crate::presentation::handlers::telemetry_handler::PcTargetQuery;
use crate::presentation::middlewares::jwt_auth::{AuthenticatedAdmin, RequireActionUnlocked};
use crate::presentation::state::AppState;

async fn forward_reverse<T: DeserializeOwned>(
    state: &AppState,
    pc_id: &str,
    action: &str,
    payload: Value,
) -> Result<T, DomainError> {
    let val = state
        .remote_hub
        .send_reverse_command(pc_id, action, payload)
        .await?;
    serde_json::from_value(val)
        .map_err(|e| DomainError::Internal(format!("Invalid remote {action} payload: {e}")))
}

async fn forward_direct_get<T: DeserializeOwned>(
    state: &AppState,
    record: &crate::domain::entities::pc_profile::PcProfileSecretRecord,
    path: &str,
) -> Result<T, DomainError> {
    let endpoint = record.profile.endpoint_url.as_deref().ok_or_else(|| {
        DomainError::Validation("Endpoint URL kosong pada profile Direct Pull".into())
    })?;
    let tok = decrypt_profile_token(state, record)?;
    let val = state
        .remote_hub
        .proxy_direct_get(endpoint, path, tok.as_deref())
        .await?;
    serde_json::from_value(val)
        .map_err(|e| DomainError::Internal(format!("Invalid direct GET {path} JSON: {e}")))
}

async fn forward_direct_post<T: DeserializeOwned>(
    state: &AppState,
    record: &crate::domain::entities::pc_profile::PcProfileSecretRecord,
    headers: &HeaderMap,
    path: &str,
    body: Value,
) -> Result<T, DomainError> {
    let endpoint = record.profile.endpoint_url.as_deref().ok_or_else(|| {
        DomainError::Validation("Endpoint URL kosong pada profile Direct Pull".into())
    })?;
    let tok = decrypt_profile_token(state, record)?;
    let action_tok = headers.get("x-action-token").and_then(|v| v.to_str().ok());
    let val = state
        .remote_hub
        .proxy_direct_post(endpoint, path, tok.as_deref(), action_tok, Some(body))
        .await?;
    serde_json::from_value(val)
        .map_err(|e| DomainError::Internal(format!("Invalid direct POST {path} JSON: {e}")))
}

pub async fn get_process_details(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<PcTargetQuery>,
) -> Result<Json<Vec<ProcessDetailItem>>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    match target.profile.mode {
        ConnectionMode::Local => {
            let snap = state.telemetry.latest_snapshot().snapshot;
            let tracker = state.control_tracker.clone();
            let list = tokio::task::spawn_blocking(move || {
                win32_controls::collect_process_details(&snap, &tracker)
            })
            .await
            .map_err(|e| DomainError::Internal(format!("Details probe panicked: {e}")))?;
            Ok(Json(list))
        }
        ConnectionMode::Reverse => {
            let list: Vec<ProcessDetailItem> =
                forward_reverse(&state, &target.profile.id, "details", json!({})).await?;
            Ok(Json(list))
        }
        ConnectionMode::Direct => {
            let list: Vec<ProcessDetailItem> =
                forward_direct_get(&state, &target, "/api/v1/details/processes").await?;
            Ok(Json(list))
        }
    }
}

pub async fn set_priority(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
    Path(pid): Path<u32>,
    Json(req): Json<SetPriorityRequest>,
) -> Result<Json<ProcessControlResult>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let res = match target.profile.mode {
        ConnectionMode::Local => {
            let frame = state.telemetry.latest_snapshot().snapshot;
            let current_pid = std::process::id();
            let prio = req.priority.clone();
            tokio::task::spawn_blocking(move || {
                win32_controls::set_process_priority(Some(&frame), pid, &prio, current_pid)
            })
            .await
            .map_err(|e| DomainError::Internal(format!("Priority worker panicked: {e}")))?
        }
        ConnectionMode::Reverse => {
            forward_reverse(
                &state,
                &target.profile.id,
                "priority",
                json!({ "pid": pid, "priority": req.priority }),
            )
            .await
        }
        ConnectionMode::Direct => {
            forward_direct_post(
                &state,
                &target,
                &headers,
                &format!("/api/v1/processes/{pid}/priority"),
                json!({ "priority": req.priority }),
            )
            .await
        }
    };

    record_process_audit(
        &state,
        &target.profile.id,
        &auth.claims.username,
        pid,
        "process.priority",
        &res,
    )
    .await;
    res.map(Json)
}

pub async fn set_affinity(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
    Path(pid): Path<u32>,
    Json(req): Json<SetAffinityRequest>,
) -> Result<Json<ProcessControlResult>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let res = match target.profile.mode {
        ConnectionMode::Local => {
            let frame = state.telemetry.latest_snapshot().snapshot;
            let current_pid = std::process::id();
            let mask = req.affinity_mask;
            tokio::task::spawn_blocking(move || {
                win32_controls::set_process_affinity(Some(&frame), pid, mask, current_pid)
            })
            .await
            .map_err(|e| DomainError::Internal(format!("Affinity worker panicked: {e}")))?
        }
        ConnectionMode::Reverse => {
            forward_reverse(
                &state,
                &target.profile.id,
                "affinity",
                json!({ "pid": pid, "affinity_mask": req.affinity_mask }),
            )
            .await
        }
        ConnectionMode::Direct => {
            forward_direct_post(
                &state,
                &target,
                &headers,
                &format!("/api/v1/processes/{pid}/affinity"),
                json!({ "affinity_mask": req.affinity_mask }),
            )
            .await
        }
    };

    record_process_audit(
        &state,
        &target.profile.id,
        &auth.claims.username,
        pid,
        "process.affinity",
        &res,
    )
    .await;
    res.map(Json)
}

pub async fn set_efficiency(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
    Path(pid): Path<u32>,
    Json(req): Json<SetEfficiencyRequest>,
) -> Result<Json<ProcessControlResult>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let res = match target.profile.mode {
        ConnectionMode::Local => {
            let frame = state.telemetry.latest_snapshot().snapshot;
            let tracker = state.control_tracker.clone();
            let current_pid = std::process::id();
            let enabled = req.enabled;
            tokio::task::spawn_blocking(move || {
                win32_controls::set_process_efficiency_mode(
                    Some(&frame),
                    pid,
                    enabled,
                    current_pid,
                    &tracker,
                )
            })
            .await
            .map_err(|e| DomainError::Internal(format!("Efficiency worker panicked: {e}")))?
        }
        ConnectionMode::Reverse => {
            forward_reverse(
                &state,
                &target.profile.id,
                "efficiency",
                json!({ "pid": pid, "enabled": req.enabled }),
            )
            .await
        }
        ConnectionMode::Direct => {
            forward_direct_post(
                &state,
                &target,
                &headers,
                &format!("/api/v1/processes/{pid}/efficiency"),
                json!({ "enabled": req.enabled }),
            )
            .await
        }
    };

    record_process_audit(
        &state,
        &target.profile.id,
        &auth.claims.username,
        pid,
        "process.efficiency",
        &res,
    )
    .await;
    res.map(Json)
}

pub async fn suspend_resume(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
    Path(pid): Path<u32>,
    Json(req): Json<SuspendResumeRequest>,
) -> Result<Json<ProcessControlResult>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let res = match target.profile.mode {
        ConnectionMode::Local => {
            let frame = state.telemetry.latest_snapshot().snapshot;
            let tracker = state.control_tracker.clone();
            let current_pid = std::process::id();
            let suspend = req.suspend;
            tokio::task::spawn_blocking(move || {
                win32_controls::set_process_suspended(
                    Some(&frame),
                    pid,
                    suspend,
                    current_pid,
                    &tracker,
                )
            })
            .await
            .map_err(|e| DomainError::Internal(format!("Suspend worker panicked: {e}")))?
        }
        ConnectionMode::Reverse => {
            forward_reverse(
                &state,
                &target.profile.id,
                "suspend",
                json!({ "pid": pid, "suspend": req.suspend }),
            )
            .await
        }
        ConnectionMode::Direct => {
            forward_direct_post(
                &state,
                &target,
                &headers,
                &format!("/api/v1/processes/{pid}/suspend"),
                json!({ "suspend": req.suspend }),
            )
            .await
        }
    };

    record_process_audit(
        &state,
        &target.profile.id,
        &auth.claims.username,
        pid,
        if req.suspend {
            "process.suspend"
        } else {
            "process.resume"
        },
        &res,
    )
    .await;
    res.map(Json)
}

pub async fn list_startup_apps(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<PcTargetQuery>,
) -> Result<Json<Vec<StartupAppItem>>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let items = match target.profile.mode {
        ConnectionMode::Local => tokio::task::spawn_blocking(win32_controls::list_startup_apps)
            .await
            .map_err(|e| DomainError::Internal(format!("Startup worker panicked: {e}")))?,
        ConnectionMode::Reverse => {
            forward_reverse(&state, &target.profile.id, "startup_list", json!({})).await?
        }
        ConnectionMode::Direct => forward_direct_get(&state, &target, "/api/v1/startup").await?,
    };
    Ok(Json(items))
}

pub async fn toggle_startup_app(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
    Json(req): Json<ToggleStartupRequest>,
) -> Result<Json<StartupAppItem>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let target_name = req.name.clone();
    let desired = req.enabled;
    let body = serde_json::to_value(&req)
        .map_err(|e| DomainError::Internal(format!("Invalid startup request: {e}")))?;

    let res = match target.profile.mode {
        ConnectionMode::Local => tokio::task::spawn_blocking(move || {
            win32_controls::toggle_startup_app(req.scope, &req.name, req.enabled)
        })
        .await
        .map_err(|e| DomainError::Internal(format!("Startup toggle worker panicked: {e}")))?,
        ConnectionMode::Reverse => {
            forward_reverse(&state, &target.profile.id, "startup_toggle", body).await
        }
        ConnectionMode::Direct => {
            forward_direct_post(&state, &target, &headers, "/api/v1/startup/toggle", body).await
        }
    };

    let outcome = match &res {
        Ok(_) => "success",
        Err(DomainError::Forbidden(_)) => "denied",
        Err(_) => "error",
    };
    let _ = state
        .audit_repo
        .record_audit(
            target.profile.id,
            auth.claims.username,
            "startup.toggle".into(),
            target_name,
            outcome.into(),
            Some(json!({ "enabled": desired }).to_string()),
        )
        .await;

    res.map(Json)
}

pub async fn list_user_sessions(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<PcTargetQuery>,
) -> Result<Json<Vec<WindowsUserSession>>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let sessions = match target.profile.mode {
        ConnectionMode::Local => {
            let frame = state.telemetry.latest_snapshot().snapshot;
            tokio::task::spawn_blocking(move || win32_controls::list_user_sessions(&frame))
                .await
                .map_err(|e| DomainError::Internal(format!("Users worker panicked: {e}")))?
        }
        ConnectionMode::Reverse => {
            forward_reverse(&state, &target.profile.id, "users", json!({})).await?
        }
        ConnectionMode::Direct => forward_direct_get(&state, &target, "/api/v1/users").await?,
    };
    Ok(Json(sessions))
}

pub async fn list_services(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<PcTargetQuery>,
) -> Result<Json<Vec<WindowsServiceItem>>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let services = match target.profile.mode {
        ConnectionMode::Local => {
            tokio::task::spawn_blocking(win32_controls::list_windows_services)
                .await
                .map_err(|e| DomainError::Internal(format!("Services worker panicked: {e}")))??
        }
        ConnectionMode::Reverse => {
            forward_reverse(&state, &target.profile.id, "services_list", json!({})).await?
        }
        ConnectionMode::Direct => {
            forward_direct_get(&state, &target, "/api/v1/services").await?
        }
    };
    Ok(Json(services))
}

pub async fn control_service(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
    Path(name): Path<String>,
    Json(req): Json<ServiceControlRequest>,
) -> Result<Json<ServiceControlResult>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    let svc_name = name.clone();
    let svc_action = req.action.clone();

    let res = match target.profile.mode {
        ConnectionMode::Local => tokio::task::spawn_blocking(move || {
            win32_controls::control_windows_service(&name, &req.action)
        })
        .await
        .map_err(|e| DomainError::Internal(format!("Service control worker panicked: {e}")))?,
        ConnectionMode::Reverse => {
            forward_reverse(
                &state,
                &target.profile.id,
                "service_control",
                json!({ "name": name, "action": req.action }),
            )
            .await
        }
        ConnectionMode::Direct => {
            forward_direct_post(
                &state,
                &target,
                &headers,
                &format!("/api/v1/services/{name}/control"),
                json!({ "action": req.action }),
            )
            .await
        }
    };

    let outcome = match &res {
        Ok(_) => "success",
        Err(DomainError::ProtectedProcess(_)) => "blocked_protected",
        Err(DomainError::Forbidden(_)) => "denied",
        Err(_) => "error",
    };
    let _ = state
        .audit_repo
        .record_audit(
            target.profile.id,
            auth.claims.username,
            format!("service.{svc_action}"),
            svc_name,
            outcome.into(),
            res.as_ref()
                .err()
                .map(|e| json!({ "error": e.to_string() }).to_string()),
        )
        .await;

    res.map(Json)
}

async fn record_process_audit(
    state: &AppState,
    pc_id: &str,
    actor: &str,
    pid: u32,
    action: &str,
    res: &Result<ProcessControlResult, DomainError>,
) {
    let (target, outcome, detail) = match res {
        Ok(ok) => (
            format!("{} (PID {})", ok.process_name, ok.pid),
            "success",
            Some(json!({ "detail": ok.detail }).to_string()),
        ),
        Err(err) => (
            format!("PID {pid}"),
            match err {
                DomainError::ProtectedProcess(_) => "blocked_protected",
                DomainError::Forbidden(_) => "denied",
                _ => "error",
            },
            Some(json!({ "error": err.to_string() }).to_string()),
        ),
    };

    let _ = state
        .audit_repo
        .record_audit(
            pc_id.to_owned(),
            actor.to_owned(),
            action.to_owned(),
            target,
            outcome.to_owned(),
            detail,
        )
        .await;
}
