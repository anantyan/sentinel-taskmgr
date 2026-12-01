use crate::domain::entities::system::{
    HostCapabilities, OsFamily, ServiceManagerKind, StartupManagerKind,
};
use crate::domain::entities::win32_control::{
    ProcessPriority, ServiceStartType, ServiceStatus, StartupAppItem, StartupScope,
    WindowsServiceItem,
};
use crate::domain::policies::hard_whitelist::is_hard_protected_service_for_os;
use crate::infrastructure::system::win32_perf::Win32MemoryPerf;
use std::collections::HashMap;

/// Distinguishes Windows 11, Windows 10 (1709+), Windows 10 Legacy (<16299), and Windows Server 2016–2025.
/// Returns `(variant_label, supports_ecoqos)`.
pub fn classify_windows_variant(os_name: &str, os_version: &str) -> (String, bool) {
    let name_lower = os_name.to_ascii_lowercase();
    let ver_trimmed = os_version.trim();

    let build_num: u32 = ver_trimmed
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .max()
        .unwrap_or(0);

    if name_lower.contains("server") {
        let server_label = if build_num >= 26100 {
            "Windows Server 2025"
        } else if build_num >= 20348 || name_lower.contains("2022") {
            "Windows Server 2022"
        } else if build_num >= 17763 || name_lower.contains("2019") {
            "Windows Server 2019"
        } else {
            "Windows Server 2016"
        };
        // ProcessPowerThrottling (EcoQoS) works reliably on Server 2022+ (build >= 20348); older uses priority fallback
        return (server_label.into(), build_num >= 20348);
    }

    if build_num >= 22000 || name_lower.contains("11") {
        return ("Windows 11".into(), true);
    }

    if build_num >= 16299 {
        return ("Windows 10".into(), true);
    }

    if build_num > 0 {
        return ("Windows 10 (Legacy)".into(), false);
    }

    ("Windows".into(), true)
}

