use std::collections::HashSet;

#[derive(Debug, Clone, Default)]
pub struct Win32MemoryPerf {
    pub committed_bytes: u64,
    pub commit_limit_bytes: u64,
    pub cached_bytes: u64,
    pub paged_pool_bytes: u64,
    pub non_paged_pool_bytes: u64,
    pub handle_count: u32,
    pub thread_count: u32,
    pub process_count: u32,
}

#[derive(Debug, Clone, Default)]
pub struct PdhSample {
    pub disk_active_pct: f32,
    pub gpu_utilization_pct: f32,
    pub gpu_dedicated_bytes: u64,
    pub gpu_shared_bytes: u64,
    pub gpu_available: bool,
}

#[cfg(windows)]
mod platform {
    use super::{PdhSample, Win32MemoryPerf};
    use crate::domain::entities::telemetry::{TerminateProcessResult, TrimMemoryResult};
    use crate::domain::errors::DomainError;
    use crate::domain::policies::hard_whitelist::is_hard_protected_process;
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use sysinfo::{MemoryRefreshKind, RefreshKind, System};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT_COUNTERVALUE,
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        GetPerformanceInfo, K32EmptyWorkingSet, PERFORMANCE_INFORMATION,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
        PROCESS_TERMINATE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    };

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn utf16_z_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    pub fn collect_win32_memory_perf() -> Win32MemoryPerf {
        unsafe {
            let mut info: PERFORMANCE_INFORMATION = zeroed();
            info.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
            if GetPerformanceInfo(&mut info, info.cb) == 0 {
                return Win32MemoryPerf::default();
            }
            let page_size = info.PageSize as u64;
            Win32MemoryPerf {
                committed_bytes: (info.CommitTotal as u64).saturating_mul(page_size),
                commit_limit_bytes: (info.CommitLimit as u64).saturating_mul(page_size),
                cached_bytes: (info.SystemCache as u64).saturating_mul(page_size),
                paged_pool_bytes: (info.KernelPaged as u64).saturating_mul(page_size),
                non_paged_pool_bytes: (info.KernelNonpaged as u64).saturating_mul(page_size),
                handle_count: info.HandleCount,
                thread_count: info.ThreadCount,
                process_count: info.ProcessCount,
            }
        }
    }

    unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 && lparam != 0 {
                let set = &mut *(lparam as *mut HashSet<u32>);
                set.insert(pid);
            }
        }
        1
    }

    pub fn collect_visible_window_pids() -> HashSet<u32> {
        let mut pids = HashSet::new();
        unsafe {
            let ptr = (&mut pids as *mut HashSet<u32>) as LPARAM;
            EnumWindows(Some(enum_window_proc), ptr);
        }
        pids
    }

    pub fn read_primary_gpu_name() -> String {
        let subkeys = [
            r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000",
            r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0001",
        ];
        for subkey in subkeys {
            if let Some(val) = read_registry_string(subkey, "DriverDesc") {
                if !val.trim().is_empty() {
                    return val;
                }
            }
        }
        "Integrated / System GPU".to_owned()
    }

    fn read_registry_string(subkey: &str, value_name: &str) -> Option<String> {
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            let wide_subkey = to_wide_null(subkey);
            let status = RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide_subkey.as_ptr(), 0, KEY_READ, &mut hkey);
            if status != 0 || hkey.is_null() {
                return None;
            }

            let wide_val = to_wide_null(value_name);
            let mut data_type: u32 = 0;
            let mut byte_len: u32 = 512;
            let mut buf = vec![0u8; byte_len as usize];
            let res = RegQueryValueExW(
                hkey,
                wide_val.as_ptr(),
                std::ptr::null_mut(),
                &mut data_type,
                buf.as_mut_ptr(),
                &mut byte_len,
            );
            RegCloseKey(hkey);

            if res != 0 || byte_len < 2 {
                return None;
            }
            let u16_slice = std::slice::from_raw_parts(
                buf.as_ptr() as *const u16,
                (byte_len as usize) / 2,
            );
            Some(utf16_z_to_string(u16_slice))
        }
    }

    pub struct Win32PdhSampler {
        query: isize,
        disk_counter: isize,
        gpu_util_counter: isize,
        gpu_ded_counter: isize,
        gpu_shared_counter: isize,
        primed: bool,
    }

    impl Win32PdhSampler {
        pub fn new() -> Option<Self> {
            unsafe {
                let mut query: isize = 0;
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                    return None;
                }

                let mut disk_counter: isize = 0;
                let mut gpu_util_counter: isize = 0;
                let mut gpu_ded_counter: isize = 0;
                let mut gpu_shared_counter: isize = 0;

                let disk_path = to_wide_null(r"\PhysicalDisk(_Total)\% Disk Time");
                if PdhAddEnglishCounterW(query, disk_path.as_ptr(), 0, &mut disk_counter) != 0 {
                    disk_counter = 0;
                }

                let gpu_util_path = to_wide_null(r"\GPU Engine(*)\Utilization Percentage");
                if PdhAddEnglishCounterW(query, gpu_util_path.as_ptr(), 0, &mut gpu_util_counter) != 0 {
                    gpu_util_counter = 0;
                }

                let gpu_ded_path = to_wide_null(r"\GPU Adapter Memory(*)\Dedicated Usage");
                if PdhAddEnglishCounterW(query, gpu_ded_path.as_ptr(), 0, &mut gpu_ded_counter) != 0 {
                    gpu_ded_counter = 0;
                }

                let gpu_shared_path = to_wide_null(r"\GPU Adapter Memory(*)\Shared Usage");
                if PdhAddEnglishCounterW(
                    query,
                    gpu_shared_path.as_ptr(),
                    0,
                    &mut gpu_shared_counter,
                ) != 0 {
                    gpu_shared_counter = 0;
                }

                let _ = PdhCollectQueryData(query);

                Some(Self {
                    query,
                    disk_counter,
                    gpu_util_counter,
                    gpu_ded_counter,
                    gpu_shared_counter,
                    primed: false,
                })
            }
        }

        pub fn sample(&mut self) -> PdhSample {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return PdhSample::default();
                }
                if !self.primed {
                    self.primed = true;
                    return PdhSample::default();
                }

                let disk_active_pct = if self.disk_counter != 0 {
                    read_single_double(self.disk_counter)
                        .map(|v| (v as f32).clamp(0.0, 100.0))
                        .unwrap_or(0.0)
                } else {
                    0.0
                };

                let gpu_util = if self.gpu_util_counter != 0 {
                    read_array_sum(self.gpu_util_counter)
                } else {
                    None
                };
                let gpu_ded = if self.gpu_ded_counter != 0 {
                    read_array_sum(self.gpu_ded_counter)
                } else {
                    None
                };
                let gpu_shared = if self.gpu_shared_counter != 0 {
                    read_array_sum(self.gpu_shared_counter)
                } else {
                    None
                };

                let gpu_available = gpu_util.is_some() || gpu_ded.is_some() || gpu_shared.is_some();

                PdhSample {
                    disk_active_pct,
                    gpu_utilization_pct: gpu_util.unwrap_or(0.0).clamp(0.0, 100.0) as f32,
                    gpu_dedicated_bytes: gpu_ded.unwrap_or(0.0).max(0.0) as u64,
                    gpu_shared_bytes: gpu_shared.unwrap_or(0.0).max(0.0) as u64,
                    gpu_available,
                }
            }
        }
    }

    impl Drop for Win32PdhSampler {
        fn drop(&mut self) {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }

    unsafe fn read_single_double(counter: isize) -> Option<f64> {
        let mut val: PDH_FMT_COUNTERVALUE = zeroed();
        let status =
            PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut val);
        if status == 0 {
            Some(val.Anonymous.doubleValue)
        } else {
            None
        }
    }

    unsafe fn read_array_sum(counter: isize) -> Option<f64> {
        let mut buffer_size: u32 = 0;
        let mut item_count: u32 = 0;
        let first = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buffer_size,
            &mut item_count,
            std::ptr::null_mut(),
        );
        if first as u32 != PDH_MORE_DATA || buffer_size == 0 {
            return None;
        }

        let mut raw = vec![0u8; buffer_size as usize];
        let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let second = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buffer_size,
            &mut item_count,
            items_ptr,
        );
        if second != 0 || item_count == 0 {
            return None;
        }

        let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
        let mut sum = 0.0_f64;
        for item in items {
            if item.FmtValue.CStatus == 0 {
                sum += item.FmtValue.Anonymous.doubleValue.max(0.0);
            }
        }
        Some(sum)
    }

    fn snapshot_process_map() -> Result<HashMap<u32, (u32, String)>, DomainError> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return Err(DomainError::Internal(
                    "Failed to create Win32 process snapshot".into(),
                ));
            }

            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut map = HashMap::new();

            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let name = utf16_z_to_string(&entry.szExeFile);
                    map.insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
            Ok(map)
        }
    }

    pub fn trim_all_working_sets(current_pid: u32) -> TrimMemoryResult {
        let mut sys = System::new_with_specifics(
            RefreshKind::nothing().with_memory(MemoryRefreshKind::everything()),
        );
        sys.refresh_memory();
        let before = sys.used_memory();

        let mut trimmed_processes = 0_usize;
        if let Ok(proc_map) = snapshot_process_map() {
            for (pid, (_ppid, name)) in proc_map {
                if is_hard_protected_process(&name, pid, current_pid) {
                    continue;
                }
                unsafe {
                    let handle = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
                        0,
                        pid,
                    );
                    if !handle.is_null() {
                        if K32EmptyWorkingSet(handle as *mut c_void) != 0 {
                            trimmed_processes += 1;
                        }
                        CloseHandle(handle);
                    }
                }
            }
        }

        sys.refresh_memory();
        let after = sys.used_memory();
        TrimMemoryResult {
            trimmed_processes,
            before_used_bytes: before,
            after_used_bytes: after,
            reclaimed_bytes: before.saturating_sub(after),
        }
    }

    pub fn terminate_process_with_signal(
        pid: u32,
        tree: bool,
        current_pid: u32,
        _signal: Option<&str>,
    ) -> Result<TerminateProcessResult, DomainError> {
        let proc_map = snapshot_process_map()?;
        let Some((_ppid, target_name)) = proc_map.get(&pid).cloned() else {
            return Err(DomainError::NotFound(format!("Process PID {pid} not found")));
        };

        if is_hard_protected_process(&target_name, pid, current_pid) {
            return Err(DomainError::ProtectedProcess(format!(
                "{target_name} (PID {pid}) dilindungi Anti-BSOD Hard Whitelist"
            )));
        }

        let mut ordered_targets = Vec::new();
        let mut skipped_protected_pids = Vec::new();

        if tree {
            let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
            for (&child_pid, &(parent_pid, _)) in &proc_map {
                children_by_parent
                    .entry(parent_pid)
                    .or_default()
                    .push(child_pid);
            }

            let mut bfs = VecDeque::from([pid]);
            let mut visited = HashSet::from([pid]);
            let mut subtree = Vec::new();

            while let Some(curr) = bfs.pop_front() {
                subtree.push(curr);
                if let Some(children) = children_by_parent.get(&curr) {
                    for &child in children {
                        if visited.insert(child) {
                            bfs.push_back(child);
                        }
                    }
                }
            }

            subtree.reverse();
            for p in subtree {
                let name = proc_map
                    .get(&p)
                    .map(|(_, n)| n.as_str())
                    .unwrap_or_default();
                if is_hard_protected_process(name, p, current_pid) {
                    skipped_protected_pids.push(p);
                } else {
                    ordered_targets.push(p);
                }
            }
        } else {
            ordered_targets.push(pid);
        }

        let mut terminated_pids = Vec::new();
        for target_pid in ordered_targets {
            unsafe {
                let handle: HANDLE = OpenProcess(PROCESS_TERMINATE, 0, target_pid);
                if handle.is_null() {
                    let err = GetLastError();
                    if target_pid == pid {
                        if err == ERROR_ACCESS_DENIED {
                            return Err(DomainError::Forbidden(
                                "Access denied — jalankan Sentinel Task Manager sebagai Administrator untuk menghentikan proses elevated".into(),
                            ));
                        }
                        return Err(DomainError::Internal(format!(
                            "OpenProcess gagal untuk PID {target_pid} (Win32 error {err})"
                        )));
                    }
                    continue;
                }

                let ok = TerminateProcess(handle, 1);
                let err = GetLastError();
                CloseHandle(handle);

                if ok != 0 {
                    terminated_pids.push(target_pid);
                } else if target_pid == pid {
                    if err == ERROR_ACCESS_DENIED {
                        return Err(DomainError::Forbidden(
                            "Access denied — proses membutuhkan hak akses Administrator".into(),
                        ));
                    }
                    return Err(DomainError::Internal(format!(
                        "TerminateProcess gagal untuk PID {target_pid} (Win32 error {err})"
                    )));
                }
            }
        }

        Ok(TerminateProcessResult {
            pid,
            process_name: target_name,
            tree,
            terminated_pids,
            skipped_protected_pids,
        })
    }
}

