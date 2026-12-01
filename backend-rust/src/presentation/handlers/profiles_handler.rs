use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use futures_util::StreamExt;
use rand::RngCore;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::domain::entities::pc_profile::{
    AppPreferences, ConnectionMode, CreatePcProfileRequest, CreatePcProfileResponse, PcProfile,
    PcProfileSecretRecord, RotateTokenResponse, TestConnectionResponse, UpdatePcProfileRequest,
    UpdatePreferencesRequest,
};
use crate::domain::errors::DomainError;
use crate::infrastructure::system::local_probe;
use crate::infrastructure::system::remote_hub::AgentInboundMessage;
use crate::presentation::middlewares::jwt_auth::{AuthenticatedAdmin, RequireActionUnlocked};
use crate::presentation::state::AppState;

const ALLOWED_START_PAGES: &[&str] = &[
    "/processes",
    "/performance",
    "/startup",
    "/users",
    "/details",
    "/services",
    "/kill-switch",
    "/settings",
];

const ALLOWED_SPEEDS: &[&str] = &["high", "normal", "low", "paused"];

#[derive(Debug, Deserialize)]
pub struct AgentWsQuery {
    pub token: Option<String>,
}

fn generate_agent_token() -> String {
    let mut bytes = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("stma_{}", hex::encode(bytes))
}

fn build_reverse_command(state: &AppState, token: &str) -> String {
    let port = state
        .config
        .bind
        .rsplit(':')
        .next()
        .unwrap_or("9470");
    format!(
        "sentinel-taskmgr.exe --agent-connect ws://<HUB-LAN-OR-TAILSCALE-IP>:{port}/api/v1/agent/ws --agent-token {token}"
    )
}

fn validate_endpoint_url(mode: ConnectionMode, raw: Option<&str>) -> Result<Option<String>, DomainError> {
    let cleaned = raw.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    if mode == ConnectionMode::Direct {
        let Some(url) = &cleaned else {
            return Err(DomainError::Validation(
                "Endpoint URL wajib diisi untuk mode Direct Pull".into(),
            ));
        };
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(DomainError::Validation(
                "Endpoint URL harus diawali http:// atau https://".into(),
            ));
        }
    }
    Ok(cleaned)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub async fn list_profiles(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
) -> Result<Json<Vec<PcProfile>>, DomainError> {
    let mut profiles = state.pc_repo.list_profiles().await?;
    for p in &mut profiles {
        p.is_online = match p.mode {
            ConnectionMode::Local => true,
            ConnectionMode::Reverse => state.remote_hub.is_reverse_online(&p.id),
            ConnectionMode::Direct => p.endpoint_url.is_some(),
        };
    }
    Ok(Json(profiles))
}

pub async fn create_profile(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Json(req): Json<CreatePcProfileRequest>,
) -> Result<(StatusCode, Json<CreatePcProfileResponse>), DomainError> {
    let name = req.name.trim().to_owned();
    if name.len() < 2 || name.len() > 64 {
        return Err(DomainError::Validation(
            "Nama PC profile harus 2–64 karakter".into(),
        ));
    }
    if req.mode == ConnectionMode::Local {
        return Err(DomainError::Validation(
            "Profile baru hanya boleh bertipe Direct Pull atau Reverse Agent".into(),
        ));
    }

    let endpoint_url = validate_endpoint_url(req.mode, req.endpoint_url.as_deref())?;
    let rustdesk_id = req
        .rustdesk_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let id = Uuid::now_v7().to_string();
    let supplied_token = req
        .token
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty());

    let generated_token = if req.mode == ConnectionMode::Reverse && supplied_token.is_none() {
        Some(generate_agent_token())
    } else {
        None
    };

    let raw_token = supplied_token.or_else(|| generated_token.clone());
    let (encrypted_token, blind_index) = match &raw_token {
        Some(tok) => {
            let aad = format!("pc_profiles:{id}:token");
            let enc = state.crypto.encrypt(tok, &aad)?;
            let idx = state.crypto.compute_blind_index(tok);
            (Some(enc), Some(idx))
        }
        None => (None, None),
    };

    let now = Utc::now();
    let profile = PcProfile {
        id: id.clone(),
        name: name.clone(),
        mode: req.mode,
        endpoint_url,
        has_token: encrypted_token.is_some(),
        rustdesk_id,
        os_label: None,
        cpu_label: None,
        is_default: false,
        is_online: false,
        created_at: now,
        updated_at: now,
    };

    let saved = state
        .pc_repo
        .create_profile(profile, encrypted_token, blind_index)
        .await?;

    let reverse_command = if req.mode == ConnectionMode::Reverse {
        raw_token.as_deref().map(|t| build_reverse_command(&state, t))
    } else {
        None
    };

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "profile.create".into(),
            name,
            "success".into(),
            Some(json!({ "profile_id": id, "mode": req.mode.as_str() }).to_string()),
        )
        .await;

    Ok((
        StatusCode::CREATED,
        Json(CreatePcProfileResponse {
            profile: saved,
            enrollment_token: if req.mode == ConnectionMode::Reverse {
                raw_token
            } else {
                None
            },
            reverse_command,
        }),
    ))
}

