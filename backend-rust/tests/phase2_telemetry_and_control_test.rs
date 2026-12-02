use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tower::ServiceExt;

use sentinel_taskmgr::config::{AppConfig, CookieSecureMode};
use sentinel_taskmgr::domain::repositories::{
    AuditRepository, AuthRepository, PcProfileRepository, WatchdogRepository,
};
use sentinel_taskmgr::infrastructure::database::sqlite_audit_repo::SqliteAuditRepository;
use sentinel_taskmgr::infrastructure::database::sqlite_auth_repo::SqliteAuthRepository;
use sentinel_taskmgr::infrastructure::database::sqlite_pc_repo::SqlitePcProfileRepository;
use sentinel_taskmgr::infrastructure::database::sqlite_pool::create_sqlite_pool;
use sentinel_taskmgr::infrastructure::database::sqlite_watchdog_repo::SqliteWatchdogRepository;
use sentinel_taskmgr::infrastructure::security::aes_gcm_adapter::AesGcmCryptoAdapter;
use sentinel_taskmgr::infrastructure::security::ed25519_jwt_adapter::Ed25519JwtAdapter;
use sentinel_taskmgr::infrastructure::system::remote_hub::RemoteNodeHub;
use sentinel_taskmgr::infrastructure::system::telemetry_hub::TelemetryHub;
use sentinel_taskmgr::infrastructure::system::watchdog_engine::WatchdogEngine;
use sentinel_taskmgr::infrastructure::system::win32_controls::ControlStateTracker;
use sentinel_taskmgr::presentation::router::build_router;
use sentinel_taskmgr::presentation::state::AppState;

const TEST_AES_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const TEST_HMAC_KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const TEST_ED_SEED: &str = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