pub fn build_host_capabilities(
    os_family: OsFamily,
    os_name: &str,
    os_version: &str,
    is_elevated: bool,
    gpu_available: bool,
    has_service_mgr: bool,
) -> HostCapabilities {
    match os_family {
        OsFamily::Windows => {
            let (variant, supports_ecoqos) = classify_windows_variant(os_name, os_version);
            HostCapabilities {
                os_family: OsFamily::Windows,
                os_variant: variant,
                service_manager: ServiceManagerKind::Scm,
                startup_manager: StartupManagerKind::Registry,
                throttle_label: if supports_ecoqos {
                    "EcoQoS".into()
                } else {
                    "Low Priority".into()
                },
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
        OsFamily::Linux => {
            let label = if os_name.trim().is_empty() {
                "Linux".to_owned()
            } else if os_version.trim().is_empty() {
                os_name.trim().to_owned()
            } else {
                format!("{} {}", os_name.trim(), os_version.trim())
            };
            HostCapabilities {
                os_family: OsFamily::Linux,
                os_variant: label,
                service_manager: if has_service_mgr {
                    ServiceManagerKind::Systemd
                } else {
                    ServiceManagerKind::None
                },
                startup_manager: StartupManagerKind::XdgSystemd,
                throttle_label: "Nice + Ionice".into(),
                supports_priority: true,
                supports_affinity: true,
                supports_efficiency: true,
                supports_suspend: true,
                supports_graceful_stop: true,
                supports_trim_ram: is_elevated,
                supports_services: has_service_mgr,
                supports_startup: true,
                supports_gpu_metrics: gpu_available,
            }
        }
        OsFamily::Macos => {
            let label = if os_version.trim().is_empty() {
                "macOS".to_owned()
            } else {
                format!("macOS {}", os_version.trim())
            };
            HostCapabilities {
                os_family: OsFamily::Macos,
                os_variant: label,
                service_manager: ServiceManagerKind::Launchd,
                startup_manager: StartupManagerKind::Launchagents,
                throttle_label: "E-Core (taskpolicy)".into(),
                supports_priority: true,
                supports_affinity: false,
                supports_efficiency: true,
                supports_suspend: true,
                supports_graceful_stop: true,
                supports_trim_ram: is_elevated,
                supports_services: true,
                supports_startup: true,
                supports_gpu_metrics: gpu_available,
            }
        }
    }
}

pub fn priority_to_unix_nice(priority: ProcessPriority) -> i32 {
    match priority {
        ProcessPriority::Idle => 19,
        ProcessPriority::BelowNormal => 10,
        ProcessPriority::Normal => 0,
        ProcessPriority::AboveNormal => -5,
        ProcessPriority::High => -11,
        ProcessPriority::Realtime => -11,
        ProcessPriority::Unknown => 0,
    }
}

pub fn unix_nice_to_priority(nice: i32) -> ProcessPriority {
    if nice >= 15 {
        ProcessPriority::Idle
    } else if nice >= 5 {
        ProcessPriority::BelowNormal
    } else if nice > -4 {
        ProcessPriority::Normal
    } else if nice > -10 {
        ProcessPriority::AboveNormal
    } else {
        ProcessPriority::High
    }
}

pub fn parse_linux_meminfo(raw: &str) -> Win32MemoryPerf {
    let mut kv: HashMap<&str, u64> = HashMap::new();
    for line in raw.lines() {
        let Some((k, rest)) = line.split_once(':') else {
            continue;
        };
        if let Some(num_str) = rest.split_whitespace().next() {
            if let Ok(kb) = num_str.parse::<u64>() {
                kv.insert(k.trim(), kb.saturating_mul(1024));
            }
        }
    }

    let cached = kv
        .get("Cached")
        .copied()
        .unwrap_or(0)
        .saturating_add(kv.get("Buffers").copied().unwrap_or(0));
    let sreclaimable = kv.get("SReclaimable").copied().unwrap_or(0);
    let sunreclaim = kv.get("SUnreclaim").copied().unwrap_or(0);
    let committed = kv.get("Committed_AS").copied().unwrap_or(0);
    let commit_limit = kv.get("CommitLimit").copied().unwrap_or(0);

    Win32MemoryPerf {
        committed_bytes: committed,
        commit_limit_bytes: commit_limit,
        cached_bytes: cached,
        paged_pool_bytes: sreclaimable,
        non_paged_pool_bytes: sunreclaim,
        ..Win32MemoryPerf::default()
    }
}

/// Parses `systemctl list-units --type=service --all --no-pager --no-legend --plain` and optional
/// `systemctl list-unit-files --type=service --no-pager --no-legend --plain`.
pub fn parse_linux_systemd_units(
    list_units_out: &str,
    list_unit_files_out: &str,
) -> Vec<WindowsServiceItem> {
    let mut start_types: HashMap<String, ServiceStartType> = HashMap::new();
    for line in list_unit_files_out.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 2 {
            continue;
        }
        let unit = parts[0].trim();
        let state = parts[1].trim().to_ascii_lowercase();
        let st = match state.as_str() {
            "enabled" | "enabled-runtime" => ServiceStartType::Auto,
            "disabled" | "masked" | "masked-runtime" => ServiceStartType::Disabled,
            "static" | "indirect" => ServiceStartType::Manual,
            _ => ServiceStartType::Unknown,
        };
        start_types.insert(unit.to_owned(), st);
    }

    let mut out = Vec::new();
    for line in list_units_out.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() < 4 {
            continue;
        }
        let unit_name = parts[0].trim();
        if !unit_name.ends_with(".service") {
            continue;
        }
        let active = parts[2].trim().to_ascii_lowercase();
        let sub = parts[3].trim().to_ascii_lowercase();
        let description = if parts.len() > 4 {
            parts[4..].join(" ")
        } else {
            unit_name.to_owned()
        };

        let status = match (active.as_str(), sub.as_str()) {
            ("active", "running") | ("active", "exited") => ServiceStatus::Running,
            ("activating", _) => ServiceStatus::StartPending,
            ("deactivating", _) => ServiceStatus::StopPending,
            ("inactive", _) | ("failed", _) => ServiceStatus::Stopped,
            _ => ServiceStatus::Unknown,
        };

        let start_type = start_types
            .get(unit_name)
            .copied()
            .unwrap_or(ServiceStartType::Unknown);
        let short_name = unit_name.trim_end_matches(".service").to_owned();
        let is_protected = is_hard_protected_service_for_os(OsFamily::Linux, unit_name);

        out.push(WindowsServiceItem {
            name: unit_name.to_owned(),
            display_name: short_name,
            description,
            pid: None,
            status,
            start_type,
            is_protected,
        });
    }

    out.sort_by(|a, b| {
        let a_run = a.status == ServiceStatus::Running;
        let b_run = b.status == ServiceStatus::Running;
        b_run
            .cmp(&a_run)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    out
}

pub fn parse_linux_desktop_entry(
    raw: &str,
    filename: &str,
    scope: StartupScope,
    path: &str,
) -> Option<StartupAppItem> {
    let mut in_desktop_entry = false;
    let mut name: Option<String> = None;
    let mut exec_cmd: Option<String> = None;
    let mut hidden = false;
    let mut gnome_enabled = true;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_desktop_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, val)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "Name" if name.is_none() => name = Some(val.to_owned()),
            "Exec" => exec_cmd = Some(val.to_owned()),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            "X-GNOME-Autostart-enabled" => {
                gnome_enabled = !val.eq_ignore_ascii_case("false");
            }
            _ => {}
        }
    }

    let command = exec_cmd?;
    let entry_name = name.unwrap_or_else(|| filename.trim_end_matches(".desktop").to_owned());
    Some(StartupAppItem {
        id: format!("{}:{}", scope.as_str(), filename),
        name: entry_name,
        command,
        scope,
        enabled: !hidden && gnome_enabled,
        registry_path: path.to_owned(),
        requires_elevation: scope == StartupScope::System || scope == StartupScope::Hklm,
    })
}