pub async fn update_profile(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
    Json(req): Json<UpdatePcProfileRequest>,
) -> Result<Json<PcProfile>, DomainError> {
    let name = req.name.trim().to_owned();
    if name.len() < 2 || name.len() > 64 {
        return Err(DomainError::Validation(
            "Nama PC profile harus 2–64 karakter".into(),
        ));
    }
    let endpoint_url = if id == "local" {
        None
    } else {
        validate_endpoint_url(req.mode, req.endpoint_url.as_deref())?
    };
    let rustdesk_id = req
        .rustdesk_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let (enc_update, blind_update) = match req
        .token
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
    {
        Some(tok) => {
            let aad = format!("pc_profiles:{id}:token");
            let enc = state.crypto.encrypt(&tok, &aad)?;
            let idx = state.crypto.compute_blind_index(&tok);
            (Some(Some(enc)), Some(Some(idx)))
        }
        None => (None, None),
    };

    let mut updated = state
        .pc_repo
        .update_profile(
            &id,
            name.clone(),
            req.mode,
            endpoint_url,
            rustdesk_id,
            enc_update,
            blind_update,
        )
        .await?;

    updated.is_online = match updated.mode {
        ConnectionMode::Local => true,
        ConnectionMode::Reverse => state.remote_hub.is_reverse_online(&updated.id),
        ConnectionMode::Direct => updated.endpoint_url.is_some(),
    };

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "profile.update".into(),
            name,
            "success".into(),
            Some(json!({ "profile_id": id }).to_string()),
        )
        .await;

    Ok(Json(updated))
}

pub async fn delete_profile(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, DomainError> {
    state.pc_repo.delete_profile(&id).await?;

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "profile.delete".into(),
            id,
            "success".into(),
            None,
        )
        .await;

    Ok(Json(json!({ "ok": true })))
}

pub async fn rotate_profile_token(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
) -> Result<Json<RotateTokenResponse>, DomainError> {
    let record = state
        .pc_repo
        .get_profile_secret(&id)
        .await?
        .ok_or_else(|| DomainError::NotFound(format!("PC profile '{id}' not found")))?;

    if record.profile.mode == ConnectionMode::Local {
        return Err(DomainError::Validation(
            "Profile local tidak menggunakan remote agent token".into(),
        ));
    }

    let token = generate_agent_token();
    let aad = format!("pc_profiles:{id}:token");
    let enc = state.crypto.encrypt(&token, &aad)?;
    let idx = state.crypto.compute_blind_index(&token);

    state
        .pc_repo
        .update_profile(
            &id,
            record.profile.name.clone(),
            record.profile.mode,
            record.profile.endpoint_url.clone(),
            record.profile.rustdesk_id.clone(),
            Some(Some(enc)),
            Some(Some(idx)),
        )
        .await?;

    let reverse_command = build_reverse_command(&state, &token);

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "profile.rotate_token".into(),
            record.profile.name,
            "success".into(),
            None,
        )
        .await;

    Ok(Json(RotateTokenResponse {
        profile_id: id,
        token,
        reverse_command,
    }))
}