async fn build_phase2_test_app() -> (axum::Router, TelemetryHub, Arc<AtomicBool>) {
    let pool = create_sqlite_pool(None).await.unwrap();
    let crypto = Arc::new(AesGcmCryptoAdapter::new(TEST_AES_KEY, TEST_HMAC_KEY).unwrap());
    let jwt = Arc::new(Ed25519JwtAdapter::new(TEST_ED_SEED, "sentinel-taskmgr").unwrap());

    let auth_repo: Arc<dyn AuthRepository> = Arc::new(SqliteAuthRepository::new(pool.clone()));
    let pc_repo: Arc<dyn PcProfileRepository> = Arc::new(SqlitePcProfileRepository::new(pool.clone()));
    let audit_repo: Arc<dyn AuditRepository> = Arc::new(SqliteAuditRepository::new(pool.clone()));
    let watchdog_repo: Arc<dyn WatchdogRepository> =
        Arc::new(SqliteWatchdogRepository::new(pool.clone()));

    let shutdown = Arc::new(AtomicBool::new(false));
    let telemetry = TelemetryHub::start(Arc::clone(&shutdown));
    let control_tracker = ControlStateTracker::default();
    let watchdog = WatchdogEngine::start(
        telemetry.clone(),
        Arc::clone(&watchdog_repo),
        Arc::clone(&audit_repo),
        control_tracker.clone(),
        Arc::clone(&shutdown),
    );

    let config = AppConfig {
        bind: "127.0.0.1:0".into(),
        data_dir: PathBuf::from("./target/test-data-p2"),
        static_dir: PathBuf::from("./target/nonexistent-static"),
        cookie_secure: CookieSecureMode::Auto,
        cors_origin: None,
        aes_master_key: None,
        hmac_secret: None,
        ed25519_seed: None,
        agent_connect: None,
        agent_token: None,
        agent_name: None,
    };

    let state = AppState {
        db_pool: pool,
        crypto,
        jwt,
        auth_repo,
        pc_repo,
        audit_repo,
        watchdog_repo,
        telemetry: telemetry.clone(),
        remote_hub: RemoteNodeHub::new(),
        control_tracker,
        watchdog,
        config,
        is_shutting_down: Arc::clone(&shutdown),
    };

    (build_router(state), telemetry, shutdown)
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn test_telemetry_hub_produces_valid_initial_snapshot() {
    let shutdown = Arc::new(AtomicBool::new(false));
    let hub = TelemetryHub::start(Arc::clone(&shutdown));
    let payload = hub.latest_snapshot();
    shutdown.store(true, std::sync::atomic::Ordering::Release);

    assert!(payload.snapshot.cpu.logical_processors >= 1);
    assert!(payload.snapshot.memory.total_bytes > 0);
    assert!(!payload.snapshot.processes.is_empty());
    assert!(!payload.history.is_empty());
    for proc_item in &payload.snapshot.processes {
        assert!((0.0..=100.0).contains(&proc_item.cpu_pct));
    }
    let last_pt = payload.history.last().unwrap();
    for net in &payload.snapshot.networks {
        assert!(
            net.is_connected,
            "Inactive adapter leaked into telemetry: {}",
            net.name
        );
        assert!(
            last_pt.per_network.contains_key(&net.name),
            "Missing per_network history key for adapter: {}",
            net.name
        );
    }
    assert_eq!(last_pt.per_network.len(), payload.snapshot.networks.len());
    let summary: Vec<String> = payload
        .snapshot
        .networks
        .iter()
        .map(|n| format!("{} ({:?}, up={}, speed={:?})", n.name, n.adapter_kind, n.is_connected, n.link_speed_bps))
        .collect();
    eprintln!("LIVE_ACTIVE_ADAPTERS: {:?}", summary);
}

#[tokio::test]
async fn test_telemetry_snapshot_and_anti_bsod_pin_guards() {
    let (app, _hub, shutdown) = build_phase2_test_app().await;

    // 1. Unauthenticated /telemetry/snapshot -> 401
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/telemetry/snapshot")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Setup admin & PIN
    let setup_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/setup")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "username": "arya",
                        "password": "StrongPassword#2026",
                        "action_pin": "2580"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(setup_resp.status(), StatusCode::CREATED);
    let setup_json = read_json(setup_resp).await;
    let access_token = setup_json["access_token"].as_str().unwrap().to_owned();

    // 2. Authenticated /telemetry/snapshot -> 200
    let snap_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/telemetry/snapshot")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(snap_resp.status(), StatusCode::OK);
    let snap_json = read_json(snap_resp).await;
    assert!(snap_json["snapshot"]["cpu"]["logical_processors"].as_u64().unwrap() >= 1);
    assert!(!snap_json["snapshot"]["processes"].as_array().unwrap().is_empty());
    assert!(!snap_json["history"].as_array().unwrap().is_empty());

    // 3. Terminate protected core PID WITHOUT Action PIN -> 403 PIN_REQUIRED
    let protected_pid: u32 = if cfg!(windows) { 4 } else { 1 };
    let no_pin_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/processes/{protected_pid}/terminate"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "tree": false }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_pin_resp.status(), StatusCode::FORBIDDEN);
    let no_pin_json = read_json(no_pin_resp).await;
    assert_eq!(no_pin_json["code"], "PIN_REQUIRED");

    // 4. Trim memory WITHOUT Action PIN -> 403 PIN_REQUIRED
    let trim_no_pin = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/system/memory/trim")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(trim_no_pin.status(), StatusCode::FORBIDDEN);
    assert_eq!(read_json(trim_no_pin).await["code"], "PIN_REQUIRED");

    // 5. Unlock Action PIN -> then try terminating PID 4 -> 403 PROTECTED_PROCESS
    let unlock_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/unlock-actions")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "pin": "2580" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unlock_resp.status(), StatusCode::OK);
    let action_token = read_json(unlock_resp).await["action_token"]
        .as_str()
        .unwrap()
        .to_owned();

    let kill_sys_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/processes/{protected_pid}/terminate"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "tree": false }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(kill_sys_resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        read_json(kill_sys_resp).await["code"],
        "PROTECTED_PROCESS"
    );

    shutdown.store(true, std::sync::atomic::Ordering::Release);
}
