use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use chrono::Utc;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tower::ServiceExt;

use sentinel_taskmgr::application::ports::crypto_port::CryptoPort;
use sentinel_taskmgr::config::{AppConfig, CookieSecureMode};
use sentinel_taskmgr::domain::entities::telemetry::{
    CpuTelemetry, GpuTelemetry, MemoryTelemetry, TelemetryFrame,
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

async fn build_phase5_test_app() -> (
    axum::Router,
    SqlitePool,
    Arc<AesGcmCryptoAdapter>,
    RemoteNodeHub,
    Arc<AtomicBool>,
) {
    let pool = create_sqlite_pool(None).await.unwrap();
    let crypto = Arc::new(AesGcmCryptoAdapter::new(TEST_AES_KEY, TEST_HMAC_KEY).unwrap());
    let jwt = Arc::new(Ed25519JwtAdapter::new(TEST_ED_SEED, "sentinel-taskmgr").unwrap());

    let auth_repo: Arc<dyn AuthRepository> = Arc::new(SqliteAuthRepository::new(pool.clone()));
    let pc_repo: Arc<dyn PcProfileRepository> =
        Arc::new(SqlitePcProfileRepository::new(pool.clone()));
    let audit_repo: Arc<dyn AuditRepository> = Arc::new(SqliteAuditRepository::new(pool.clone()));
    let watchdog_repo: Arc<dyn WatchdogRepository> =
        Arc::new(SqliteWatchdogRepository::new(pool.clone()));

    pc_repo
        .ensure_local_profile("TEST-HOST".into(), "Win 11".into(), "Ryzen 5".into())
        .await
        .unwrap();

    let shutdown = Arc::new(AtomicBool::new(false));
    let telemetry = TelemetryHub::start(Arc::clone(&shutdown));
    let remote_hub = RemoteNodeHub::new();
    let control_tracker = ControlStateTracker::default();
    let watchdog = WatchdogEngine::start(
        telemetry.clone(),
        Arc::clone(&watchdog_repo),
        Arc::clone(&audit_repo),
        control_tracker.clone(),
        Arc::clone(&shutdown),
    );

    let config = AppConfig {
        bind: "127.0.0.1:9470".into(),
        data_dir: PathBuf::from("./target/test-data-p5"),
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
        db_pool: pool.clone(),
        crypto: crypto.clone(),
        jwt,
        auth_repo,
        pc_repo,
        audit_repo,
        watchdog_repo,
        telemetry,
        remote_hub: remote_hub.clone(),
        control_tracker,
        watchdog,
        config,
        is_shutting_down: Arc::clone(&shutdown),
    };

    (build_router(state), pool, crypto, remote_hub, shutdown)
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

fn sample_remote_frame() -> TelemetryFrame {
    TelemetryFrame {
        pc_id: "remote-temp".into(),
        timestamp_ms: Utc::now().timestamp_millis(),
        cpu: CpuTelemetry {
            brand: "Remote Intel Core i7".into(),
            total_usage_pct: 41.5,
            per_core_usage_pct: vec![40.0, 43.0],
            frequency_mhz: 4100,
            base_frequency_mhz: 3600,
            physical_cores: 2,
            logical_processors: 2,
            process_count: 100,
            thread_count: 900,
            handle_count: 15000,
            uptime_seconds: 500,
        },
        memory: MemoryTelemetry {
            total_bytes: 32 * 1024 * 1024 * 1024,
            used_bytes: 12 * 1024 * 1024 * 1024,
            available_bytes: 20 * 1024 * 1024 * 1024,
            usage_pct: 37.5,
            committed_bytes: 14 * 1024 * 1024 * 1024,
            commit_limit_bytes: 40 * 1024 * 1024 * 1024,
            cached_bytes: 3 * 1024 * 1024 * 1024,
            paged_pool_bytes: 500 * 1024 * 1024,
            non_paged_pool_bytes: 250 * 1024 * 1024,
        },
        disks: vec![],
        networks: vec![],
        gpu: GpuTelemetry {
            name: "Remote GPU".into(),
            utilization_pct: 12.0,
            dedicated_used_bytes: 0,
            shared_used_bytes: 0,
            available: true,
        },
        processes: vec![],
    }
}

#[test]
fn test_remote_node_hub_reverse_lifecycle_and_cleanup() {
    let hub = RemoteNodeHub::new();
    let pc_id = "pc-reverse-1".to_owned();
    assert!(!hub.is_reverse_online(&pc_id));

    let (cmd_tx, _cmd_rx) = tokio::sync::mpsc::channel(8);
    {
        let _guard = hub.register_reverse_node(pc_id.clone(), sample_remote_frame(), cmd_tx);
        assert!(hub.is_reverse_online(&pc_id));

        let mut frame2 = sample_remote_frame();
        frame2.cpu.total_usage_pct = 77.2;
        hub.push_reverse_frame(&pc_id, frame2);

        let snap = hub.get_reverse_snapshot(&pc_id).unwrap();
        assert_eq!(snap.snapshot.pc_id, pc_id);
        assert!((snap.snapshot.cpu.total_usage_pct - 77.2).abs() < 0.01);
        assert_eq!(snap.history.len(), 2);
    }

    // Guard dropped -> node cleaned up offline
    assert!(!hub.is_reverse_online(&pc_id));
    assert!(hub.get_reverse_snapshot(&pc_id).is_none());
}

#[tokio::test]
async fn test_phase5_profiles_encryption_settings_and_change_pin() {
    let (app, pool, crypto, hub, shutdown) = build_phase5_test_app().await;

    // 1. Setup Admin & unlock PIN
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
    let action_token = read_json(unlock_resp).await["action_token"]
        .as_str()
        .unwrap()
        .to_owned();

    // 2. Create Direct PC Profile with explicit secret token -> verify AES-256-GCM ciphertext in SQLite
    let raw_direct_secret = "super-secret-remote-pc-bearer-999";
    let create_direct = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/profiles")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "Office Workstation",
                        "mode": "direct",
                        "endpoint_url": "http://100.64.0.22:9470",
                        "token": raw_direct_secret,
                        "rustdesk_id": "123456789"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_direct.status(), StatusCode::CREATED);
    let created_direct_json = read_json(create_direct).await;
    let direct_id = created_direct_json["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(created_direct_json["profile"]["has_token"], true);
    assert_eq!(created_direct_json["profile"]["rustdesk_id"], "123456789");

    // Inspect SQLite row directly: plaintext MUST NEVER be persisted!
    let row = sqlx::query("SELECT encrypted_token, token_blind_index FROM pc_profiles WHERE id = ?")
        .bind(&direct_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let encrypted_blob: String = row.get("encrypted_token");
    assert!(!encrypted_blob.contains(raw_direct_secret));
    assert_eq!(
        crypto
            .decrypt(&encrypted_blob, &format!("pc_profiles:{direct_id}:token"))
            .unwrap(),
        raw_direct_secret
    );
    assert!(crypto
        .decrypt(&encrypted_blob, "pc_profiles:wrong-id:token")
        .is_err());

    // 3. Deleting "local" profile must fail with 400
    let del_local = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/profiles/local")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_local.status(), StatusCode::BAD_REQUEST);

    // 4. Create Reverse Profile -> token auto-generated + rotate token works + hub routes ?pc_id snapshot!
    let create_rev = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/profiles")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "NAT Home Laptop",
                        "mode": "reverse",
                        "rustdesk_id": "998877665"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_rev.status(), StatusCode::CREATED);
    let rev_json = read_json(create_rev).await;
    let rev_id = rev_json["profile"]["id"].as_str().unwrap().to_owned();
    assert!(rev_json["enrollment_token"]
        .as_str()
        .unwrap()
        .starts_with("stma_"));
    assert!(rev_json["reverse_command"]
        .as_str()
        .unwrap()
        .contains("--agent-connect"));

    let rotate_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/profiles/{rev_id}/rotate-token"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rotate_resp.status(), StatusCode::OK);
    let rotated = read_json(rotate_resp).await;
    assert_ne!(rotated["token"], rev_json["enrollment_token"]);

    // Simulate online reverse node -> verify ?pc_id=<rev_id> returns its snapshot & lists online=true
    let (cmd_tx, _cmd_rx) = tokio::sync::mpsc::channel(8);
    let _guard = hub.register_reverse_node(rev_id.clone(), sample_remote_frame(), cmd_tx);

    let snap_remote = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/telemetry/snapshot?pc_id={rev_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(snap_remote.status(), StatusCode::OK);
    assert_eq!(
        read_json(snap_remote).await["snapshot"]["cpu"]["brand"],
        "Remote Intel Core i7"
    );

    // 5. App Settings defaults, persistence, backward-compatible omit, and validation
    let default_settings = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/settings")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(default_settings.status(), StatusCode::OK);
    let default_json = read_json(default_settings).await;
    assert_eq!(default_json["default_start_page"], "/processes");
    assert_eq!(default_json["update_speed"], "normal");
    assert_eq!(default_json["theme"], "dark");

    let put_settings = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/settings")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "default_start_page": "/performance",
                        "update_speed": "high",
                        "theme": "light"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_settings.status(), StatusCode::OK);

    let get_settings = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/settings")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_settings.status(), StatusCode::OK);
    let settings_json = read_json(get_settings).await;
    assert_eq!(settings_json["default_start_page"], "/performance");
    assert_eq!(settings_json["update_speed"], "high");
    assert_eq!(settings_json["theme"], "light");

    // Backward-compatible PUT omitting `theme` preserves previously saved theme ("light")
    let put_without_theme = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/settings")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "default_start_page": "/services", "update_speed": "low" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_without_theme.status(), StatusCode::OK);
    let preserved_json = read_json(put_without_theme).await;
    assert_eq!(preserved_json["default_start_page"], "/services");
    assert_eq!(preserved_json["update_speed"], "low");
    assert_eq!(preserved_json["theme"], "light");

    for bad_body in [
        json!({ "default_start_page": "/invalid", "update_speed": "normal", "theme": "dark" }),
        json!({ "default_start_page": "/processes", "update_speed": "turbo", "theme": "dark" }),
        json!({ "default_start_page": "/processes", "update_speed": "normal", "theme": "oled" }),
    ] {
        let bad_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/v1/settings")
                    .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(bad_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST, "payload: {bad_body}");
    }

    // 6. Change PIN flow (wrong current -> 401; valid change -> old fails, new works)
    let bad_pin_change = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/change-pin")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "current_pin": "0000", "new_pin": "4321" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_pin_change.status(), StatusCode::UNAUTHORIZED);

    let ok_pin_change = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/change-pin")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "current_pin": "2580", "new_pin": "4321" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_pin_change.status(), StatusCode::OK);

    let old_pin_unlock = app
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
    assert_eq!(old_pin_unlock.status(), StatusCode::UNAUTHORIZED);

    let new_pin_unlock = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/unlock-actions")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "pin": "4321" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(new_pin_unlock.status(), StatusCode::OK);

    shutdown.store(true, std::sync::atomic::Ordering::Release);
}
