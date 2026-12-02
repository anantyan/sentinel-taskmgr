use crate::domain::entities::telemetry::NetworkAdapterKind;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsAdapterMeta {
    pub is_up: bool,
    pub kind: NetworkAdapterKind,
    pub description: Option<String>,
    pub link_speed_bps: Option<u64>,
}

pub fn classify_adapter_kind(
    name: &str,
    description: Option<&str>,
    if_type: Option<u32>,
    is_tailscale: bool,
) -> NetworkAdapterKind {
    if is_tailscale {
        return NetworkAdapterKind::Vpn;
    }

    let combined = format!(
        "{} {}",
        name.to_ascii_lowercase(),
        description.unwrap_or_default().to_ascii_lowercase()
    );

    if combined.contains("tailscale")
        || combined.contains("wireguard")
        || combined.contains("zerotier")
        || combined.contains("vpn")
        || combined.contains("utun")
        || combined.contains("wintun")
        || combined.contains("tap-")
        || combined.contains("wg0")
    {
        return NetworkAdapterKind::Vpn;
    }

    if combined.contains("bluetooth")
        || combined.contains("bnep")
        || combined.contains("personal area network")
    {
        return NetworkAdapterKind::Bluetooth;
    }

    if if_type == Some(71)
        || combined.contains("wi-fi")
        || combined.contains("wifi")
        || combined.contains("wlan")
        || combined.contains("wireless")
        || combined.contains("802.11")
    {
        return NetworkAdapterKind::Wifi;
    }

    if if_type == Some(6)
        || combined.contains("ethernet")
        || combined.contains("realtek pcie")
        || combined.contains("intel(r) ethernet")
        || name.to_ascii_lowercase().starts_with("eth")
        || name.to_ascii_lowercase().starts_with("enp")
        || name.to_ascii_lowercase().starts_with("eno")
    {
        return NetworkAdapterKind::Ethernet;
    }

    NetworkAdapterKind::Other
}

pub fn should_include_network_adapter(
    name: &str,
    ipv4: Option<&str>,
    rx_bps: u64,
    tx_bps: u64,
    os_meta: Option<&OsAdapterMeta>,
) -> bool {
    let lower = name.to_ascii_lowercase();
    let is_loopback = lower == "lo" || lower == "lo0" || lower.contains("loopback");
    if is_loopback && ipv4.is_none() {
        return false;
    }

    if let Some(meta) = os_meta {
        // Strictly hide disabled, disconnected, or turned-off adapters (matching Task Manager).
        return meta.is_up;
    }

    if lower.contains("bluetooth") && ipv4.is_none() && rx_bps == 0 && tx_bps == 0 {
        return false;
    }

    ipv4.is_some() || rx_bps > 0 || tx_bps > 0
}

pub fn find_adapter_meta<'a>(
    map: &'a HashMap<String, OsAdapterMeta>,
    name: &str,
) -> Option<&'a OsAdapterMeta> {
    if let Some(exact) = map.get(name) {
        return Some(exact);
    }
    let target = name.to_ascii_lowercase();
    map.iter()
        .find(|(k, _)| k.to_ascii_lowercase() == target)
        .map(|(_, v)| v)
}

#[cfg(windows)]
mod platform {
    use super::{classify_adapter_kind, OsAdapterMeta};
    use std::collections::HashMap;
    use std::ptr;
    use windows_sys::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;

