use chrono::Utc;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use sysinfo::{
    CpuRefreshKind, DiskKind, Disks, MemoryRefreshKind, Networks, ProcessRefreshKind,
    ProcessesToUpdate, RefreshKind, System, UpdateKind, Users,
};
use tokio::sync::watch;

use crate::domain::entities::telemetry::{
    CpuTelemetry, DiskTelemetry, GpuTelemetry, MemoryTelemetry, NetworkAdapterKind,
    NetworkHistorySample, NetworkTelemetry, PerfHistoryPoint, ProcessCategory, ProcessItem,
    ProcessRuntimeStatus, TelemetryFrame, TelemetrySnapshotPayload,
};
use crate::domain::policies::hard_whitelist::is_hard_protected_process;
use crate::infrastructure::system::network_probe::{
    classify_adapter_kind, find_adapter_meta, probe_os_network_adapters,
    should_include_network_adapter,
};
use crate::infrastructure::system::win32_perf::{
    collect_win32_memory_perf, read_primary_gpu_name, visible_pids_or_empty, Win32PdhSampler,
};

const HISTORY_CAPACITY: usize = 60;

#[derive(Clone)]
pub struct TelemetryHub {
    latest_tx: watch::Sender<Arc<TelemetryFrame>>,
    history: Arc<RwLock<VecDeque<PerfHistoryPoint>>>,
    active_ws_clients: Arc<AtomicUsize>,
    requested_fast_clients: Arc<AtomicUsize>,
    watchdog_active: Arc<AtomicBool>,
}

pub struct ClientGuard {
    active_ws_clients: Arc<AtomicUsize>,
    requested_fast_clients: Arc<AtomicUsize>,
    is_fast: bool,
}

