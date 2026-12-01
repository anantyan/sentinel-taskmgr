use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;
use std::sync::atomic::Ordering;

use crate::presentation::state::AppState;

pub async fn readiness_probe(State(state): State<AppState>) -> impl IntoResponse {
    if state.is_shutting_down.load(Ordering::Acquire) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "DRAINING" })),
        );
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "HEALTHY",
            "service": "sentinel-taskmgr",
            "version": env!("CARGO_PKG_VERSION"),
        })),
    )
}
