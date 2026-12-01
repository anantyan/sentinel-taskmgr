use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use chrono::Utc;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower::ServiceExt;

use sentinel_taskmgr::config::{AppConfig, CookieSecureMode};
use sentinel_taskmgr::domain::entities::telemetry::{
    CpuTelemetry, GpuTelemetry, MemoryTelemetry, ProcessCategory, ProcessItem,
    ProcessRuntimeStatus, TelemetryFrame,
};
use sentinel_taskmgr::domain::entities::watchdog::{
    WatchdogAction, WatchdogMetric, WatchdogRule,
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
use sentinel_taskmgr::infrastructure::system::watchdog_engine::{
    WatchdogEngine, WatchdogEvaluator,
};
use sentinel_taskmgr::infrastructure::system::win32_controls::ControlStateTracker;
use sentinel_taskmgr::presentation::router::build_router;
use sentinel_taskmgr::presentation::state::AppState;

const TEST_AES_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const TEST_HMAC_KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const TEST_ED_SEED: &str = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

fn sample_frame(processes: Vec<ProcessItem>, total_cpu: f32) -> TelemetryFrame {
    TelemetryFrame {
        pc_id: "local".into(),
        timestamp_ms: Utc::now().timestamp_millis(),
        cpu: CpuTelemetry {
            brand: "AMD Ryzen 5 6600H".into(),
            total_usage_pct: total_cpu,
            per_core_usage_pct: vec![total_cpu; 12],
            frequency_mhz: 3600,
            base_frequency_mhz: 3300,
            physical_cores: 6,
            logical_processors: 12,
            process_count: processes.len(),
            thread_count: 200,
            handle_count: 5000,
            uptime_seconds: 1200,
        },
        memory: MemoryTelemetry {
            total_bytes: 16 * 1024 * 1024 * 1024,
            used_bytes: 10 * 1024 * 1024 * 1024,
            available_bytes: 6 * 1024 * 1024 * 1024,
            usage_pct: 62.5,
            committed_bytes: 11 * 1024 * 1024 * 1024,
            commit_limit_bytes: 20 * 1024 * 1024 * 1024,
            cached_bytes: 2 * 1024 * 1024 * 1024,
            paged_pool_bytes: 400 * 1024 * 1024,
            non_paged_pool_bytes: 200 * 1024 * 1024,
        },
        disks: vec![],
        networks: vec![],
        gpu: GpuTelemetry {
            name: "AMD Radeon".into(),
            utilization_pct: 5.0,
            dedicated_used_bytes: 0,
            shared_used_bytes: 0,
            available: true,
        },
        processes,
    }
}

fn sample_proc(pid: u32, name: &str, cpu_pct: f32, protected: bool) -> ProcessItem {
    ProcessItem {
        pid,
        parent_pid: Some(100),
        name: name.into(),
        category: ProcessCategory::App,
        status: ProcessRuntimeStatus::Running,
        cpu_pct,
        memory_bytes: 512 * 1024 * 1024,
        disk_read_bps: 0,
        disk_write_bps: 0,
        exe_path: None,
        user: Some("arya".into()),
        is_protected: protected,
    }
}

#[test]
fn test_watchdog_evaluator_duration_cooldown_and_whitelist_guards() {
    let mut eval = WatchdogEvaluator::default();
    let now = Utc::now();
    let rules = vec![WatchdogRule {
        id: "r1".into(),
        pc_id: "local".into(),
        name: "Runaway CPU".into(),
        enabled: true,
        metric: WatchdogMetric::ProcessCpu,
        threshold: 80.0,
        duration_secs: 10,
        process_pattern: Some("runaway".into()),
        action: WatchdogAction::Throttle,
        cooldown_secs: 30,
        created_at: now,
        updated_at: now,
    }];

    let whitelist = HashSet::from(["whitelisted.exe".to_owned()]);
    let frame = sample_frame(
        vec![
            sample_proc(4, "System", 99.0, true),
            sample_proc(200, "whitelisted.exe", 95.0, false),
            sample_proc(300, "runaway_worker.exe", 88.0, false),
        ],
        85.0,
    );

    let t0 = Instant::now();
    // t=0: breach starts -> must not trigger yet
    assert!(eval.evaluate_frame(&frame, &rules, &whitelist, 9999, t0).is_empty());

    // t=5s (< 10s duration) -> still no trigger
    assert!(eval
        .evaluate_frame(&frame, &rules, &whitelist, 9999, t0 + Duration::from_secs(5))
        .is_empty());

    // t=11s (>= 10s duration) -> fires on runaway_worker.exe (never System or whitelisted.exe!)
    let fired = eval.evaluate_frame(&frame, &rules, &whitelist, 9999, t0 + Duration::from_secs(11));
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].target_pid, Some(300));
    assert_eq!(fired[0].target_name.as_deref(), Some("runaway_worker.exe"));

    // t=22s (within 30s cooldown since t=11s) -> suppressed
    assert!(eval
        .evaluate_frame(&frame, &rules, &whitelist, 9999, t0 + Duration::from_secs(22))
        .is_empty());

    // t=42s (past cooldown AND sustained >= 10s since re-breach) -> fires again
    let fired2 = eval.evaluate_frame(&frame, &rules, &whitelist, 9999, t0 + Duration::from_secs(42));
    assert_eq!(fired2.len(), 1);
}

