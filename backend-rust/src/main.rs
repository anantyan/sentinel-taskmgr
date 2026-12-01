use clap::Parser;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::net::TcpListener;

use sentinel_taskmgr::config::{AppConfig, CryptographicKeyBundle};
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
use sentinel_taskmgr::infrastructure::system::local_probe;
use sentinel_taskmgr::infrastructure::system::remote_hub::{run_reverse_agent_loop, RemoteNodeHub};
use sentinel_taskmgr::infrastructure::system::telemetry_hub::TelemetryHub;
use sentinel_taskmgr::infrastructure::system::watchdog_engine::WatchdogEngine;
use sentinel_taskmgr::infrastructure::system::win32_controls::{
    elevate_self_priority_high, ControlStateTracker,
};
use sentinel_taskmgr::presentation::router::build_router;
use sentinel_taskmgr::presentation::state::AppState;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "sentinel_taskmgr=info,tower_http=info".into()),
        )
        .json()
        .init();

    let config = AppConfig::parse();
    elevate_self_priority_high();
    let is_shutting_down = Arc::new(AtomicBool::new(false));

    if let Some(hub_ws_url) = config.agent_connect.clone() {
        let token = config
            .agent_token
            .clone()
            .filter(|t| !t.trim().is_empty())
            .ok_or("Missing --agent-token (or SENTINEL_AGENT_TOKEN) for Reverse Agent mode")?;
        let shutdown_signal_task = {
            let flag = Arc::clone(&is_shutting_down);
            tokio::spawn(async move {
                shutdown_signal(flag).await;
            })
        };
        run_reverse_agent_loop(hub_ws_url, token, config.agent_name.clone(), is_shutting_down)
            .await?;
        shutdown_signal_task.abort();
        return Ok(());
    }

    let keys = CryptographicKeyBundle::load_or_create(&config)?;

    let db_path = Path::new(&config.data_dir).join("sentinel.db");
    let db_pool = create_sqlite_pool(Some(&db_path)).await?;

    let crypto = Arc::new(AesGcmCryptoAdapter::new(
        &keys.aes_master_key_hex,
        &keys.hmac_secret_hex,
    )?);
    let jwt = Arc::new(Ed25519JwtAdapter::new(
        &keys.ed25519_seed_hex,
        "sentinel-taskmgr",
    )?);

    let auth_repo: Arc<dyn AuthRepository> = Arc::new(SqliteAuthRepository::new(db_pool.clone()));
    let pc_repo: Arc<dyn PcProfileRepository> =
        Arc::new(SqlitePcProfileRepository::new(db_pool.clone()));
    let audit_repo: Arc<dyn AuditRepository> =
        Arc::new(SqliteAuditRepository::new(db_pool.clone()));
    let watchdog_repo: Arc<dyn WatchdogRepository> =
        Arc::new(SqliteWatchdogRepository::new(db_pool.clone()));

    let overview = tokio::task::spawn_blocking(local_probe::collect_host_overview).await?;
    let os_label = format!("{} {}", overview.os_name, overview.os_version);
    pc_repo
        .ensure_local_profile(overview.hostname.clone(), os_label, overview.cpu_brand.clone())
        .await?;
    watchdog_repo.seed_default_rules_if_empty("local").await?;

    let telemetry = TelemetryHub::start(Arc::clone(&is_shutting_down));
    let remote_hub = RemoteNodeHub::new();
    let control_tracker = ControlStateTracker::default();
    let watchdog = WatchdogEngine::start(
        telemetry.clone(),
        Arc::clone(&watchdog_repo),
        Arc::clone(&audit_repo),
        control_tracker.clone(),
        Arc::clone(&is_shutting_down),
    );
    let state = AppState {
        db_pool,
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
        config: config.clone(),
        is_shutting_down: Arc::clone(&is_shutting_down),
    };

    let app = build_router(state);
    let addr: SocketAddr = config.bind.parse()?;
    let listener = TcpListener::bind(addr).await?;

    tracing::info!(
        bind = %addr,
        hostname = %overview.hostname,
        elevated = overview.is_elevated,
        "Sentinel Task Manager Unified Server listening"
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(is_shutting_down))
        .await?;

    Ok(())
}

async fn shutdown_signal(is_shutting_down: Arc<AtomicBool>) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::warn!("Shutdown signal received, draining connections...");
    is_shutting_down.store(true, Ordering::Release);
}