pub fn parse_linux_nvidia_smi(raw: &str) -> Option<(String, f32, u64)> {
    let line = raw.lines().find(|l| !l.trim().is_empty())?;
    let cols: Vec<&str> = line.split(',').map(str::trim).collect();
    if cols.len() < 3 {
        return None;
    }
    let name = cols[0].to_owned();
    let util = cols[1].parse::<f32>().ok()?.clamp(0.0, 100.0);
    let mem_mb = cols[2].parse::<u64>().ok().unwrap_or(0);
    Some((name, util, mem_mb.saturating_mul(1024 * 1024)))
}

pub fn parse_macos_vm_stat(raw: &str) -> Win32MemoryPerf {
    let mut page_size: u64 = 16384; // Apple Silicon default fallback
    let mut active_pages: u64 = 0;
    let mut inactive_pages: u64 = 0;
    let mut wired_pages: u64 = 0;
    let mut speculative_pages: u64 = 0;
    let mut compressed_pages: u64 = 0;
    let mut file_backed_pages: u64 = 0;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.contains("page size of") {
            if let Some(bytes_word) = trimmed
                .split("page size of")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
            {
                if let Ok(ps) = bytes_word.parse::<u64>() {
                    page_size = ps;
                }
            }
            continue;
        }

        let Some((label, rest)) = trimmed.split_once(':') else {
            continue;
        };
        let count = rest
            .trim()
            .trim_end_matches('.')
            .parse::<u64>()
            .unwrap_or(0);
        match label.trim() {
            "Pages active" => active_pages = count,
            "Pages inactive" => inactive_pages = count,
            "Pages wired down" => wired_pages = count,
            "Pages speculative" => speculative_pages = count,
            "Pages occupied by compressor" => compressed_pages = count,
            "File-backed pages" => file_backed_pages = count,
            _ => {}
        }
    }

    let cached_pages = file_backed_pages.max(inactive_pages + speculative_pages);
    Win32MemoryPerf {
        committed_bytes: (active_pages + wired_pages + compressed_pages).saturating_mul(page_size),
        commit_limit_bytes: 0,
        cached_bytes: cached_pages.saturating_mul(page_size),
        paged_pool_bytes: compressed_pages.saturating_mul(page_size),
        non_paged_pool_bytes: wired_pages.saturating_mul(page_size),
        ..Win32MemoryPerf::default()
    }
}