async fn build_phase4_test_app() -> (axum::Router, Arc<AtomicBool>) {
    let pool = create_sqlite_pool(None).await.unwrap();
    let crypto = Arc::new(AesGcmCryptoAdapter::new(TEST_AES_KEY, TEST_HMAC_KEY).unwrap());
    let jwt = Arc::new(Ed25519JwtAdapter::new(TEST_ED_SEED, "sentinel-taskmgr").unwrap());

    let auth_repo: Arc<dyn AuthRepository> = Arc::new(SqliteAuthRepository::new(pool.clone()));
    let pc_repo: Arc<dyn PcProfileRepository> = Arc::new(SqlitePcProfileRepository::new(pool.clone()));
    let audit_repo: Arc<dyn AuditRepository> = Arc::new(SqliteAuditRepository::new(pool.clone()));
    let watchdog_repo: Arc<dyn WatchdogRepository> =
        Arc::new(SqliteWatchdogRepository::new(pool.clone()));

    pc_repo
        .ensure_local_profile("TEST-HOST".into(), "Win 11".into(), "Ryzen 5".into())
        .await
        .unwrap();
    watchdog_repo.seed_default_rules_if_empty("local").await.unwrap();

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
        data_dir: PathBuf::from("./target/test-data-p4"),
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

#[tokio::test]
async fn test_phase4_watchdog_whitelist_panic_and_audit_flow() {
    let (app, shutdown) = build_phase4_test_app().await;

    // Setup admin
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

    // Seeded starter rules exist
    let rules_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/watchdog/rules")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rules_resp.status(), StatusCode::OK);
    let rules = read_json(rules_resp).await;
    assert_eq!(rules.as_array().unwrap().len(), 2);

    // Offenders endpoint returns non-empty list
    let off_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/kill-switch/offenders")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(off_resp.status(), StatusCode::OK);
    assert!(!read_json(off_resp).await["offenders"].as_array().unwrap().is_empty());

    // Panic WITHOUT Action PIN -> 403 PIN_REQUIRED
    let panic_no_pin = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/kill-switch/panic")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "mode": "trim_ram" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(panic_no_pin.status(), StatusCode::FORBIDDEN);
    assert_eq!(read_json(panic_no_pin).await["code"], "PIN_REQUIRED");

    // Unlock PIN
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

    // Create rule -> 201, toggle -> 200, delete -> 200
    let create_rule_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/watchdog/rules")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "Chrome RAM Guard",
                        "enabled": true,
                        "metric": "process_ram_mb",
                        "threshold": 4096.0,
                        "duration_secs": 30,
                        "process_pattern": "chrome",
                        "action": "throttle",
                        "cooldown_secs": 120
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_rule_resp.status(), StatusCode::CREATED);
    let created_id = read_json(create_rule_resp).await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let del_rule_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/watchdog/rules/{created_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_rule_resp.status(), StatusCode::OK);

    // Add & read custom whitelist
    let add_wl = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/whitelist")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "process_name": "Code.exe", "reason": "IDE" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(add_wl.status(), StatusCode::CREATED);

    let wl_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/whitelist")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let wl_json = read_json(wl_resp).await;
    assert!(wl_json["hard_locked"].as_array().unwrap().len() >= 10);
    assert_eq!(wl_json["custom"][0]["process_name"], "Code.exe");

    // Panic targeting protected OS core PID -> skipped_protected includes it!
    let protected_pid: u32 = if cfg!(windows) { 4 } else { 1 };
    let panic_prot = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/kill-switch/panic")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", &action_token)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "mode": "kill_top", "target_pids": [protected_pid] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(panic_prot.status(), StatusCode::OK);
    let panic_prot_json = read_json(panic_prot).await;
    assert_eq!(panic_prot_json["skipped_protected"][0], protected_pid);

    // Audit & Spike events endpoints
    let audit_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/events/audit")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(audit_resp.status(), StatusCode::OK);
    assert!(!read_json(audit_resp).await.as_array().unwrap().is_empty());

    let spikes_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/events/spikes")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(spikes_resp.status(), StatusCode::OK);

    shutdown.store(true, std::sync::atomic::Ordering::Release);
}
