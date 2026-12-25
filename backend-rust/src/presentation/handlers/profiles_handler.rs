use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::json;

use crate::application::use_cases::{profile_use_cases, settings_use_cases};
use crate::domain::entities::pc_profile::{
    AppPreferences, CreatePcProfileRequest, CreatePcProfileResponse, PcProfile,
    PcProfileSecretRecord, RotateTokenResponse, TestConnectionResponse, UpdatePcProfileRequest,
    UpdatePreferencesRequest,
};
use crate::domain::errors::DomainError;
use crate::infrastructure::system::remote_hub::AgentInboundMessage;
use crate::presentation::middlewares::jwt_auth::{AuthenticatedAdmin, RequireActionUnlocked};
use crate::presentation::state::AppState;

#[derive(Debug, Deserialize)]
pub struct AgentWsQuery {
    pub token: Option<String>,
}

pub async fn list_profiles(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
) -> Result<Json<Vec<PcProfile>>, DomainError> {
    let profiles =
        profile_use_cases::list_profiles(state.pc_repo.as_ref(), &state.remote_hub).await?;
    Ok(Json(profiles))
}

pub async fn create_profile(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Json(req): Json<CreatePcProfileRequest>,
) -> Result<(StatusCode, Json<CreatePcProfileResponse>), DomainError> {
    let resp = profile_use_cases::create_profile(
        state.pc_repo.as_ref(),
        state.audit_repo.as_ref(),
        state.crypto.as_ref(),
        &state.config.bind,
        &auth.claims.username,
        req,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(resp)))
}

pub async fn update_profile(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
    Json(req): Json<UpdatePcProfileRequest>,
) -> Result<Json<PcProfile>, DomainError> {
    let updated = profile_use_cases::update_profile(
        state.pc_repo.as_ref(),
        state.audit_repo.as_ref(),
        state.crypto.as_ref(),
        &state.remote_hub,
        &auth.claims.username,
        &id,
        req,
    )
    .await?;
    Ok(Json(updated))
}

pub async fn delete_profile(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, DomainError> {
    profile_use_cases::delete_profile(
        state.pc_repo.as_ref(),
        state.audit_repo.as_ref(),
        &auth.claims.username,
        &id,
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn rotate_profile_token(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    _unlocked: RequireActionUnlocked,
    Path(id): Path<String>,
) -> Result<Json<RotateTokenResponse>, DomainError> {
    let rotated = profile_use_cases::rotate_profile_token(
        state.pc_repo.as_ref(),
        state.audit_repo.as_ref(),
        state.crypto.as_ref(),
        &state.config.bind,
        &auth.claims.username,
        &id,
    )
    .await?;
    Ok(Json(rotated))
}

pub async fn test_profile_connection(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Path(id): Path<String>,
) -> Result<Json<TestConnectionResponse>, DomainError> {
    let result = profile_use_cases::test_profile_connection(
        state.pc_repo.as_ref(),
        state.crypto.as_ref(),
        &state.remote_hub,
        &id,
    )
    .await?;
    Ok(Json(result))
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
        .unwrap_or_default();

    let pc_id = profile_use_cases::authenticate_reverse_agent(
        state.pc_repo.as_ref(),
        state.crypto.as_ref(),
        &raw_token,
    )
    .await?;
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
    let prefs = settings_use_cases::get_preferences(state.pc_repo.as_ref()).await?;
    Ok(Json(prefs))
}

pub async fn update_settings(
    State(state): State<AppState>,
    auth: AuthenticatedAdmin,
    Json(req): Json<UpdatePreferencesRequest>,
) -> Result<Json<AppPreferences>, DomainError> {
    let saved = settings_use_cases::update_preferences(
        state.pc_repo.as_ref(),
        state.audit_repo.as_ref(),
        &auth.claims.username,
        req,
    )
    .await?;
    Ok(Json(saved))
}

pub async fn resolve_target_profile(
    state: &AppState,
    raw_pc_id: Option<&str>,
) -> Result<PcProfileSecretRecord, DomainError> {
    profile_use_cases::resolve_target_profile(state.pc_repo.as_ref(), raw_pc_id).await
}

pub fn decrypt_profile_token(
    state: &AppState,
    record: &PcProfileSecretRecord,
) -> Result<Option<String>, DomainError> {
    profile_use_cases::decrypt_profile_token(state.crypto.as_ref(), record)
}
