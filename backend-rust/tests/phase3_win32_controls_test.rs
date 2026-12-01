use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tower::ServiceExt;

use sentinel_taskmgr::config::{AppConfig, CookieSecureMode};
use sentinel_taskmgr::domain::entities::system::OsFamily;
use sentinel_taskmgr::domain::policies::hard_whitelist::{
    is_hard_protected_service, is_hard_protected_service_for_os,
};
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

async fn build_phase3_test_app() -> (axum::Router, Arc<AtomicBool>) {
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
        data_dir: PathBuf::from("./target/test-data-p3"),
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
        telemetry,
        remote_hub: RemoteNodeHub::new(),
        control_tracker,
        watchdog,
        config,
        is_shutting_down: Arc::clone(&shutdown),
    };

    (build_router(state), shutdown)
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn test_hard_protected_core_services_whitelist() {
    assert!(is_hard_protected_service_for_os(OsFamily::Windows, "RpcSs"));
    assert!(is_hard_protected_service_for_os(OsFamily::Windows, "Dhcp"));
    assert!(is_hard_protected_service_for_os(OsFamily::Windows, "EventLog"));
    assert!(is_hard_protected_service_for_os(OsFamily::Windows, "Tailscale"));
    assert!(is_hard_protected_service_for_os(OsFamily::Windows, "WinDefend"));
    assert!(!is_hard_protected_service_for_os(OsFamily::Windows, "Spooler"));

    #[cfg(windows)]
    {
        assert!(is_hard_protected_service("RpcSs"));
        assert!(!is_hard_protected_service("MyCustomAppService"));
    }
    #[cfg(target_os = "linux")]
    {
        assert!(is_hard_protected_service("sshd.service"));
        assert!(is_hard_protected_service("systemd-journald.service"));
        assert!(!is_hard_protected_service("nginx.service"));
    }
    #[cfg(target_os = "macos")]
    {
        assert!(is_hard_protected_service("com.apple.launchd"));
        assert!(is_hard_protected_service("com.apple.WindowServer"));
        assert!(!is_hard_protected_service("com.example.custom"));
    }
}

#[tokio::test]
async fn test_phase3_win32_endpoints_auth_and_protection_guards() {
    let (app, shutdown) = build_phase3_test_app().await;

    // 1. Unauthenticated endpoints must return 401
    for path in [
        "/api/v1/details/processes",
        "/api/v1/startup",
        "/api/v1/users",
        "/api/v1/services",
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "expected 401 on {path}");
    }

    // 2. Setup admin & unlock PIN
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
    let access_token = read_json(setup_resp).await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();

    // 3. Authenticated GET endpoints
    let details_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/details/processes")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(details_resp.status(), StatusCode::OK);
    let details = read_json(details_resp).await;
    assert!(details.as_array().unwrap().len() > 10);

    let startup_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/startup")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(startup_resp.status(), StatusCode::OK);
    assert!(read_json(startup_resp).await.is_array());

    let users_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/users")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(users_resp.status(), StatusCode::OK);
    assert!(read_json(users_resp).await.is_array());

    let services_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/services")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(services_resp.status(), StatusCode::OK);
    let services = read_json(services_resp).await;
    assert!(services.is_array());

    let protected_pid: u32 = if cfg!(windows) { 4 } else { 1 };
    let protected_svc = if cfg!(windows) {
        "RpcSs"
    } else if cfg!(target_os = "macos") {
        "com.apple.launchd"
    } else {
        "sshd.service"
    };

    // 4. Priority on protected core PID WITHOUT PIN -> 403 PIN_REQUIRED
    let no_pin_prio = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/processes/{protected_pid}/priority"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "priority": "idle" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_pin_prio.status(), StatusCode::FORBIDDEN);
    assert_eq!(read_json(no_pin_prio).await["code"], "PIN_REQUIRED");

    // Stop protected core service WITHOUT PIN -> 403 PIN_REQUIRED
    let no_pin_svc = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/services/{protected_svc}/control"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "action": "stop" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_pin_svc.status(), StatusCode::FORBIDDEN);
    assert_eq!(read_json(no_pin_svc).await["code"], "PIN_REQUIRED");

    // 5. Unlock PIN -> test PROTECTED_PROCESS & VALIDATION_ERROR guards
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

    // Protected OS core PID priority -> 403 PROTECTED_PROCESS
    let protected_prio = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/processes/{protected_pid}/priority"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "priority": "idle" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(protected_prio.status(), StatusCode::FORBIDDEN);
    assert_eq!(read_json(protected_prio).await["code"], "PROTECTED_PROCESS");

    // Realtime priority -> 400 VALIDATION_ERROR
    let realtime_prio = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/processes/999999/priority")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "priority": "realtime" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(realtime_prio.status(), StatusCode::BAD_REQUEST);
    assert_eq!(read_json(realtime_prio).await["code"], "VALIDATION_ERROR");

    // Zero affinity mask -> 400 VALIDATION_ERROR
    let zero_aff = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/processes/999999/affinity")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "affinity_mask": 0 }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(zero_aff.status(), StatusCode::BAD_REQUEST);
    assert_eq!(read_json(zero_aff).await["code"], "VALIDATION_ERROR");

    // Protected core service stop -> 403 PROTECTED_PROCESS
    let protected_svc_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/services/{protected_svc}/control"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "action": "stop" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(protected_svc_resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(read_json(protected_svc_resp).await["code"], "PROTECTED_PROCESS");

    shutdown.store(true, std::sync::atomic::Ordering::Release);
}
