use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProcessCategory {
    App,
    Background,
    Windows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProcessRuntimeStatus {
    Running,
    Suspended,
    Efficiency,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessItem {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub category: ProcessCategory,
    pub status: ProcessRuntimeStatus,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub exe_path: Option<String>,
    pub user: Option<String>,
    pub is_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuTelemetry {
    pub brand: String,
    pub total_usage_pct: f32,
    pub per_core_usage_pct: Vec<f32>,
    pub frequency_mhz: u64,
    pub base_frequency_mhz: u64,
    pub physical_cores: usize,
    pub logical_processors: usize,
    pub process_count: usize,
    pub thread_count: u32,
    pub handle_count: u32,
    pub uptime_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryTelemetry {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub usage_pct: f32,
    pub committed_bytes: u64,
    pub commit_limit_bytes: u64,
    pub cached_bytes: u64,
    pub paged_pool_bytes: u64,
    pub non_paged_pool_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskTelemetry {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub disk_kind: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub read_bytes_per_sec: u64,
    pub write_bytes_per_sec: u64,
    pub active_time_pct: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NetworkAdapterKind {
    Wifi,
    Ethernet,
    Bluetooth,
    Vpn,
    #[default]
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkTelemetry {
    pub name: String,
    pub rx_bytes_per_sec: u64,
    pub tx_bytes_per_sec: u64,
    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub is_tailscale: bool,
    #[serde(default)]
    pub adapter_kind: NetworkAdapterKind,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub link_speed_bps: Option<u64>,
    #[serde(default)]
    pub is_connected: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct NetworkHistorySample {
    pub rx_bps: u64,
    pub tx_bps: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuTelemetry {
    pub name: String,
    pub utilization_pct: f32,
    pub dedicated_used_bytes: u64,
    pub shared_used_bytes: u64,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerfHistoryPoint {
    pub timestamp_ms: i64,
    pub cpu_total: f32,
    pub per_core: Vec<f32>,
    pub memory_pct: f32,
    pub disk_active_pct: f32,
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
    pub gpu_pct: f32,
    #[serde(default)]
    pub per_network: HashMap<String, NetworkHistorySample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryFrame {
    pub pc_id: String,
    pub timestamp_ms: i64,
    pub cpu: CpuTelemetry,
    pub memory: MemoryTelemetry,
    pub disks: Vec<DiskTelemetry>,
    pub networks: Vec<NetworkTelemetry>,
    pub gpu: GpuTelemetry,
    pub processes: Vec<ProcessItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshotPayload {
    pub snapshot: TelemetryFrame,
    pub history: Vec<PerfHistoryPoint>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TerminateProcessRequest {
    #[serde(default)]
    pub tree: bool,
    #[serde(default)]
    pub signal: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminateProcessResult {
    pub pid: u32,
    pub process_name: String,
    pub tree: bool,
    pub terminated_pids: Vec<u32>,
    pub skipped_protected_pids: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrimMemoryResult {
    pub trimmed_processes: usize,
    pub before_used_bytes: u64,
    pub after_used_bytes: u64,
    pub reclaimed_bytes: u64,
}