impl ClientGuard {
    pub fn set_fast(&mut self, fast: bool) {
        if self.is_fast == fast {
            return;
        }
        if fast {
            self.requested_fast_clients.fetch_add(1, Ordering::Relaxed);
        } else {
            self.requested_fast_clients.fetch_sub(1, Ordering::Relaxed);
        }
        self.is_fast = fast;
    }
}

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.active_ws_clients.fetch_sub(1, Ordering::Relaxed);
        if self.is_fast {
            self.requested_fast_clients.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

struct CollectorState {
    sys: System,
    disks: Disks,
    networks: Networks,
    users: Users,
    pdh: Option<Win32PdhSampler>,
    gpu_name: String,
    base_frequency_mhz: u64,
    current_pid: u32,
    prev_disk_io: HashMap<String, (u64, u64)>,
    last_tick: Instant,
    tick_count: u64,
}

impl CollectorState {
    fn new() -> Self {
        let mut sys = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::everything())
                .with_memory(MemoryRefreshKind::everything())
                .with_processes(
                    ProcessRefreshKind::nothing()
                        .with_cpu()
                        .with_memory()
                        .with_disk_usage()
                        .with_exe(UpdateKind::OnlyIfNotSet)
                        .with_user(UpdateKind::OnlyIfNotSet),
                ),
        );
        let disks = Disks::new_with_refreshed_list();
        let networks = Networks::new_with_refreshed_list();
        let users = Users::new_with_refreshed_list();
        let pdh = Win32PdhSampler::new();
        let gpu_name = read_primary_gpu_name();

        sys.refresh_cpu_usage();
        let base_frequency_mhz = sys.cpus().first().map(|c| c.frequency()).unwrap_or(0);

        let mut prev_disk_io = HashMap::new();
        for d in disks.list() {
            let usage = d.usage();
            prev_disk_io.insert(
                d.mount_point().to_string_lossy().into_owned(),
                (usage.read_bytes, usage.written_bytes),
            );
        }

        Self {
            sys,
            disks,
            networks,
            users,
            pdh,
            gpu_name,
            base_frequency_mhz,
            current_pid: std::process::id(),
            prev_disk_io,
            last_tick: Instant::now(),
            tick_count: 0,
        }
    }

    fn collect_frame(&mut self) -> TelemetryFrame {
        let now = Instant::now();
        let elapsed_secs = now.duration_since(self.last_tick).as_secs_f64().max(0.15);
        self.last_tick = now;
        self.tick_count = self.tick_count.wrapping_add(1);

        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_disk_usage()
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_user(UpdateKind::OnlyIfNotSet),
        );
        self.disks.refresh(false);
        self.networks.refresh(self.tick_count % 3 == 0);

        let win32_mem = collect_win32_memory_perf();
        let visible_pids = visible_pids_or_empty();
        let pdh_sample = self.pdh.as_mut().map(|p| p.sample()).unwrap_or_default();

        let logical_processors = self.sys.cpus().len().max(1);
        let physical_cores = self.sys.physical_core_count().unwrap_or(logical_processors);
        let brand = self
            .sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_owned())
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| "System Processor".into());

        let total_usage_pct = self.sys.global_cpu_usage().clamp(0.0, 100.0);
        let per_core_usage_pct: Vec<f32> = self
            .sys
            .cpus()
            .iter()
            .map(|c| c.cpu_usage().clamp(0.0, 100.0))
            .collect();
        let frequency_mhz = self.sys.cpus().first().map(|c| c.frequency()).unwrap_or(0);
        if self.base_frequency_mhz == 0 && frequency_mhz > 0 {
            self.base_frequency_mhz = frequency_mhz;
        }

        let total_mem = self.sys.total_memory();
        let used_mem = self.sys.used_memory();
        let available_mem = self
            .sys
            .available_memory()
            .max(total_mem.saturating_sub(used_mem));
        let mem_pct = if total_mem > 0 {
            ((used_mem as f64 / total_mem as f64) * 100.0) as f32
        } else {
            0.0
        };

        let mut disks_out = Vec::new();
        for d in self.disks.list() {
            let mount = d.mount_point().to_string_lossy().into_owned();
            let usage = d.usage();
            let (prev_r, prev_w) = self
                .prev_disk_io
                .get(&mount)
                .copied()
                .unwrap_or((usage.read_bytes, usage.written_bytes));
            let delta_r = usage.read_bytes.saturating_sub(prev_r);
            let delta_w = usage.written_bytes.saturating_sub(prev_w);
            self.prev_disk_io
                .insert(mount.clone(), (usage.read_bytes, usage.written_bytes));

            let kind = match d.kind() {
                DiskKind::SSD => "SSD",
                DiskKind::HDD => "HDD",
                DiskKind::Unknown(_) => "Storage",
            };

            disks_out.push(DiskTelemetry {
                name: {
                    let n = d.name().to_string_lossy().trim().to_owned();
                    if n.is_empty() {
                        mount.clone()
                    } else {
                        n
                    }
                },
                mount_point: mount,
                file_system: d.file_system().to_string_lossy().into_owned(),
                disk_kind: kind.to_owned(),
                total_bytes: d.total_space(),
                available_bytes: d.available_space(),
                read_bytes_per_sec: (delta_r as f64 / elapsed_secs) as u64,
                write_bytes_per_sec: (delta_w as f64 / elapsed_secs) as u64,
                active_time_pct: pdh_sample.disk_active_pct,
            });
        }

        let os_adapters = probe_os_network_adapters();
        let mut networks_out = Vec::new();
        for (name, data) in &self.networks {
            let mut ipv4: Option<String> = None;
            let mut ipv6: Option<String> = None;
            for ip_net in data.ip_networks() {
                match ip_net.addr {
                    IpAddr::V4(v4) if !v4.is_loopback() && ipv4.is_none() => {
                        ipv4 = Some(v4.to_string());
                    }
                    IpAddr::V6(v6) if !v6.is_loopback() && ipv6.is_none() => {
                        ipv6 = Some(v6.to_string());
                    }
                    _ => {}
                }
            }
            let os_meta = find_adapter_meta(&os_adapters, name);
            let rx_bps = (data.received() as f64 / elapsed_secs) as u64;
            let tx_bps = (data.transmitted() as f64 / elapsed_secs) as u64;

            if !should_include_network_adapter(name, ipv4.as_deref(), rx_bps, tx_bps, os_meta) {
                continue;
            }

            let lower_name = name.to_ascii_lowercase();
            let is_tailscale = lower_name.contains("tailscale")
                || ipv4.as_deref().is_some_and(|ip| ip.starts_with("100."));
            let adapter_kind = os_meta
                .map(|m| m.kind)
                .unwrap_or_else(|| classify_adapter_kind(name, None, None, is_tailscale));
            let description = os_meta.and_then(|m| m.description.clone());
            let link_speed_bps = os_meta.and_then(|m| m.link_speed_bps);

            networks_out.push(NetworkTelemetry {
                name: name.clone(),
                rx_bytes_per_sec: rx_bps,
                tx_bytes_per_sec: tx_bps,
                total_rx_bytes: data.total_received(),
                total_tx_bytes: data.total_transmitted(),
                ipv4,
                ipv6,
                is_tailscale,
                adapter_kind,
                description,
                link_speed_bps,
                is_connected: os_meta.map(|m| m.is_up).unwrap_or(true),
            });
        }
        networks_out.sort_by(|a, b| {
            let priority = |k: NetworkAdapterKind| -> u8 {
                match k {
                    NetworkAdapterKind::Wifi | NetworkAdapterKind::Ethernet => 0,
                    NetworkAdapterKind::Vpn => 1,
                    NetworkAdapterKind::Bluetooth => 2,
                    NetworkAdapterKind::Other => 3,
                }
            };
            priority(a.adapter_kind)
                .cmp(&priority(b.adapter_kind))
                .then_with(|| a.name.cmp(&b.name))
        });

        let mut processes_out = Vec::with_capacity(self.sys.processes().len());
        for (pid_raw, proc_info) in self.sys.processes() {
            let pid = pid_raw.as_u32();
            let name = proc_info.name().to_string_lossy().into_owned();
            let exe_path = proc_info
                .exe()
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty());
            let is_protected = is_hard_protected_process(&name, pid, self.current_pid);
            let category =
                classify_process(pid, &name, exe_path.as_deref(), is_protected, &visible_pids);

            let disk = proc_info.disk_usage();
            let cpu_pct = (proc_info.cpu_usage() / logical_processors as f32).clamp(0.0, 100.0);
            let user = proc_info
                .user_id()
                .and_then(|uid| self.users.get_user_by_id(uid))
                .map(|u| u.name().to_owned());

            processes_out.push(ProcessItem {
                pid,
                parent_pid: proc_info.parent().map(|p| p.as_u32()),
                name,
                category,
                status: ProcessRuntimeStatus::Running,
                cpu_pct,
                memory_bytes: proc_info.memory(),
                disk_read_bps: (disk.read_bytes as f64 / elapsed_secs) as u64,
                disk_write_bps: (disk.written_bytes as f64 / elapsed_secs) as u64,
                exe_path,
                user,
                is_protected,
            });
        }

        processes_out.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
                .then_with(|| a.pid.cmp(&b.pid))
        });

        let process_count = if win32_mem.process_count > 0 {
            win32_mem.process_count as usize
        } else {
            processes_out.len()
        };

        TelemetryFrame {
            pc_id: "local".to_owned(),
            timestamp_ms: Utc::now().timestamp_millis(),
            cpu: CpuTelemetry {
                brand,
                total_usage_pct,
                per_core_usage_pct,
                frequency_mhz,
                base_frequency_mhz: self.base_frequency_mhz.max(frequency_mhz),
                physical_cores,
                logical_processors,
                process_count,
                thread_count: win32_mem.thread_count,
                handle_count: win32_mem.handle_count,
                uptime_seconds: System::uptime(),
            },
            memory: MemoryTelemetry {
                total_bytes: total_mem,
                used_bytes: used_mem,
                available_bytes: available_mem,
                usage_pct: mem_pct.clamp(0.0, 100.0),
                committed_bytes: win32_mem.committed_bytes,
                commit_limit_bytes: win32_mem.commit_limit_bytes,
                cached_bytes: win32_mem.cached_bytes,
                paged_pool_bytes: win32_mem.paged_pool_bytes,
                non_paged_pool_bytes: win32_mem.non_paged_pool_bytes,
            },
            disks: disks_out,
            networks: networks_out,
            gpu: GpuTelemetry {
                name: self.gpu_name.clone(),
                utilization_pct: pdh_sample.gpu_utilization_pct,
                dedicated_used_bytes: pdh_sample.gpu_dedicated_bytes,
                shared_used_bytes: pdh_sample.gpu_shared_bytes,
                available: pdh_sample.gpu_available,
            },
            processes: processes_out,
        }
    }
}