pub async fn test_profile_connection(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Path(id): Path<String>,
) -> Result<Json<TestConnectionResponse>, DomainError> {
    let record = state
        .pc_repo
        .get_profile_secret(&id)
        .await?
        .ok_or_else(|| DomainError::NotFound(format!("PC profile '{id}' not found")))?;

    let profile = record.profile;
    match profile.mode {
        ConnectionMode::Local => {
            let ov = tokio::task::spawn_blocking(local_probe::collect_host_overview)
                .await
                .map_err(|e| DomainError::Internal(format!("Host probe panicked: {e}")))?;
            Ok(Json(TestConnectionResponse {
                ok: true,
                mode: ConnectionMode::Local,
                latency_ms: 0,
                message: format!("Host lokal '{}' aktif ({} core)", ov.hostname, ov.logical_processors),
                remote_hostname: Some(ov.hostname),
                os_label: Some(format!("{} {}", ov.os_name, ov.os_version)),
                cpu_label: Some(ov.cpu_brand),
            }))
        }
        ConnectionMode::Reverse => {
            let online = state.remote_hub.is_reverse_online(&profile.id);
            let snap = state.remote_hub.get_reverse_snapshot(&profile.id);
            Ok(Json(TestConnectionResponse {
                ok: online,
                mode: ConnectionMode::Reverse,
                latency_ms: 0,
                message: if online {
                    "Reverse WebSocket Agent aktif & mengirim telemetri live".into()
                } else {
                    "Belum ada Reverse Agent terhubung untuk profile ini".into()
                },
                remote_hostname: Some(profile.name),
                os_label: profile.os_label,
                cpu_label: snap.map(|s| s.snapshot.cpu.brand).or(profile.cpu_label),
            }))
        }
        ConnectionMode::Direct => {
            let endpoint = profile.endpoint_url.as_deref().ok_or_else(|| {
                DomainError::Validation("Endpoint URL kosong pada Direct Pull profile".into())
            })?;
            let decrypted = match record.encrypted_token {
                Some(enc) => {
                    let aad = format!("pc_profiles:{id}:token");
                    Some(state.crypto.decrypt(&enc, &aad)?)
                }
                None => None,
            };
            let result = state
                .remote_hub
                .test_direct_endpoint(endpoint, decrypted.as_deref())
                .await;
            if result.os_label.is_some() || result.cpu_label.is_some() {
                let _ = state
                    .pc_repo
                    .update_profile_metadata(
                        &id,
                        result.os_label.clone(),
                        result.cpu_label.clone(),
                    )
                    .await;
            }
            Ok(Json(result))
        }
    }
}

pub async fn ws_reverse_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AgentWsQuery>,
    ws: WebSocketUpgrade,
) -> Result<impl IntoResponse, DomainError> {
    let raw_token = query
        .token
        .or_else(|| {
            headers
                .get("x-agent-token")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        })
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DomainError::Unauthorized("Missing reverse agent token".into()))?;

    let blind_idx = state.crypto.compute_blind_index(&raw_token);
    let record = state
        .pc_repo
        .find_by_token_blind_index(&blind_idx)
        .await?
        .ok_or_else(|| DomainError::Unauthorized("Unrecognized reverse agent token".into()))?;

    let enc = record
        .encrypted_token
        .as_deref()
        .ok_or_else(|| DomainError::Unauthorized("Profile has no enrolled token".into()))?;
    let aad = format!("pc_profiles:{}:token", record.profile.id);
    let stored_plaintext = state.crypto.decrypt(enc, &aad)?;
    if !constant_time_eq(raw_token.as_bytes(), stored_plaintext.as_bytes()) {
        return Err(DomainError::Unauthorized(
            "Invalid reverse agent token".into(),
        ));
    }

    let pc_id = record.profile.id;
    Ok(ws.on_upgrade(move |socket| handle_reverse_agent_socket(socket, state, pc_id)))
}