pub fn parse_macos_launchctl_list(raw: &str) -> Vec<WindowsServiceItem> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("PID") {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('\t').collect();
        let parts = if parts.len() >= 3 {
            parts
        } else {
            trimmed.split_whitespace().collect()
        };
        if parts.len() < 3 {
            continue;
        }

        let pid_str = parts[0].trim();
        let label = parts[2].trim();
        if label.is_empty() {
            continue;
        }

        let pid = if pid_str == "-" {
            None
        } else {
            pid_str.parse::<u32>().ok()
        };
        let status = if pid.is_some() {
            ServiceStatus::Running
        } else {
            ServiceStatus::Stopped
        };
        let is_protected = is_hard_protected_service_for_os(OsFamily::Macos, label);

        out.push(WindowsServiceItem {
            name: label.to_owned(),
            display_name: label.rsplit('.').next().unwrap_or(label).to_owned(),
            description: format!("macOS launchd job ({label})"),
            pid,
            status,
            start_type: ServiceStartType::Auto,
            is_protected,
        });
    }

    out.sort_by(|a, b| {
        let a_run = a.status == ServiceStatus::Running;
        let b_run = b.status == ServiceStatus::Running;
        b_run
            .cmp(&a_run)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    out
}

pub fn parse_macos_launchd_plist(
    raw: &str,
    scope: StartupScope,
    path: &str,
) -> Option<StartupAppItem> {
    fn extract_key_value(xml: &str, key: &str) -> Option<String> {
        let needle = format!("<key>{key}</key>");
        let idx = xml.find(&needle)?;
        let after = &xml[idx + needle.len()..];
        let trimmed = after.trim_start();
        if let Some(rest) = trimmed.strip_prefix("<string>") {
            let end = rest.find("</string>")?;
            return Some(rest[..end].trim().to_owned());
        }
        if trimmed.starts_with("<true/>") {
            return Some("true".into());
        }
        if trimmed.starts_with("<false/>") {
            return Some("false".into());
        }
        if let Some(rest) = trimmed.strip_prefix("<array>") {
            let end_arr = rest.find("</array>")?;
            let inner = &rest[..end_arr];
            let mut args = Vec::new();
            let mut cursor = inner;
            while let Some(s_start) = cursor.find("<string>") {
                let rem = &cursor[s_start + 8..];
                let Some(s_end) = rem.find("</string>") else {
                    break;
                };
                args.push(rem[..s_end].trim().to_owned());
                cursor = &rem[s_end + 9..];
            }
            if !args.is_empty() {
                return Some(args.join(" "));
            }
        }
        None
    }

    let label = extract_key_value(raw, "Label")?;
    let command = extract_key_value(raw, "ProgramArguments")
        .or_else(|| extract_key_value(raw, "Program"))
        .unwrap_or_else(|| label.clone());
    let disabled = extract_key_value(raw, "Disabled")
        .map(|v| v == "true")
        .unwrap_or(false);

    Some(StartupAppItem {
        id: format!("{}:{}", scope.as_str(), label),
        name: label,
        command,
        scope,
        enabled: !disabled,
        registry_path: path.to_owned(),
        requires_elevation: scope == StartupScope::System || scope == StartupScope::Hklm,
    })
}