fn classify_process(
    pid: u32,
    name: &str,
    exe_path: Option<&str>,
    is_protected: bool,
    visible_pids: &HashSet<u32>,
) -> ProcessCategory {
    if is_protected {
        return ProcessCategory::Windows;
    }

    if visible_pids.contains(&pid) {
        return ProcessCategory::App;
    }

    let lower_name = name.to_ascii_lowercase();
    const WINDOWS_PROCESS_NAMES: &[&str] = &[
        "svchost.exe",
        "conhost.exe",
        "taskhostw.exe",
        "sihost.exe",
        "ctfmon.exe",
        "spoolsv.exe",
        "audiodg.exe",
        "runtimebroker.exe",
        "searchindexer.exe",
        "searchhost.exe",
        "startmenuexperiencehost.exe",
        "shellexperiencehost.exe",
        "smartscreen.exe",
        "securityhealthservice.exe",
        "securityhealthsystray.exe",
        "wudfhost.exe",
        "dllhost.exe",
        "trustedinstaller.exe",
        "tiworker.exe",
        "dasHost.exe",
        "dashost.exe",
        "wlanext.exe",
    ];

    if WINDOWS_PROCESS_NAMES.contains(&lower_name.as_str()) {
        return ProcessCategory::Windows;
    }

    if let Some(path) = exe_path {
        let lower_path = path.to_ascii_lowercase();
        if lower_path.contains(".app/contents/macos/") {
            return ProcessCategory::App;
        }
        if lower_path.contains("\\windows\\system32\\")
            || lower_path.contains("\\windows\\syswow64\\")
            || lower_path.starts_with("/sbin/")
            || lower_path.starts_with("/usr/sbin/")
            || lower_path.starts_with("/usr/lib/systemd/")
            || lower_path.starts_with("/system/library/")
        {
            return ProcessCategory::Windows;
        }
    }

    ProcessCategory::Background
}