    unsafe fn pwstr_to_string(ptr: *const u16) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 && len < 512 {
            len += 1;
        }
        if len == 0 {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let text = String::from_utf16_lossy(slice).trim().to_owned();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    pub fn probe_os_network_adapters() -> HashMap<String, OsAdapterMeta> {
        let mut map = HashMap::new();
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut buf_len: u32 = 32 * 1024;
        let mut buf = vec![0u8; buf_len as usize];

        let mut attempts = 0;
        let rc = loop {
            attempts += 1;
            let status = unsafe {
                GetAdaptersAddresses(
                    AF_UNSPEC as u32,
                    flags,
                    ptr::null_mut(),
                    buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                    &mut buf_len,
                )
            };
            if status == ERROR_BUFFER_OVERFLOW && attempts < 4 && buf_len > 0 {
                buf.resize(buf_len as usize, 0);
                continue;
            }
            break status;
        };

        if rc != 0 {
            return map;
        }

        let mut curr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !curr.is_null() {
            unsafe {
                let adapter = &*curr;
                if let Some(friendly_name) = pwstr_to_string(adapter.FriendlyName) {
                    let description = pwstr_to_string(adapter.Description);
                    let is_up = adapter.OperStatus == IfOperStatusUp;
                    let is_tailscale = friendly_name.to_ascii_lowercase().contains("tailscale")
                        || description
                            .as_deref()
                            .is_some_and(|d| d.to_ascii_lowercase().contains("tailscale"));
                    let kind = classify_adapter_kind(
                        &friendly_name,
                        description.as_deref(),
                        Some(adapter.IfType),
                        is_tailscale,
                    );
                    let raw_speed = adapter.ReceiveLinkSpeed.max(adapter.TransmitLinkSpeed);
                    let link_speed_bps = if raw_speed > 0 && raw_speed < u64::MAX {
                        Some(raw_speed)
                    } else {
                        None
                    };
                    map.insert(
                        friendly_name,
                        OsAdapterMeta {
                            is_up,
                            kind,
                            description,
                            link_speed_bps,
                        },
                    );
                }
                curr = adapter.Next;
            }
        }

        map
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{classify_adapter_kind, OsAdapterMeta};
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;

    pub fn probe_os_network_adapters() -> HashMap<String, OsAdapterMeta> {
        let mut map = HashMap::new();
        let Ok(entries) = fs::read_dir("/sys/class/net") else {
            return map;
        };

        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let base = entry.path();
            let operstate = fs::read_to_string(base.join("operstate"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            let carrier_up = fs::read_to_string(base.join("carrier"))
                .map(|s| s.trim() == "1")
                .unwrap_or(false);
            let is_up = operstate == "up" || (operstate == "unknown" && carrier_up);

            let is_wireless = Path::new(&base).join("wireless").exists();
            let speed_mbps = fs::read_to_string(base.join("speed"))
                .ok()
                .and_then(|s| s.trim().parse::<i64>().ok())
                .filter(|&mbps| mbps > 0);
            let link_speed_bps = speed_mbps.map(|m| (m as u64).saturating_mul(1_000_000));

            let is_tailscale = name.to_ascii_lowercase().contains("tailscale");
            let kind = classify_adapter_kind(
                &name,
                None,
                if is_wireless { Some(71) } else { None },
                is_tailscale,
            );

            map.insert(
                name,
                OsAdapterMeta {
                    is_up,
                    kind,
                    description: None,
                    link_speed_bps,
                },
            );
        }

        map
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{classify_adapter_kind, OsAdapterMeta};
    use std::collections::HashMap;
    use std::ffi::CStr;
    use std::ptr;

    pub fn probe_os_network_adapters() -> HashMap<String, OsAdapterMeta> {
        let mut map = HashMap::new();
        let mut ifap: *mut libc::ifaddrs = ptr::null_mut();
        if unsafe { libc::getifaddrs(&mut ifap) } != 0 || ifap.is_null() {
            return map;
        }

        let mut curr = ifap;
        while !curr.is_null() {
            unsafe {
                let ifa = &*curr;
                if !ifa.ifa_name.is_null() {
                    let name = CStr::from_ptr(ifa.ifa_name).to_string_lossy().into_owned();
                    let flags = ifa.ifa_flags as i32;
                    let is_loopback = (flags & libc::IFF_LOOPBACK) != 0;
                    let is_up = !is_loopback
                        && (flags & libc::IFF_UP) != 0
                        && (flags & libc::IFF_RUNNING) != 0;
                    let kind = classify_adapter_kind(&name, None, None, false);
                    map.entry(name).or_insert(OsAdapterMeta {
                        is_up,
                        kind,
                        description: None,
                        link_speed_bps: None,
                    });
                }
                curr = ifa.ifa_next;
            }
        }

        unsafe {
            libc::freeifaddrs(ifap);
        }
        map
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    use super::OsAdapterMeta;
    use std::collections::HashMap;

    pub fn probe_os_network_adapters() -> HashMap<String, OsAdapterMeta> {
        HashMap::new()
    }
}

pub use platform::probe_os_network_adapters;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_turned_off_and_disconnected_bluetooth_and_wifi_adapters() {
        let bt_off = OsAdapterMeta {
            is_up: false,
            kind: NetworkAdapterKind::Bluetooth,
            description: Some("Bluetooth Device (Personal Area Network) #2".into()),
            link_speed_bps: Some(3_000_000),
        };
        assert!(!should_include_network_adapter(
            "Bluetooth Network Connection 2",
            None,
            0,
            0,
            Some(&bt_off),
        ));

        let wifi_disabled = OsAdapterMeta {
            is_up: false,
            kind: NetworkAdapterKind::Wifi,
            description: Some("RZ616 Wi-Fi 6E 160MHz #2".into()),
            link_speed_bps: None,
        };
        assert!(!should_include_network_adapter(
            "Wi-Fi 2",
            None,
            0,
            0,
            Some(&wifi_disabled),
        ));

        // Fallback check when OS metadata is missing
        assert!(!should_include_network_adapter(
            "Bluetooth Network Connection",
            None,
            0,
            0,
            None,
        ));
    }

    #[test]
    fn classifies_active_bluetooth_wifi_ethernet_and_tailscale_distinctly() {
        let bt_on = OsAdapterMeta {
            is_up: true,
            kind: classify_adapter_kind(
                "Bluetooth Network Connection",
                Some("Bluetooth Device (Personal Area Network)"),
                Some(6),
                false,
            ),
            description: Some("Bluetooth Device (Personal Area Network)".into()),
            link_speed_bps: Some(3_000_000),
        };
        assert_eq!(bt_on.kind, NetworkAdapterKind::Bluetooth);
        assert!(should_include_network_adapter(
            "Bluetooth Network Connection",
            Some("192.168.44.10"),
            1024,
            512,
            Some(&bt_on),
        ));

        assert_eq!(
            classify_adapter_kind(
                "Wi-Fi 3",
                Some("TP-Link Wireless USB Adapter"),
                Some(71),
                false
            ),
            NetworkAdapterKind::Wifi
        );
        assert_eq!(
            classify_adapter_kind("Tailscale", Some("Tailscale Tunnel"), Some(53), true),
            NetworkAdapterKind::Vpn
        );
        assert_eq!(
            classify_adapter_kind(
                "Ethernet",
                Some("Realtek PCIe GbE Family Controller"),
                Some(6),
                false
            ),
            NetworkAdapterKind::Ethernet
        );
    }

    #[test]
    fn live_windows_os_probe_never_marks_disconnected_adapter_as_up() {
        let probed = probe_os_network_adapters();
        if let Some(bt2) = find_adapter_meta(&probed, "Bluetooth Network Connection 2") {
            if !bt2.is_up {
                assert!(!should_include_network_adapter(
                    "Bluetooth Network Connection 2",
                    None,
                    0,
                    0,
                    Some(bt2)
                ));
            }
        }
    }
}
