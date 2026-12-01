use std::net::IpAddr;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, Networks, ProcessRefreshKind, RefreshKind, System};

use crate::domain::entities::system::{HostOverview, OsFamily};
use crate::infrastructure::system::unix_parsers::build_host_capabilities;
use crate::infrastructure::system::win32_perf::Win32PdhSampler;

#[cfg(target_os = "linux")]
fn has_systemd_runtime() -> bool {
    std::path::Path::new("/run/systemd/system").exists()
        || std::process::Command::new("systemctl")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn has_systemd_runtime() -> bool {
    true
}

pub fn collect_host_overview() -> HostOverview {
    let mut sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing())
            .with_memory(MemoryRefreshKind::everything())
            .with_processes(ProcessRefreshKind::nothing()),
    );
    sys.refresh_memory();

    let hostname = System::host_name().unwrap_or_else(|| "Sentinel-Host".into());
    let os_name = System::name().unwrap_or_else(|| "Unknown OS".into());
    let os_version = System::os_version().unwrap_or_else(|| "Unknown".into());
    let kernel_version = System::kernel_version().unwrap_or_else(|| "Unknown".into());
    let cpu_brand = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_owned())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "Unknown Processor".into());
    let logical_processors = sys.cpus().len();
    let physical_cores = sys.physical_core_count().unwrap_or(logical_processors);

    let networks = Networks::new_with_refreshed_list();
    let mut ip_addresses = Vec::new();
    for (_iface, data) in &networks {
        for ip_net in data.ip_networks() {
            if let IpAddr::V4(v4) = ip_net.addr {
                if !v4.is_loopback() && !v4.is_link_local() {
                    let s = v4.to_string();
                    if !ip_addresses.contains(&s) {
                        ip_addresses.push(s);
                    }
                }
            }
        }
    }

    let is_elevated = is_current_process_elevated();
    let gpu_available = Win32PdhSampler::new()
        .map(|mut s| s.sample().gpu_available)
        .unwrap_or(false);
    let capabilities = build_host_capabilities(
        OsFamily::default(),
        &os_name,
        &os_version,
        is_elevated,
        gpu_available,
        has_systemd_runtime(),
    );

    HostOverview {
        hostname,
        os_name,
        os_version,
        kernel_version,
        cpu_brand,
        physical_cores,
        logical_processors,
        total_memory_bytes: sys.total_memory(),
        used_memory_bytes: sys.used_memory(),
        uptime_seconds: System::uptime(),
        is_elevated,
        agent_pid: std::process::id(),
        ip_addresses,
        process_count: sys.processes().len(),
        capabilities,
    }
}

#[cfg(windows)]
fn is_current_process_elevated() -> bool {
    use std::ffi::c_void;
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token_handle: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token_handle) == 0 {
            return false;
        }

        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut return_length: u32 = 0;
        let ok = GetTokenInformation(
            token_handle,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut return_length,
        );
        CloseHandle(token_handle);

        ok != 0 && elevation.TokenIsElevated != 0
    }
}

#[cfg(unix)]
fn is_current_process_elevated() -> bool {
    unsafe { libc::geteuid() == 0 }
}