fn frame_to_history_point(frame: &TelemetryFrame) -> PerfHistoryPoint {
    let disk_active_pct = frame
        .disks
        .iter()
        .map(|d| d.active_time_pct)
        .fold(0.0_f32, f32::max);
    let disk_read_bps = frame.disks.iter().map(|d| d.read_bytes_per_sec).sum();
    let disk_write_bps = frame.disks.iter().map(|d| d.write_bytes_per_sec).sum();
    let mut net_rx_bps = 0u64;
    let mut net_tx_bps = 0u64;
    let mut per_network = HashMap::with_capacity(frame.networks.len());
    for net in &frame.networks {
        net_rx_bps = net_rx_bps.saturating_add(net.rx_bytes_per_sec);
        net_tx_bps = net_tx_bps.saturating_add(net.tx_bytes_per_sec);
        per_network.insert(
            net.name.clone(),
            NetworkHistorySample {
                rx_bps: net.rx_bytes_per_sec,
                tx_bps: net.tx_bytes_per_sec,
            },
        );
    }

    PerfHistoryPoint {
        timestamp_ms: frame.timestamp_ms,
        cpu_total: frame.cpu.total_usage_pct,
        per_core: frame.cpu.per_core_usage_pct.clone(),
        memory_pct: frame.memory.usage_pct,
        disk_active_pct,
        disk_read_bps,
        disk_write_bps,
        net_rx_bps,
        net_tx_bps,
        gpu_pct: frame.gpu.utilization_pct,
        per_network,
    }
}

impl TelemetryHub {
    pub fn start(shutdown: Arc<AtomicBool>) -> Self {
        let mut collector = CollectorState::new();
        std::thread::sleep(Duration::from_millis(160));
        let initial_frame = Arc::new(collector.collect_frame());
        let initial_point = frame_to_history_point(&initial_frame);

        let (latest_tx, _) = watch::channel(initial_frame);
        let mut init_history = VecDeque::with_capacity(HISTORY_CAPACITY);
        init_history.push_back(initial_point);
        let history = Arc::new(RwLock::new(init_history));

        let active_ws_clients = Arc::new(AtomicUsize::new(0));
        let requested_fast_clients = Arc::new(AtomicUsize::new(0));
        let watchdog_active = Arc::new(AtomicBool::new(false));

        let tx_clone = latest_tx.clone();
        let history_clone = Arc::clone(&history);
        let clients_clone = Arc::clone(&active_ws_clients);
        let fast_clone = Arc::clone(&requested_fast_clients);
        let watchdog_clone = Arc::clone(&watchdog_active);

        let _ = std::thread::Builder::new()
            .name("sentinel-telemetry".into())
            .spawn(move || {
                while !shutdown.load(Ordering::Acquire) {
                    let sleep_ms = if fast_clone.load(Ordering::Relaxed) > 0 {
                        500
                    } else if clients_clone.load(Ordering::Relaxed) > 0
                        || watchdog_clone.load(Ordering::Relaxed)
                    {
                        1000
                    } else {
                        3000
                    };
                    std::thread::sleep(Duration::from_millis(sleep_ms));

                    if shutdown.load(Ordering::Acquire) {
                        break;
                    }

                    let frame = Arc::new(collector.collect_frame());
                    let point = frame_to_history_point(&frame);

                    if let Ok(mut guard) = history_clone.write() {
                        if guard.len() >= HISTORY_CAPACITY {
                            guard.pop_front();
                        }
                        guard.push_back(point);
                    }

                    let _ = tx_clone.send(frame);
                }
            });

        Self {
            latest_tx,
            history,
            active_ws_clients,
            requested_fast_clients,
            watchdog_active,
        }
    }

