use crate::domain::entities::system::OsFamily;

/// Immutable Windows anti-BSOD system process guard.
const WINDOWS_PROTECTED_PROCESSES: &[&str] = &[
    "system",
    "system idle process",
    "idle",
    "registry",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "winlogon.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "ntoskrnl.exe",
    "sentinel-taskmgr.exe",
];

/// Immutable Linux critical init, kernel, D-Bus, SSH, and VPN process guard.
const LINUX_PROTECTED_PROCESSES: &[&str] = &[
    "systemd",
    "init",
    "kthreadd",
    "systemd-journald",
    "systemd-udevd",
    "systemd-logind",
    "dbus-daemon",
    "dbus-broker",
    "sshd",
    "tailscaled",
    "networkmanager",
    "systemd-networkd",
    "systemd-resolved",
    "sentinel-taskmgr",
];

/// Immutable macOS critical kernel, WindowServer, security, SSH, and VPN process guard.
const MACOS_PROTECTED_PROCESSES: &[&str] = &[
    "kernel_task",
    "launchd",
    "windowserver",
    "loginwindow",
    "opendirectoryd",
    "configd",
    "diskarbitrationd",
    "securityd",
    "syslogd",
    "sshd",
    "tailscaled",
    "sentinel-taskmgr",
];

/// Immutable Windows core service whitelist protecting vital OS, network, and remote access services.
const WINDOWS_PROTECTED_SERVICES: &[&str] = &[
    "rpcss",
    "dcomlaunch",
    "rpceptmapper",
    "lsm",
    "samss",
    "eventlog",
    "bfe",
    "mpssvc",
    "dhcp",
    "dnscache",
    "nsi",
    "netprofm",
    "nlasvc",
    "plugplay",
    "power",
    "profsvc",
    "cryptsvc",
    "brokerinfrastructure",
    "systemeventsbroker",
    "coremessagingregistrar",
    "windefend",
    "securityhealthservice",
    "tailscale",
    "winmgmt",
    "lanmanserver",
    "lanmanworkstation",
    "wlansvc",
];

/// Immutable Linux systemd critical unit whitelist.
const LINUX_PROTECTED_SERVICES: &[&str] = &[
    "systemd-journald",
    "systemd-udevd",
    "systemd-logind",
    "systemd-networkd",
    "systemd-resolved",
    "dbus",
    "dbus-broker",
    "ssh",
    "sshd",
    "tailscaled",
    "networkmanager",
    "networking",
    "firewalld",
    "ufw",
];

/// Immutable macOS launchd critical daemon whitelist.
const MACOS_PROTECTED_SERVICES: &[&str] = &[
    "com.apple.launchd",
    "com.apple.windowserver",
    "com.apple.loginwindow",
    "com.apple.opendirectoryd",
    "com.apple.securityd",
    "com.openssh.sshd",
    "io.tailscale.ipn.macsys",
    "com.tailscale.tailscaled",
];

fn normalize_basename(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(&trimmed)
        .to_owned()
}

pub fn is_hard_protected_process_for_os(
    os: OsFamily,
    process_name: &str,
    pid: u32,
    current_pid: u32,
) -> bool {
    if pid == 0 || pid == current_pid {
        return true;
    }

    match os {
        OsFamily::Windows if pid == 4 => return true,
        OsFamily::Linux if pid == 1 || pid == 2 => return true,
        OsFamily::Macos if pid == 1 => return true,
        _ => {}
    }

    let basename = normalize_basename(process_name);
    if basename.is_empty() {
        return false;
    }

    let table = match os {
        OsFamily::Windows => WINDOWS_PROTECTED_PROCESSES,
        OsFamily::Linux => LINUX_PROTECTED_PROCESSES,
        OsFamily::Macos => MACOS_PROTECTED_PROCESSES,
    };
    table.contains(&basename.as_str())
}

pub fn is_hard_protected_process(process_name: &str, pid: u32, current_pid: u32) -> bool {
    is_hard_protected_process_for_os(OsFamily::default(), process_name, pid, current_pid)
}

pub fn hard_protected_process_names_for_os(os: OsFamily) -> Vec<&'static str> {
    match os {
        OsFamily::Windows => WINDOWS_PROTECTED_PROCESSES.to_vec(),
        OsFamily::Linux => LINUX_PROTECTED_PROCESSES.to_vec(),
        OsFamily::Macos => MACOS_PROTECTED_PROCESSES.to_vec(),
    }
}

pub fn hard_protected_process_names() -> Vec<&'static str> {
    hard_protected_process_names_for_os(OsFamily::default())
}

pub fn is_hard_protected_service_for_os(os: OsFamily, service_name: &str) -> bool {
    let normalized = service_name
        .trim()
        .to_ascii_lowercase()
        .trim_end_matches(".service")
        .to_owned();
    if normalized.is_empty() {
        return false;
    }
    let table = match os {
        OsFamily::Windows => WINDOWS_PROTECTED_SERVICES,
        OsFamily::Linux => LINUX_PROTECTED_SERVICES,
        OsFamily::Macos => MACOS_PROTECTED_SERVICES,
    };
    table.contains(&normalized.as_str())
}

pub fn is_hard_protected_service(service_name: &str) -> bool {
    is_hard_protected_service_for_os(OsFamily::default(), service_name)
}
