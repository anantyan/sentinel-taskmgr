use sqlx::SqlitePool;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::application::ports::crypto_port::CryptoPort;
use crate::application::ports::jwt_port::JwtPort;
use crate::config::AppConfig;
use crate::domain::repositories::{
    AuditRepository, AuthRepository, PcProfileRepository, WatchdogRepository,
};
use crate::infrastructure::system::remote_hub::RemoteNodeHub;
use crate::infrastructure::system::telemetry_hub::TelemetryHub;
use crate::infrastructure::system::watchdog_engine::WatchdogEngine;
use crate::infrastructure::system::win32_controls::ControlStateTracker;

#[derive(Clone)]
pub struct AppState {
    pub db_pool: SqlitePool,
    pub crypto: Arc<dyn CryptoPort>,
    pub jwt: Arc<dyn JwtPort>,
    pub auth_repo: Arc<dyn AuthRepository>,
    pub pc_repo: Arc<dyn PcProfileRepository>,
    pub audit_repo: Arc<dyn AuditRepository>,
    pub watchdog_repo: Arc<dyn WatchdogRepository>,
    pub telemetry: TelemetryHub,
    pub remote_hub: RemoteNodeHub,
    pub control_tracker: ControlStateTracker,
    pub watchdog: WatchdogEngine,
    pub config: AppConfig,
    pub is_shutting_down: Arc<AtomicBool>,
}