async fn handle_reverse_agent_socket(mut socket: WebSocket, state: AppState, pc_id: String) {
    let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::channel(32);
    let mut _guard = None;

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    break;
                };
                if let Ok(text) = serde_json::to_string(&cmd) {
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
            }
            inbound = socket.next() => {
                match inbound {
                    Some(Ok(Message::Text(raw))) => {
                        if let Ok(parsed) = serde_json::from_str::<AgentInboundMessage>(&raw) {
                            match parsed {
                                AgentInboundMessage::AgentHello {
                                    hostname: _,
                                    os_label,
                                    cpu_label,
                                    snapshot,
                                } => {
                                    let _ = state
                                        .pc_repo
                                        .update_profile_metadata(&pc_id, os_label, cpu_label)
                                        .await;
                                    _guard = Some(state.remote_hub.register_reverse_node(
                                        pc_id.clone(),
                                        snapshot,
                                        cmd_tx.clone(),
                                    ));
                                }
                                AgentInboundMessage::AgentTick { snapshot } => {
                                    if _guard.is_none() {
                                        _guard = Some(state.remote_hub.register_reverse_node(
                                            pc_id.clone(),
                                            snapshot.clone(),
                                            cmd_tx.clone(),
                                        ));
                                    }
                                    state.remote_hub.push_reverse_frame(&pc_id, snapshot);
                                }
                                AgentInboundMessage::AgentCommandResult {
                                    req_id,
                                    ok,
                                    payload,
                                    error,
                                } => {
                                    state
                                        .remote_hub
                                        .complete_command_response(&pc_id, &req_id, ok, payload, error)
                                        .await;
                                }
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

pub async fn get_settings(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
) -> Result<Json<AppPreferences>, DomainError> {
    let prefs = state.pc_repo.get_preferences().await?;
    Ok(Json(prefs))
}

pub async fn update_settings(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    Json(req): Json<UpdatePreferencesRequest>,
) -> Result<Json<AppPreferences>, DomainError> {
    let start_page = req.default_start_page.trim().to_owned();
    if !ALLOWED_START_PAGES.contains(&start_page.as_str()) {
        return Err(DomainError::Validation(format!(
            "Invalid default_start_page '{start_page}'"
        )));
    }
    let speed = req.update_speed.trim().to_ascii_lowercase();
    if !ALLOWED_SPEEDS.contains(&speed.as_str()) {
        return Err(DomainError::Validation(format!(
            "Invalid update_speed '{speed}'"
        )));
    }

    let saved = state
        .pc_repo
        .save_preferences(AppPreferences {
            default_start_page: start_page,
            update_speed: speed,
        })
        .await?;

    let _ = state
        .audit_repo
        .record_audit(
            "local".into(),
            auth.claims.username,
            "settings.update".into(),
            "preferences".into(),
            "success".into(),
            None,
        )
        .await;

    Ok(Json(saved))
}

pub async fn resolve_target_profile(
    state: &AppState,
    raw_pc_id: Option<&str>,
) -> Result<PcProfileSecretRecord, DomainError> {
    let pc_id = raw_pc_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("local");
    if let Some(found) = state.pc_repo.get_profile_secret(pc_id).await? {
        return Ok(found);
    }
    if pc_id == "local" {
        let now = Utc::now();
        return Ok(PcProfileSecretRecord {
            profile: PcProfile {
                id: "local".into(),
                name: "Local PC".into(),
                mode: ConnectionMode::Local,
                endpoint_url: None,
                has_token: false,
                rustdesk_id: None,
                os_label: None,
                cpu_label: None,
                is_default: true,
                is_online: true,
                created_at: now,
                updated_at: now,
            },
            encrypted_token: None,
            token_blind_index: None,
        });
    }
    Err(DomainError::NotFound(format!(
        "PC profile '{pc_id}' not found"
    )))
}

pub fn decrypt_profile_token(
    state: &AppState,
    record: &PcProfileSecretRecord,
) -> Result<Option<String>, DomainError> {
    match &record.encrypted_token {
        Some(enc) => {
            let aad = format!("pc_profiles:{}:token", record.profile.id);
            state.crypto.decrypt(enc, &aad).map(Some)
        }
        None => Ok(None),
    }
}

