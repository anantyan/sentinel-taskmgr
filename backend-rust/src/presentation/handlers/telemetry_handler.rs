use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::json;
use std::time::{Duration, Instant};

use crate::domain::entities::auth::TokenKind;
use crate::domain::entities::pc_profile::ConnectionMode;
use crate::domain::entities::telemetry::{
    TelemetrySnapshotPayload, TerminateProcessRequest, TerminateProcessResult, TrimMemoryResult,
};
use crate::domain::errors::DomainError;
use crate::infrastructure::system::win32_perf;
use crate::presentation::handlers::profiles_handler::{
    decrypt_profile_token, resolve_target_profile,
};
use crate::presentation::middlewares::jwt_auth::{AuthenticatedAdmin, RequireActionUnlocked};
use crate::presentation::state::AppState;

#[derive(Debug, Deserialize)]
pub struct WsTelemetryQuery {
    pub token: String,
    #[serde(default)]
    pub speed: Option<String>,
    #[serde(default)]
    pub pc_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PcTargetQuery {
    #[serde(default)]
    pub pc_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WsClientCommand {
    #[serde(rename = "type")]
    kind: String,
    speed: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientSpeed {
    High,
    Normal,
    Low,
    Paused,
}

impl ClientSpeed {
    fn from_str(raw: Option<&str>) -> Self {
        match raw.unwrap_or("normal").trim().to_ascii_lowercase().as_str() {
            "high" => Self::High,
            "low" => Self::Low,
            "paused" => Self::Paused,
            _ => Self::Normal,
        }
    }

    fn min_interval(self) -> Duration {
        match self {
            Self::High => Duration::from_millis(450),
            Self::Normal => Duration::from_millis(950),
            Self::Low => Duration::from_millis(1950),
            Self::Paused => Duration::from_secs(3600),
        }
    }
}

pub async fn get_telemetry_snapshot(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<PcTargetQuery>,
) -> Result<Json<TelemetrySnapshotPayload>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    match target.profile.mode {
        ConnectionMode::Local => Ok(Json(state.telemetry.latest_snapshot())),
        ConnectionMode::Reverse => state
            .remote_hub
            .get_reverse_snapshot(&target.profile.id)
            .map(Json)
            .ok_or_else(|| {
                DomainError::Validation(format!(
                    "Reverse Agent '{}' sedang offline",
                    target.profile.name
                ))
            }),
        ConnectionMode::Direct => {
            let endpoint = target.profile.endpoint_url.as_deref().ok_or_else(|| {
                DomainError::Validation("Endpoint URL kosong pada profile Direct Pull".into())
            })?;
            let tok = decrypt_profile_token(&state, &target)?;
            let payload = state
                .remote_hub
                .fetch_direct_snapshot(&target.profile.id, endpoint, tok.as_deref())
                .await?;
            Ok(Json(payload))
        }
    }
}

pub async fn ws_telemetry(
    State(state): State<AppState>,
    Query(query): Query<WsTelemetryQuery>,
    ws: WebSocketUpgrade,
) -> Result<impl IntoResponse, DomainError> {
    let claims = state.jwt.verify_token(query.token.trim())?;
    if claims.token_type != TokenKind::Access {
        return Err(DomainError::Unauthorized(
            "Invalid token type for telemetry stream".into(),
        ));
    }

    let initial_speed = ClientSpeed::from_str(query.speed.as_deref());
    let pc_id = query
        .pc_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("local")
        .to_owned();

    Ok(ws.on_upgrade(move |socket| handle_telemetry_socket(socket, state, initial_speed, pc_id)))
}

async fn handle_telemetry_socket(
    mut socket: WebSocket,
    state: AppState,
    mut speed: ClientSpeed,
    pc_id: String,
) {
    let target = match resolve_target_profile(&state, Some(&pc_id)).await {
        Ok(rec) => rec,
        Err(err) => {
            let _ = socket
                .send(Message::Text(
                    json!({ "type": "node_status", "online": false, "message": err.to_string() })
                        .to_string()
                        .into(),
                ))
                .await;
            return;
        }
    };

    match target.profile.mode {
        ConnectionMode::Local => {
            let mut guard = state.telemetry.register_client(speed == ClientSpeed::High);
            let init_payload = state.telemetry.latest_snapshot();
            let init_text = match serde_json::to_string(&json!({
                "type": "init",
                "snapshot": init_payload.snapshot,
                "history": init_payload.history,
            })) {
                Ok(t) => t,
                Err(_) => return,
            };

            if socket.send(Message::Text(init_text.into())).await.is_err() {
                return;
            }

            let mut rx = state.telemetry.subscribe();
            let mut alert_rx = state.watchdog.subscribe_alerts();
            let mut last_sent = Instant::now();

            loop {
                tokio::select! {
                    changed = rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        if speed == ClientSpeed::Paused {
                            continue;
                        }
                        if last_sent.elapsed() < speed.min_interval() {
                            continue;
                        }
                        let frame = rx.borrow_and_update().clone();
                        if let Ok(text) = serde_json::to_string(&json!({
                            "type": "tick",
                            "snapshot": frame.as_ref(),
                        })) {
                            if socket.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                            last_sent = Instant::now();
                        }
                    }
                    alert_res = alert_rx.recv() => {
                        if let Ok(event) = alert_res {
                            if let Ok(text) = serde_json::to_string(&json!({
                                "type": "spike_alert",
                                "event": event,
                            })) {
                                if socket.send(Message::Text(text.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    incoming = socket.next() => {
                        match incoming {
                            Some(Ok(Message::Text(text))) => {
                                if let Ok(cmd) = serde_json::from_str::<WsClientCommand>(&text) {
                                    if cmd.kind == "set_speed" {
                                        speed = ClientSpeed::from_str(cmd.speed.as_deref());
                                        guard.set_fast(speed == ClientSpeed::High);
                                    }
                                }
                            }
                            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                            Some(Ok(_)) => {}
                        }
                    }
                }
            }
            drop(guard);
        }
        ConnectionMode::Reverse => {
            if let Some(init_payload) = state.remote_hub.get_reverse_snapshot(&target.profile.id) {
                if let Ok(text) = serde_json::to_string(&json!({
                    "type": "init",
                    "snapshot": init_payload.snapshot,
                    "history": init_payload.history,
                })) {
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        return;
                    }
                }
            }
            let Some(mut rx) = state.remote_hub.subscribe_reverse(&target.profile.id) else {
                let _ = socket
                    .send(Message::Text(
                        json!({
                            "type": "node_status",
                            "online": false,
                            "message": format!("Reverse Agent '{}' belum terhubung", target.profile.name),
                        })
                        .to_string()
                        .into(),
                    ))
                    .await;
                return;
            };
            let mut last_sent = Instant::now();
            loop {
                tokio::select! {
                    msg = rx.recv() => {
                        match msg {
                            Ok(frame) => {
                                if speed == ClientSpeed::Paused || last_sent.elapsed() < speed.min_interval() {
                                    continue;
                                }
                                if let Ok(text) = serde_json::to_string(&json!({
                                    "type": "tick",
                                    "snapshot": frame.as_ref(),
                                })) {
                                    if socket.send(Message::Text(text.into())).await.is_err() {
                                        break;
                                    }
                                    last_sent = Instant::now();
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    incoming = socket.next() => {
                        match incoming {
                            Some(Ok(Message::Text(text))) => {
                                if let Ok(cmd) = serde_json::from_str::<WsClientCommand>(&text) {
                                    if cmd.kind == "set_speed" {
                                        speed = ClientSpeed::from_str(cmd.speed.as_deref());
                                    }
                                }
                            }
                            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                            Some(Ok(_)) => {}
                        }
                    }
                }
            }
        }
        ConnectionMode::Direct => {
            let Some(endpoint) = target.profile.endpoint_url.clone() else {
                return;
            };
            let tok = decrypt_profile_token(&state, &target).ok().flatten();
            if let Ok(init_payload) = state
                .remote_hub
                .fetch_direct_snapshot(&target.profile.id, &endpoint, tok.as_deref())
                .await
            {
                if let Ok(text) = serde_json::to_string(&json!({
                    "type": "init",
                    "snapshot": init_payload.snapshot,
                    "history": init_payload.history,
                })) {
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        return;
                    }
                }
            }

            let mut ticker = tokio::time::interval(Duration::from_millis(1000));
            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        if speed == ClientSpeed::Paused {
                            continue;
                        }
                        if let Ok(snap) = state
                            .remote_hub
                            .fetch_direct_snapshot(&target.profile.id, &endpoint, tok.as_deref())
                            .await
                        {
                            if let Ok(text) = serde_json::to_string(&json!({
                                "type": "tick",
                                "snapshot": snap.snapshot,
                            })) {
                                if socket.send(Message::Text(text.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    incoming = socket.next() => {
                        match incoming {
                            Some(Ok(Message::Text(text))) => {
                                if let Ok(cmd) = serde_json::from_str::<WsClientCommand>(&text) {
                                    if cmd.kind == "set_speed" {
                                        speed = ClientSpeed::from_str(cmd.speed.as_deref());
                                    }
                                }
                            }
                            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                            Some(Ok(_)) => {}
                        }
                    }
                }
            }
        }
    }
}

pub async fn terminate_process(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
    Path(pid): Path<u32>,
    Json(req): Json<TerminateProcessRequest>,
) -> Result<Json<TerminateProcessResult>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    if target.profile.mode == ConnectionMode::Reverse {
        let val = state
            .remote_hub
            .send_reverse_command(
                &target.profile.id,
                "terminate",
                json!({ "pid": pid, "tree": req.tree, "signal": req.signal }),
            )
            .await?;
        let parsed: TerminateProcessResult = serde_json::from_value(val)
            .map_err(|e| DomainError::Internal(format!("Invalid remote terminate result: {e}")))?;
        let _ = state
            .audit_repo
            .record_audit(
                target.profile.id,
                auth.claims.username,
                "process.terminate".into(),
                format!("{} (PID {})", parsed.process_name, parsed.pid),
                "success".into(),
                None,
            )
            .await;
        return Ok(Json(parsed));
    }
    if target.profile.mode == ConnectionMode::Direct {
        let endpoint = target.profile.endpoint_url.as_deref().ok_or_else(|| {
            DomainError::Validation("Endpoint URL kosong pada profile Direct Pull".into())
        })?;
        let tok = decrypt_profile_token(&state, &target)?;
        let action_tok = headers.get("x-action-token").and_then(|v| v.to_str().ok());
        let val = state
            .remote_hub
            .proxy_direct_post(
                endpoint,
                &format!("/api/v1/processes/{pid}/terminate"),
                tok.as_deref(),
                action_tok,
                Some(json!({ "tree": req.tree, "signal": req.signal })),
            )
            .await?;
        let parsed: TerminateProcessResult = serde_json::from_value(val)
            .map_err(|e| DomainError::Internal(format!("Invalid remote terminate result: {e}")))?;
        return Ok(Json(parsed));
    }

    let current_pid = std::process::id();
    let sig = req.signal.clone();
    let res = tokio::task::spawn_blocking(move || {
        win32_perf::terminate_process_with_signal(pid, req.tree, current_pid, sig.as_deref())
    })
    .await
    .map_err(|e| DomainError::Internal(format!("Process termination worker panicked: {e}")))?;

    match &res {
        Ok(ok_res) => {
            let _ = state
                .audit_repo
                .record_audit(
                    "local".into(),
                    auth.claims.username,
                    if ok_res.tree {
                        "process.terminate_tree".into()
                    } else {
                        "process.terminate".into()
                    },
                    format!("{} (PID {})", ok_res.process_name, ok_res.pid),
                    "success".into(),
                    Some(json!({ "terminated_pids": ok_res.terminated_pids }).to_string()),
                )
                .await;
        }
        Err(err) => {
            let outcome = match err {
                DomainError::ProtectedProcess(_) => "blocked_protected",
                _ => "error",
            };
            let _ = state
                .audit_repo
                .record_audit(
                    "local".into(),
                    auth.claims.username,
                    "process.terminate".into(),
                    format!("PID {pid}"),
                    outcome.into(),
                    Some(json!({ "error": err.to_string() }).to_string()),
                )
                .await;
        }
    }

    res.map(Json)
}

pub async fn trim_memory(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    headers: HeaderMap,
    Query(query): Query<PcTargetQuery>,
) -> Result<Json<TrimMemoryResult>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    if target.profile.mode == ConnectionMode::Reverse {
        let val = state
            .remote_hub
            .send_reverse_command(&target.profile.id, "trim_ram", json!({}))
            .await?;
        let parsed: TrimMemoryResult = serde_json::from_value(val)
            .map_err(|e| DomainError::Internal(format!("Invalid remote trim result: {e}")))?;
        return Ok(Json(parsed));
    }
    if target.profile.mode == ConnectionMode::Direct {
        let endpoint = target.profile.endpoint_url.as_deref().ok_or_else(|| {
            DomainError::Validation("Endpoint URL kosong pada profile Direct Pull".into())
        })?;
        let tok = decrypt_profile_token(&state, &target)?;
        let action_tok = headers.get("x-action-token").and_then(|v| v.to_str().ok());
        let val = state
            .remote_hub
            .proxy_direct_post(
                endpoint,
                "/api/v1/system/memory/trim",
                tok.as_deref(),
                action_tok,
                None,
            )
            .await?;
        let parsed: TrimMemoryResult = serde_json::from_value(val)
            .map_err(|e| DomainError::Internal(format!("Invalid remote trim result: {e}")))?;
        return Ok(Json(parsed));
    }

    let current_pid = std::process::id();
    let result = tokio::task::spawn_blocking(move || win32_perf::trim_all_working_sets(current_pid))
        .await
        .map_err(|e| DomainError::Internal(format!("Memory trim worker panicked: {e}")))?;

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "system.memory.trim".into(),
            "working_sets".into(),
            "success".into(),
            Some(
                json!({
                    "trimmed_processes": result.trimmed_processes,
                    "reclaimed_bytes": result.reclaimed_bytes,
                })
                .to_string(),
            ),
        )
        .await;

    Ok(Json(result))
}
