use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchdogMetric {
    ProcessCpu,
    ProcessRamMb,
    TotalCpu,
    TotalRamPct,
}

impl WatchdogMetric {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProcessCpu => "process_cpu",
            Self::ProcessRamMb => "process_ram_mb",
            Self::TotalCpu => "total_cpu",
            Self::TotalRamPct => "total_ram_pct",
        }
    }

    pub fn from_db(raw: &str) -> Self {
        match raw {
            "process_ram_mb" => Self::ProcessRamMb,
            "total_cpu" => Self::TotalCpu,
            "total_ram_pct" => Self::TotalRamPct,
            _ => Self::ProcessCpu,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchdogAction {
    Alert,
    Throttle,
    Suspend,
    Kill,
    KillTree,
}

impl WatchdogAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Alert => "alert",
            Self::Throttle => "throttle",
            Self::Suspend => "suspend",
            Self::Kill => "kill",
            Self::KillTree => "kill_tree",
        }
    }

    pub fn from_db(raw: &str) -> Self {
        match raw {
            "throttle" => Self::Throttle,
            "suspend" => Self::Suspend,
            "kill" => Self::Kill,
            "kill_tree" => Self::KillTree,
            _ => Self::Alert,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchdogRule {
    pub id: String,
    pub pc_id: String,
    pub name: String,
    pub enabled: bool,
    pub metric: WatchdogMetric,
    pub threshold: f64,
    pub duration_secs: i64,
    pub process_pattern: Option<String>,
    pub action: WatchdogAction,
    pub cooldown_secs: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateWatchdogRuleRequest {
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub metric: WatchdogMetric,
    pub threshold: f64,
    pub duration_secs: i64,
    pub process_pattern: Option<String>,
    pub action: WatchdogAction,
    pub cooldown_secs: i64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateWatchdogRuleRequest {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub metric: Option<WatchdogMetric>,
    pub threshold: Option<f64>,
    pub duration_secs: Option<i64>,
    pub process_pattern: Option<String>,
    pub action: Option<WatchdogAction>,
    pub cooldown_secs: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhitelistEntry {
    pub id: String,
    pub pc_id: String,
    pub process_name: String,
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhitelistResponse {
    pub hard_locked: Vec<String>,
    pub custom: Vec<WhitelistEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddWhitelistRequest {
    pub process_name: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpikeEvent {
    pub id: String,
    pub pc_id: String,
    pub rule_id: Option<String>,
    pub metric: String,
    pub observed_value: f64,
    pub process_name: Option<String>,
    pub pid: Option<u32>,
    pub action_taken: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub id: String,
    pub pc_id: String,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub outcome: String,
    pub detail_json: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OffenderCandidate {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub memory_mb: f64,
    pub category: String,
    pub severity_score: f32,
    pub user: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmergencyOffendersResponse {
    pub host_cpu_pct: f32,
    pub host_memory_pct: f32,
    pub offenders: Vec<OffenderCandidate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanicReliefMode {
    ThrottleTop,
    SuspendTop,
    KillTop,
    KillTreeTop,
    TrimRam,
    FullRelief,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanicReliefRequest {
    pub mode: PanicReliefMode,
    pub target_pids: Option<Vec<u32>>,
    pub top_n: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanicReliefActionItem {
    pub pid: u32,
    pub name: String,
    pub action: String,
    pub outcome: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanicReliefResult {
    pub mode: PanicReliefMode,
    pub affected: Vec<PanicReliefActionItem>,
    pub skipped_protected: Vec<u32>,
    pub trimmed_processes: usize,
    pub reclaimed_bytes: u64,
}
