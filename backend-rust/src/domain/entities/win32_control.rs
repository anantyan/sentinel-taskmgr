use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessPriority {
    Idle,
    BelowNormal,
    Normal,
    AboveNormal,
    High,
    Realtime,
    Unknown,
}

impl ProcessPriority {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::BelowNormal => "below_normal",
            Self::Normal => "normal",
            Self::AboveNormal => "above_normal",
            Self::High => "high",
            Self::Realtime => "realtime",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse_writable(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "idle" => Ok(Self::Idle),
            "below_normal" => Ok(Self::BelowNormal),
            "normal" => Ok(Self::Normal),
            "above_normal" => Ok(Self::AboveNormal),
            "high" => Ok(Self::High),
            "realtime" => Err("Priority Realtime diblokir demi stabilitas OS Windows".into()),
            other => Err(format!("Priority tidak dikenal: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessDetailItem {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub status: String,
    pub user: Option<String>,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub priority: ProcessPriority,
    pub affinity_mask: u64,
    pub system_affinity_mask: u64,
    pub efficiency_mode: bool,
    pub suspended: bool,
    pub exe_path: Option<String>,
    pub is_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPriorityRequest {
    pub priority: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetAffinityRequest {
    pub affinity_mask: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetEfficiencyRequest {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuspendResumeRequest {
    pub suspend: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessControlResult {
    pub pid: u32,
    pub process_name: String,
    pub action: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartupScope {
    Hkcu,
    Hklm,
    User,
    System,
}

impl StartupScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hkcu => "hkcu",
            Self::Hklm => "hklm",
            Self::User => "user",
            Self::System => "system",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupAppItem {
    pub id: String,
    pub name: String,
    pub command: String,
    pub scope: StartupScope,
    pub enabled: bool,
    pub registry_path: String,
    pub requires_elevation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToggleStartupRequest {
    pub scope: StartupScope,
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowsUserProcessSummary {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub is_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowsUserSession {
    pub username: String,
    pub session_id: Option<u32>,
    pub session_state: String,
    pub process_count: usize,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub disk_bps: u64,
    pub top_processes: Vec<WindowsUserProcessSummary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStatus {
    Running,
    Stopped,
    Paused,
    StartPending,
    StopPending,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStartType {
    Auto,
    Manual,
    Disabled,
    System,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowsServiceItem {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub pid: Option<u32>,
    pub status: ServiceStatus,
    pub start_type: ServiceStartType,
    pub is_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceControlRequest {
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceControlResult {
    pub name: String,
    pub action: String,
    pub status: ServiceStatus,
}
