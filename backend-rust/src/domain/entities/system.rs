use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OsFamily {
    Windows,
    Linux,
    Macos,
}

impl Default for OsFamily {
    fn default() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Self::Macos
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceManagerKind {
    Scm,
    Systemd,
    Launchd,
    None,
}

impl Default for ServiceManagerKind {
    fn default() -> Self {
        match OsFamily::default() {
            OsFamily::Windows => Self::Scm,
            OsFamily::Linux => Self::Systemd,
            OsFamily::Macos => Self::Launchd,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupManagerKind {
    Registry,
    XdgSystemd,
    Launchagents,
    None,
}

impl Default for StartupManagerKind {
    fn default() -> Self {
        match OsFamily::default() {
            OsFamily::Windows => Self::Registry,
            OsFamily::Linux => Self::XdgSystemd,
            OsFamily::Macos => Self::Launchagents,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostCapabilities {
    pub os_family: OsFamily,
    pub os_variant: String,
    pub service_manager: ServiceManagerKind,
    pub startup_manager: StartupManagerKind,
    pub throttle_label: String,
    pub supports_priority: bool,
    pub supports_affinity: bool,
    pub supports_efficiency: bool,
    pub supports_suspend: bool,
    pub supports_graceful_stop: bool,
    pub supports_trim_ram: bool,
    pub supports_services: bool,
    pub supports_startup: bool,
    pub supports_gpu_metrics: bool,
}

impl Default for HostCapabilities {
    fn default() -> Self {
        Self {
            os_family: OsFamily::Windows,
            os_variant: "Windows".into(),
            service_manager: ServiceManagerKind::Scm,
            startup_manager: StartupManagerKind::Registry,
            throttle_label: "EcoQoS".into(),
            supports_priority: true,
            supports_affinity: true,
            supports_efficiency: true,
            supports_suspend: true,
            supports_graceful_stop: false,
            supports_trim_ram: true,
            supports_services: true,
            supports_startup: true,
            supports_gpu_metrics: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostOverview {
    pub hostname: String,
    pub os_name: String,
    pub os_version: String,
    pub kernel_version: String,
    pub cpu_brand: String,
    pub physical_cores: usize,
    pub logical_processors: usize,
    pub total_memory_bytes: u64,
    pub used_memory_bytes: u64,
    pub uptime_seconds: u64,
    pub is_elevated: bool,
    pub agent_pid: u32,
    pub ip_addresses: Vec<String>,
    pub process_count: usize,
    #[serde(default)]
    pub capabilities: HostCapabilities,
}