    pub fn set_watchdog_active(&self, active: bool) {
        self.watchdog_active.store(active, Ordering::Release);
    }

    pub fn latest_snapshot(&self) -> TelemetrySnapshotPayload {
        let snapshot = (*self.latest_tx.borrow()).as_ref().clone();
        let history = self
            .history
            .read()
            .map(|h| h.iter().cloned().collect())
            .unwrap_or_default();
        TelemetrySnapshotPayload { snapshot, history }
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<TelemetryFrame>> {
        self.latest_tx.subscribe()
    }

    pub fn register_client(&self, fast: bool) -> ClientGuard {
        self.active_ws_clients.fetch_add(1, Ordering::Relaxed);
        if fast {
            self.requested_fast_clients.fetch_add(1, Ordering::Relaxed);
        }
        ClientGuard {
            active_ws_clients: Arc::clone(&self.active_ws_clients),
            requested_fast_clients: Arc::clone(&self.requested_fast_clients),
            is_fast: fast,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::telemetry::NetworkAdapterKind;

    #[test]
    fn frame_to_history_point_tracks_per_adapter_series_without_mixing_wifi_and_bluetooth() {
        let frame = TelemetryFrame {
            pc_id: "local".into(),
            timestamp_ms: 1_700_000_000_000,
            cpu: CpuTelemetry {
                brand: "CPU".into(),
                total_usage_pct: 10.0,
                per_core_usage_pct: vec![10.0],
                frequency_mhz: 3000,
                base_frequency_mhz: 3000,
                physical_cores: 1,
                logical_processors: 1,
                process_count: 10,
                thread_count: 20,
                handle_count: 30,
                uptime_seconds: 60,
            },
            memory: MemoryTelemetry {
                total_bytes: 1000,
                used_bytes: 500,
                available_bytes: 500,
                usage_pct: 50.0,
                committed_bytes: 500,
                commit_limit_bytes: 1000,
                cached_bytes: 100,
                paged_pool_bytes: 50,
                non_paged_pool_bytes: 50,
            },
            disks: vec![],
            networks: vec![
                NetworkTelemetry {
                    name: "Wi-Fi 3".into(),
                    rx_bytes_per_sec: 2_500_000,
                    tx_bytes_per_sec: 120_000,
                    total_rx_bytes: 10_000_000,
                    total_tx_bytes: 500_000,
                    ipv4: Some("192.168.1.50".into()),
                    ipv6: None,
                    is_tailscale: false,
                    adapter_kind: NetworkAdapterKind::Wifi,
                    description: Some("TP-Link Wireless USB Adapter".into()),
                    link_speed_bps: Some(72_200_000),
                    is_connected: true,
                },
                NetworkTelemetry {
                    name: "Bluetooth Network Connection".into(),
                    rx_bytes_per_sec: 0,
                    tx_bytes_per_sec: 0,
                    total_rx_bytes: 1024,
                    total_tx_bytes: 512,
                    ipv4: Some("192.168.44.5".into()),
                    ipv6: None,
                    is_tailscale: false,
                    adapter_kind: NetworkAdapterKind::Bluetooth,
                    description: Some("Bluetooth Device (Personal Area Network)".into()),
                    link_speed_bps: Some(3_000_000),
                    is_connected: true,
                },
            ],
            gpu: GpuTelemetry {
                name: "GPU".into(),
                utilization_pct: 0.0,
                dedicated_used_bytes: 0,
                shared_used_bytes: 0,
                available: false,
            },
            processes: vec![],
        };

        let pt = frame_to_history_point(&frame);
        assert_eq!(pt.net_rx_bps, 2_500_000);
        assert_eq!(
            pt.per_network.get("Wi-Fi 3").copied(),
            Some(NetworkHistorySample {
                rx_bps: 2_500_000,
                tx_bps: 120_000
            })
        );
        assert_eq!(
            pt.per_network.get("Bluetooth Network Connection").copied(),
            Some(NetworkHistorySample {
                rx_bps: 0,
                tx_bps: 0
            })
        );
    }
}
