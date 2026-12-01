use axum::extract::{Query, State};
use axum::Json;

use crate::domain::entities::pc_profile::ConnectionMode;
use crate::domain::entities::system::HostOverview;
use crate::domain::errors::DomainError;
use crate::infrastructure::system::local_probe;
use crate::presentation::handlers::profiles_handler::{
    decrypt_profile_token, resolve_target_profile,
};
use crate::presentation::handlers::telemetry_handler::PcTargetQuery;
use crate::presentation::middlewares::jwt_auth::AuthenticatedAdmin;
use crate::presentation::state::AppState;

pub async fn get_system_overview(
    State(state): State<AppState>,
    _auth: AuthenticatedAdmin,
    Query(query): Query<PcTargetQuery>,
) -> Result<Json<HostOverview>, DomainError> {
    let target = resolve_target_profile(&state, query.pc_id.as_deref()).await?;
    match target.profile.mode {
        ConnectionMode::Local => {
            let overview = tokio::task::spawn_blocking(local_probe::collect_host_overview)
                .await
                .map_err(|e| DomainError::Internal(format!("Host probe task failed: {e}")))?;
            Ok(Json(overview))
        }
        ConnectionMode::Reverse => {
            let val = state
                .remote_hub
                .send_reverse_command(&target.profile.id, "overview", serde_json::json!({}))
                .await?;
            let parsed: HostOverview = serde_json::from_value(val)
                .map_err(|e| DomainError::Internal(format!("Invalid remote overview: {e}")))?;
            Ok(Json(parsed))
        }
        ConnectionMode::Direct => {
            let endpoint = target.profile.endpoint_url.as_deref().ok_or_else(|| {
                DomainError::Validation("Endpoint URL kosong pada profile Direct Pull".into())
            })?;
            let tok = decrypt_profile_token(&state, &target)?;
            let val = state
                .remote_hub
                .proxy_direct_get(endpoint, "/api/v1/system/overview", tok.as_deref())
                .await?;
            let parsed: HostOverview = serde_json::from_value(val)
                .map_err(|e| DomainError::Internal(format!("Invalid remote overview: {e}")))?;
            Ok(Json(parsed))
        }
    }
}