#[cfg(unix)]
mod platform {
    use super::{PdhSample, Win32MemoryPerf};
    use crate::domain::entities::telemetry::{TerminateProcessResult, TrimMemoryResult};
    use crate::domain::errors::DomainError;
    use crate::domain::policies::hard_whitelist::is_hard_protected_process;
    use crate::infrastructure::system::unix_parsers::{
        parse_linux_meminfo, parse_linux_nvidia_smi, parse_macos_vm_stat,
    };
    use std::collections::{HashMap, HashSet, VecDeque};
    use sysinfo::{MemoryRefreshKind, ProcessRefreshKind, RefreshKind, System};

    pub fn collect_win32_memory_perf() -> Win32MemoryPerf {
        #[cfg(target_os = "linux")]
        {
            if let Ok(raw) = std::fs::read_to_string("/proc/meminfo") {
                return parse_linux_meminfo(&raw);
            }
            Win32MemoryPerf::default()
        }
        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = std::process::Command::new("vm_stat").output() {
                if out.status.success() {
                    return parse_macos_vm_stat(&String::from_utf8_lossy(&out.stdout));
                }
            }
            Win32MemoryPerf::default()
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            Win32MemoryPerf::default()
        }
    }

    pub fn collect_visible_window_pids() -> HashSet<u32> {
        HashSet::new()
    }

    pub fn read_primary_gpu_name() -> String {
        #[cfg(target_os = "linux")]
        {
            if let Ok(out) = std::process::Command::new("nvidia-smi")
                .args(["--query-gpu=name,utilization.gpu,memory.used", "--format=csv,noheader,nounits"])
                .output()
            {
                if out.status.success() {
                    if let Some((name, _, _)) = parse_linux_nvidia_smi(&String::from_utf8_lossy(&out.stdout)) {
                        return name;
                    }
                }
            }
            return "System / DRI GPU".to_owned();
        }
        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = std::process::Command::new("system_profiler")
                .args(["SPDisplaysDataType"])
                .output()
            {
                if out.status.success() {
                    let txt = String::from_utf8_lossy(&out.stdout);
                    for line in txt.lines() {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.trim().eq_ignore_ascii_case("Chipset Model") && !v.trim().is_empty() {
                                return v.trim().to_owned();
                            }
                        }
                    }
                }
            }
            return "Apple Metal GPU".to_owned();
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            "Integrated / System GPU".to_owned()
        }
    }

    pub struct Win32PdhSampler {
        has_nvidia: bool,
    }

    impl Win32PdhSampler {
        pub fn new() -> Option<Self> {
            #[cfg(target_os = "linux")]
            let has_nvidia = std::process::Command::new("nvidia-smi")
                .arg("--version")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            #[cfg(not(target_os = "linux"))]
            let has_nvidia = false;

            Some(Self { has_nvidia })
        }

        pub fn sample(&mut self) -> PdhSample {
            #[cfg(target_os = "linux")]
            {
                if self.has_nvidia {
                    if let Ok(out) = std::process::Command::new("nvidia-smi")
                        .args(["--query-gpu=name,utilization.gpu,memory.used", "--format=csv,noheader,nounits"])
                        .output()
                    {
                        if out.status.success() {
                            if let Some((_name, util, ded)) =
                                parse_linux_nvidia_smi(&String::from_utf8_lossy(&out.stdout))
                            {
                                return PdhSample {
                                    disk_active_pct: 0.0,
                                    gpu_utilization_pct: util,
                                    gpu_dedicated_bytes: ded,
                                    gpu_shared_bytes: 0,
                                    gpu_available: true,
                                };
                            }
                        }
                    }
                }
                if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
                    for entry in entries.flatten() {
                        let busy_path = entry.path().join("device/gpu_busy_percent");
                        if let Ok(raw) = std::fs::read_to_string(busy_path) {
                            if let Ok(pct) = raw.trim().parse::<f32>() {
                                return PdhSample {
                                    disk_active_pct: 0.0,
                                    gpu_utilization_pct: pct.clamp(0.0, 100.0),
                                    gpu_dedicated_bytes: 0,
                                    gpu_shared_bytes: 0,
                                    gpu_available: true,
                                };
                            }
                        }
                    }
                }
            }
            let _ = self.has_nvidia;
            PdhSample::default()
        }
    }

    pub fn trim_all_working_sets(_current_pid: u32) -> TrimMemoryResult {
        let mut sys = System::new_with_specifics(
            RefreshKind::nothing().with_memory(MemoryRefreshKind::everything()),
        );
        sys.refresh_memory();
        let before = sys.used_memory();
        let is_root = unsafe { libc::geteuid() == 0 };
        let mut trimmed_processes = 0_usize;

        if is_root {
            #[cfg(target_os = "linux")]
            {
                let _ = std::process::Command::new("sync").status();
                if std::fs::write("/proc/sys/vm/drop_caches", "3\n").is_ok() {
                    trimmed_processes = 1;
                }
            }
            #[cfg(target_os = "macos")]
            {
                if std::process::Command::new("purge")
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false)
                {
                    trimmed_processes = 1;
                }
            }
        }

        sys.refresh_memory();
        let after = sys.used_memory();
        TrimMemoryResult {
            trimmed_processes,
            before_used_bytes: before,
            after_used_bytes: after,
            reclaimed_bytes: before.saturating_sub(after),
        }
    }

    pub fn terminate_process_with_signal(
        pid: u32,
        tree: bool,
        current_pid: u32,
        signal: Option<&str>,
    ) -> Result<TerminateProcessResult, DomainError> {
        let mut sys = System::new_with_specifics(
            RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
        );
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, false);

        let mut proc_map: HashMap<u32, (u32, String)> = HashMap::new();
        for (raw_pid, proc_info) in sys.processes() {
            proc_map.insert(
                raw_pid.as_u32(),
                (
                    proc_info.parent().map(|p| p.as_u32()).unwrap_or(0),
                    proc_info.name().to_string_lossy().into_owned(),
                ),
            );
        }

        let Some((_ppid, target_name)) = proc_map.get(&pid).cloned() else {
            return Err(DomainError::NotFound(format!("Process PID {pid} not found")));
        };

        if is_hard_protected_process(&target_name, pid, current_pid) {
            return Err(DomainError::ProtectedProcess(format!(
                "{target_name} (PID {pid}) dilindungi Anti-Crash Whitelist"
            )));
        }

        let sig = if signal.is_some_and(|s| s.eq_ignore_ascii_case("term")) {
            libc::SIGTERM
        } else {
            libc::SIGKILL
        };

        let mut ordered_targets = Vec::new();
        let mut skipped_protected_pids = Vec::new();

        if tree {
            let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
            for (&child_pid, &(parent_pid, _)) in &proc_map {
                children_by_parent
                    .entry(parent_pid)
                    .or_default()
                    .push(child_pid);
            }
            let mut bfs = VecDeque::from([pid]);
            let mut visited = HashSet::from([pid]);
            let mut subtree = Vec::new();
            while let Some(curr) = bfs.pop_front() {
                subtree.push(curr);
                if let Some(children) = children_by_parent.get(&curr) {
                    for &child in children {
                        if visited.insert(child) {
                            bfs.push_back(child);
                        }
                    }
                }
            }
            subtree.reverse();
            for p in subtree {
                let name = proc_map
                    .get(&p)
                    .map(|(_, n)| n.as_str())
                    .unwrap_or_default();
                if is_hard_protected_process(name, p, current_pid) {
                    skipped_protected_pids.push(p);
                } else {
                    ordered_targets.push(p);
                }
            }
        } else {
            ordered_targets.push(pid);
        }

        let mut terminated_pids = Vec::new();
        for target_pid in ordered_targets {
            let rc = unsafe { libc::kill(target_pid as libc::pid_t, sig) };
            if rc == 0 {
                terminated_pids.push(target_pid);
            } else if target_pid == pid {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EPERM) {
                    return Err(DomainError::Forbidden(
                        "Permission denied — jalankan Sentinel agent dengan sudo / root untuk proses user lain".into(),
                    ));
                }
                return Err(DomainError::Internal(format!(
                    "kill({target_pid}, {sig}) gagal: {err}"
                )));
            }
        }

        Ok(TerminateProcessResult {
            pid,
            process_name: target_name,
            tree,
            terminated_pids,
            skipped_protected_pids,
        })
    }
}

pub use platform::{
    collect_visible_window_pids, collect_win32_memory_perf, read_primary_gpu_name,
    terminate_process_with_signal, trim_all_working_sets, Win32PdhSampler,
};

pub fn terminate_process_native(
    pid: u32,
    tree: bool,
    current_pid: u32,
) -> Result<crate::domain::entities::telemetry::TerminateProcessResult, crate::domain::errors::DomainError> {
    terminate_process_with_signal(pid, tree, current_pid, None)
}

pub fn visible_pids_or_empty() -> HashSet<u32> {
    collect_visible_window_pids()
}
