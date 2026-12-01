use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::Router;
use std::path::{Path, PathBuf};
use tower::ServiceExt;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::presentation::handlers::{
    auth_handler, controls_handler, health_handler, kill_switch_handler, profiles_handler,
    system_handler, telemetry_handler,
};
use crate::presentation::state::AppState;

pub fn build_router(state: AppState) -> Router {
    let api_routes = Router::new()
        .route("/health/readiness", get(health_handler::readiness_probe))
        .route("/auth/status", get(auth_handler::get_auth_status))
        .route("/auth/setup", post(auth_handler::setup_admin))
        .route("/auth/login", post(auth_handler::login_admin))
        .route("/auth/refresh", post(auth_handler::refresh_session))
        .route("/auth/logout", post(auth_handler::logout_admin))
        .route("/auth/me", get(auth_handler::get_me))
        .route("/auth/unlock-actions", post(auth_handler::unlock_actions))
        .route("/auth/change-pin", post(auth_handler::change_pin))
        .route("/system/overview", get(system_handler::get_system_overview))
        .route("/system/memory/trim", post(telemetry_handler::trim_memory))
        .route(
            "/profiles",
            get(profiles_handler::list_profiles).post(profiles_handler::create_profile),
        )
        .route(
            "/profiles/{id}",
            put(profiles_handler::update_profile).delete(profiles_handler::delete_profile),
        )
        .route(
            "/profiles/{id}/test",
            post(profiles_handler::test_profile_connection),
        )
        .route(
            "/profiles/{id}/rotate-token",
            post(profiles_handler::rotate_profile_token),
        )
        .route(
            "/settings",
            get(profiles_handler::get_settings).put(profiles_handler::update_settings),
        )
        .route("/agent/ws", get(profiles_handler::ws_reverse_agent))
        .route(
            "/telemetry/snapshot",
            get(telemetry_handler::get_telemetry_snapshot),
        )
        .route("/ws/telemetry", get(telemetry_handler::ws_telemetry))
        .route(
            "/processes/{pid}/terminate",
            post(telemetry_handler::terminate_process),
        )
        .route(
            "/details/processes",
            get(controls_handler::get_process_details),
        )
        .route(
            "/processes/{pid}/priority",
            post(controls_handler::set_priority),
        )
        .route(
            "/processes/{pid}/affinity",
            post(controls_handler::set_affinity),
        )
        .route(
            "/processes/{pid}/efficiency",
            post(controls_handler::set_efficiency),
        )
        .route(
            "/processes/{pid}/suspend",
            post(controls_handler::suspend_resume),
        )
        .route("/startup", get(controls_handler::list_startup_apps))
        .route("/startup/toggle", post(controls_handler::toggle_startup_app))
        .route("/users", get(controls_handler::list_user_sessions))
        .route("/services", get(controls_handler::list_services))
        .route(
            "/services/{name}/control",
            post(controls_handler::control_service),
        )
        .route(
            "/kill-switch/offenders",
            get(kill_switch_handler::get_offenders),
        )
        .route(
            "/kill-switch/panic",
            post(kill_switch_handler::execute_panic_relief),
        )
        .route(
            "/watchdog/rules",
            get(kill_switch_handler::list_watchdog_rules)
                .post(kill_switch_handler::create_watchdog_rule),
        )
        .route(
            "/watchdog/rules/{id}",
            put(kill_switch_handler::update_watchdog_rule)
                .delete(kill_switch_handler::delete_watchdog_rule),
        )
        .route(
            "/whitelist",
            get(kill_switch_handler::get_whitelist)
                .post(kill_switch_handler::add_whitelist_entry),
        )
        .route(
            "/whitelist/{id}",
            delete(kill_switch_handler::delete_whitelist_entry),
        )
        .route("/events/spikes", get(kill_switch_handler::list_spike_events))
        .route("/events/audit", get(kill_switch_handler::list_audit_logs));

    let mut router = Router::new()
        .nest("/api/v1", api_routes)
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http());

    if let Some(origin) = &state.config.cors_origin {
        if let Ok(parsed) = HeaderValue::from_str(origin.trim()) {
            let cors = CorsLayer::new()
                .allow_origin(AllowOrigin::exact(parsed))
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE, Method::OPTIONS])
                .allow_headers([
                    header::AUTHORIZATION,
                    header::CONTENT_TYPE,
                    header::HeaderName::from_static("x-action-token"),
                ])
                .allow_credentials(true);
            router = router.layer(cors);
        }
    }

    let static_dir = state.config.static_dir.clone();
    let index_path = Path::new(&static_dir).join("index.html");
    if static_dir.exists() && index_path.exists() {
        router = router.fallback(move |req: Request<axum::body::Body>| {
            serve_spa_or_static(static_dir.clone(), index_path.clone(), req)
        });
    }

    router.with_state(state)
}

async fn serve_spa_or_static(
    static_dir: PathBuf,
    index_path: PathBuf,
    req: Request<axum::body::Body>,
) -> Response {
    let path = req.uri().path().to_owned();
    if path.starts_with("/api/") {
        return (StatusCode::NOT_FOUND, "API route not found").into_response();
    }

    let serve_dir = ServeDir::new(&static_dir);
    if let Ok(res) = serve_dir.oneshot(req).await.map_err(|_| ()) {
        if res.status() != StatusCode::NOT_FOUND {
            return res.into_response();
        }
    }

    match tokio::fs::read_to_string(&index_path).await {
        Ok(html) => (StatusCode::OK, Html(html)).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "SPA index.html missing").into_response(),
    }
}
