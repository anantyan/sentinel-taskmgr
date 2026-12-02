use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tower::ServiceExt;

use sentinel_taskmgr::application::ports::crypto_port::CryptoPort;
use sentinel_taskmgr::application::ports::jwt_port::JwtPort;
use sentinel_taskmgr::config::{AppConfig, CookieSecureMode};
use sentinel_taskmgr::domain::entities::auth::TokenKind;
use sentinel_taskmgr::domain::entities::system::OsFamily;
use sentinel_taskmgr::domain::policies::hard_whitelist::{
    is_hard_protected_process, is_hard_protected_process_for_os,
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

#[test]
fn test_aes_256_gcm_and_blind_index() {
    let crypto = AesGcmCryptoAdapter::new(TEST_AES_KEY, TEST_HMAC_KEY).unwrap();
    let secret = "remote-pc-agent-secret-token-xyz";
    let aad = "pc_profiles:pc-2:token";

    let encrypted = crypto.encrypt(secret, aad).unwrap();
    assert!(!encrypted.contains(secret));

    let decrypted = crypto.decrypt(&encrypted, aad).unwrap();
    assert_eq!(decrypted, secret);

    // Wrong AAD must fail authentication
    assert!(crypto.decrypt(&encrypted, "pc_profiles:pc-3:token").is_err());

    // Deterministic blind index normalizes whitespace and case
    let idx1 = crypto.compute_blind_index("  Agent-Token-ABC ");
    let idx2 = crypto.compute_blind_index("agent-token-abc");
    assert_eq!(idx1, idx2);
}

#[test]
fn test_argon2id_hash_and_verify() {
    let crypto = AesGcmCryptoAdapter::new(TEST_AES_KEY, TEST_HMAC_KEY).unwrap();
    let hash = crypto.hash_secret("SuperStrong#Pass2026").unwrap();

    assert!(crypto.verify_secret("SuperStrong#Pass2026", &hash).unwrap());
    assert!(!crypto.verify_secret("WrongPassword", &hash).unwrap());
}

#[test]
fn test_ed25519_jwt_issuance_and_tamper_rejection() {
    let jwt = Ed25519JwtAdapter::new(TEST_ED_SEED, "sentinel-taskmgr").unwrap();
    let (token, jti) = jwt.issue_access_token("user-1", "arya").unwrap();

    let claims = jwt.verify_token(&token).unwrap();
    assert_eq!(claims.sub, "user-1");
    assert_eq!(claims.username, "arya");
    assert_eq!(claims.jti, jti);
    assert_eq!(claims.token_type, TokenKind::Access);

    // Tamper signature byte
    let mut tampered = token.clone();
    let last_char = tampered.pop().unwrap();
    tampered.push(if last_char == 'A' { 'B' } else { 'A' });
    assert!(jwt.verify_token(&tampered).is_err());

    // Action token differs from Access token
    let (action_tok, _) = jwt.issue_action_token("user-1", "arya", 300).unwrap();
    let action_claims = jwt.verify_token(&action_tok).unwrap();
    assert_eq!(action_claims.token_type, TokenKind::Action);
}

#[test]
fn test_hard_locked_system_process_whitelist() {
    let self_pid = 4242;

    // Cross-OS explicit Windows whitelist verification
    assert!(is_hard_protected_process_for_os(OsFamily::Windows, "System", 4, self_pid));
    assert!(is_hard_protected_process_for_os(
        OsFamily::Windows,
        "System Idle Process",
        0,
        self_pid
    ));
    assert!(is_hard_protected_process_for_os(OsFamily::Windows, "CSRSS.EXE", 512, self_pid));
    assert!(is_hard_protected_process_for_os(
        OsFamily::Windows,
        "C:\\Windows\\System32\\lsass.exe",
        780,
        self_pid
    ));
    assert!(is_hard_protected_process_for_os(OsFamily::Windows, "dwm.exe", 1100, self_pid));
    assert!(!is_hard_protected_process_for_os(OsFamily::Windows, "notepad.exe", 9912, self_pid));

    // Host-OS native wrapper checks
    #[cfg(windows)]
    {
        assert!(is_hard_protected_process("System", 4, self_pid));
        assert!(!is_hard_protected_process("chrome.exe", 14500, self_pid));
    }
    #[cfg(target_os = "linux")]
    {
        assert!(is_hard_protected_process("systemd", 1, self_pid));
        assert!(is_hard_protected_process("sshd", 880, self_pid));
        assert!(!is_hard_protected_process("nginx", 14500, self_pid));
    }
    #[cfg(target_os = "macos")]
    {
        assert!(is_hard_protected_process("launchd", 1, self_pid));
        assert!(is_hard_protected_process("WindowServer", 210, self_pid));
        assert!(!is_hard_protected_process("node", 14500, self_pid));
    }

    // Self-protection applies across all operating systems
    assert!(is_hard_protected_process("custom-helper", self_pid, self_pid));
}

async fn setup_test_router() -> axum::Router {
    let pool = create_sqlite_pool(None).await.unwrap();
    let crypto = Arc::new(AesGcmCryptoAdapter::new(TEST_AES_KEY, TEST_HMAC_KEY).unwrap());
    let jwt = Arc::new(Ed25519JwtAdapter::new(TEST_ED_SEED, "sentinel-taskmgr").unwrap());

    let auth_repo: Arc<dyn AuthRepository> = Arc::new(SqliteAuthRepository::new(pool.clone()));
    let pc_repo: Arc<dyn PcProfileRepository> = Arc::new(SqlitePcProfileRepository::new(pool.clone()));
    let audit_repo: Arc<dyn AuditRepository> = Arc::new(SqliteAuditRepository::new(pool.clone()));
    let watchdog_repo: Arc<dyn WatchdogRepository> =
        Arc::new(SqliteWatchdogRepository::new(pool.clone()));

    pc_repo
        .ensure_local_profile(
            "TEST-WIN11-HOST".into(),
            "Windows 11 Home 26300".into(),
            "AMD Ryzen 5 6600H".into(),
        )
        .await
        .unwrap();

    let config = AppConfig {
        bind: "127.0.0.1:0".into(),
        data_dir: PathBuf::from("./target/test-data"),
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

    let state = AppState {
        db_pool: pool,
        crypto,
        jwt,
        auth_repo,
        pc_repo,
        audit_repo,
        watchdog_repo,
        telemetry,
        remote_hub,
        control_tracker,
        watchdog,
        config,
        is_shutting_down: shutdown,
    };

    build_router(state)
}

async fn read_json_body(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

fn extract_refresh_cookie(resp: &axum::response::Response) -> String {
    resp.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("sentinel_refresh="))
        .expect("Missing sentinel_refresh Set-Cookie header")
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_full_auth_pin_and_system_http_flow() {
    let app = setup_test_router().await;

    // 1. Auth status uninitialized
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let status_body = read_json_body(resp).await;
    assert_eq!(status_body["initialized"], false);

    // 2. Setup initial admin + PIN
    let setup_payload = json!({
        "username": "arya",
        "password": "Sentinel#Password123",
        "action_pin": "2580"
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/setup")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(setup_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    if resp.status() != StatusCode::CREATED {
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8_lossy(&bytes);
        panic!("Expected 201 Created from /api/v1/auth/setup, got {status}: {body}");
    }
    let _initial_cookie = extract_refresh_cookie(&resp);

    // 3. Duplicate setup must return 409 Conflict
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/setup")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(setup_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);

    // 4. Login
    let login_payload = json!({
        "username": "arya",
        "password": "Sentinel#Password123"
    });
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(login_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let login_cookie = extract_refresh_cookie(&resp);
    let login_body = read_json_body(resp).await;
    let access_token = login_body["access_token"].as_str().unwrap().to_owned();

    // 5. Protected /auth/me (without action token)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let me_body = read_json_body(resp).await;
    assert_eq!(me_body["user"]["username"], "arya");
    assert_eq!(me_body["action_unlocked"], false);

    // 6. Unlock actions with WRONG PIN -> 401
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/unlock-actions")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "pin": "0000" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 7. Unlock actions with VALID PIN -> 200 + action_token
    let resp = app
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
    assert_eq!(resp.status(), StatusCode::OK);
    let unlock_body = read_json_body(resp).await;
    let action_token = unlock_body["action_token"].as_str().unwrap().to_owned();

    // Verify /auth/me reflects unlocked state when X-Action-Token is sent
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header("x-action-token", action_token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let me_unlocked = read_json_body(resp).await;
    assert_eq!(me_unlocked["action_unlocked"], true);

    // 8. System overview & PC profiles (local node seeded)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/overview")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let overview = read_json_body(resp).await;
    assert!(overview["logical_processors"].as_u64().unwrap() >= 1);

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/profiles")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let profiles = read_json_body(resp).await;
    assert_eq!(profiles[0]["id"], "local");

    // 9. Refresh rotation
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/refresh")
                .header(header::COOKIE, &login_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let rotated_cookie = extract_refresh_cookie(&resp);

    // 10. Logout clears/revokes refresh family
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/logout")
                .header(header::COOKIE, &rotated_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Attempt refresh after logout must fail 401
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/refresh")
                .header(header::COOKIE, &rotated_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}
