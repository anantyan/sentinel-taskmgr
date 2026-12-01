use std::collections::HashSet;
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct ControlStateTracker {
    efficiency_pids: Arc<RwLock<HashSet<u32>>>,
    suspended_pids: Arc<RwLock<HashSet<u32>>>,
}

impl ControlStateTracker {
    pub fn set_efficiency(&self, pid: u32, enabled: bool) {
        if let Ok(mut guard) = self.efficiency_pids.write() {
            if enabled {
                guard.insert(pid);
            } else {
                guard.remove(&pid);
            }
        }
    }

    pub fn set_suspended(&self, pid: u32, suspended: bool) {
        if let Ok(mut guard) = self.suspended_pids.write() {
            if suspended {
                guard.insert(pid);
            } else {
                guard.remove(&pid);
            }
        }
    }

    pub fn is_efficiency(&self, pid: u32) -> bool {
        self.efficiency_pids
            .read()
            .map(|g| g.contains(&pid))
            .unwrap_or(false)
    }

    pub fn is_suspended(&self, pid: u32) -> bool {
        self.suspended_pids
            .read()
            .map(|g| g.contains(&pid))
            .unwrap_or(false)
    }
}

#[cfg(windows)]
mod platform {
    use super::ControlStateTracker;
    use crate::domain::entities::telemetry::TelemetryFrame;
    use crate::domain::entities::win32_control::{
        ProcessControlResult, ProcessDetailItem, ProcessPriority, ServiceControlResult,
        ServiceStartType, ServiceStatus, StartupAppItem, StartupScope, WindowsServiceItem,
        WindowsUserProcessSummary, WindowsUserSession,
    };
    use crate::domain::errors::DomainError;
    use crate::domain::policies::hard_whitelist::{
        is_hard_protected_process, is_hard_protected_service,
    };
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER,
        ERROR_NO_MORE_ITEMS, HANDLE,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE,
        REG_BINARY, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSEnumerateSessionsW, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName,
        WTS_CURRENT_SERVER_HANDLE, WTS_SESSION_INFOW,
    };
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, ControlService, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW,
        QueryServiceConfig2W, QueryServiceConfigW, StartServiceW, ENUM_SERVICE_STATUS_PROCESSW,
        QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_CONNECT,
        SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START, SERVICE_BOOT_START,
        SERVICE_CONFIG_DESCRIPTION, SERVICE_CONTROL_STOP, SERVICE_DEMAND_START,
        SERVICE_DESCRIPTIONW, SERVICE_DISABLED, SERVICE_PAUSED, SERVICE_QUERY_CONFIG,
        SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_START_PENDING,
        SERVICE_STATE_ALL, SERVICE_STOP, SERVICE_STOPPED, SERVICE_STOP_PENDING,
        SERVICE_SYSTEM_START, SERVICE_WIN32,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetPriorityClass, GetProcessAffinityMask, OpenProcess,
        ProcessPowerThrottling, SetPriorityClass, SetProcessAffinityMask,
        ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS,
        IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, REALTIME_PRIORITY_CLASS,
    };

    const PROCESS_SUSPEND_RESUME: u32 = 0x0800;

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn utf16_ptr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        unsafe {
            let mut len = 0_usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
        }
    }

    fn map_win32_error(err: u32, ctx: &str) -> DomainError {
        if err == ERROR_ACCESS_DENIED {
            DomainError::Forbidden(format!(
                "{ctx}: Access denied — jalankan Sentinel Task Manager sebagai Administrator"
            ))
        } else {
            DomainError::Internal(format!("{ctx} (Win32 error {err})"))
        }
    }

    fn get_system_affinity_mask_native(fallback_cores: usize) -> u64 {
        unsafe {
            let mut proc_mask: usize = 0;
            let mut sys_mask: usize = 0;
            if GetProcessAffinityMask(GetCurrentProcess(), &mut proc_mask, &mut sys_mask) != 0
                && sys_mask != 0
            {
                return sys_mask as u64;
            }
        }
        let bits = fallback_cores.clamp(1, 63) as u32;
        1_u64.checked_shl(bits).map(|v| v - 1).unwrap_or(u64::MAX)
    }

    fn map_priority_class(raw: u32) -> ProcessPriority {
        match raw {
            IDLE_PRIORITY_CLASS => ProcessPriority::Idle,
            BELOW_NORMAL_PRIORITY_CLASS => ProcessPriority::BelowNormal,
            NORMAL_PRIORITY_CLASS => ProcessPriority::Normal,
            ABOVE_NORMAL_PRIORITY_CLASS => ProcessPriority::AboveNormal,
            HIGH_PRIORITY_CLASS => ProcessPriority::High,
            REALTIME_PRIORITY_CLASS => ProcessPriority::Realtime,
            _ => ProcessPriority::Unknown,
        }
    }

    pub fn collect_process_details(
        frame: &TelemetryFrame,
        tracker: &ControlStateTracker,
    ) -> Vec<ProcessDetailItem> {
        let sys_mask = get_system_affinity_mask_native(frame.cpu.logical_processors);
        let mut out = Vec::with_capacity(frame.processes.len());

        for proc_item in &frame.processes {
            let mut priority = ProcessPriority::Normal;
            let mut affinity_mask = sys_mask;

            unsafe {
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, proc_item.pid);
                if !handle.is_null() {
                    let cls = GetPriorityClass(handle);
                    if cls != 0 {
                        priority = map_priority_class(cls);
                    }
                    let mut pmask: usize = 0;
                    let mut smask: usize = 0;
                    if GetProcessAffinityMask(handle, &mut pmask, &mut smask) != 0 && pmask != 0 {
                        affinity_mask = pmask as u64;
                    }
                    CloseHandle(handle);
                }
            }

            let suspended = tracker.is_suspended(proc_item.pid);
            let efficiency_mode = tracker.is_efficiency(proc_item.pid);
            let status = if suspended {
                "suspended".to_owned()
            } else if efficiency_mode {
                "efficiency".to_owned()
            } else {
                "running".to_owned()
            };

            out.push(ProcessDetailItem {
                pid: proc_item.pid,
                parent_pid: proc_item.parent_pid,
                name: proc_item.name.clone(),
                status,
                user: proc_item.user.clone(),
                cpu_pct: proc_item.cpu_pct,
                memory_bytes: proc_item.memory_bytes,
                priority,
                affinity_mask,
                system_affinity_mask: sys_mask,
                efficiency_mode,
                suspended,
                exe_path: proc_item.exe_path.clone(),
                is_protected: proc_item.is_protected,
            });
        }

        out
    }

    fn verify_target_unprotected(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        current_pid: u32,
    ) -> Result<String, DomainError> {
        let name = frame
            .and_then(|f| f.processes.iter().find(|p| p.pid == pid))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("PID {pid}"));

        if is_hard_protected_process(&name, pid, current_pid) {
            return Err(DomainError::ProtectedProcess(format!(
                "{name} (PID {pid}) dilindungi Anti-BSOD Hard Whitelist"
            )));
        }
        Ok(name)
    }

    pub fn set_process_priority(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        priority_raw: &str,
        current_pid: u32,
    ) -> Result<ProcessControlResult, DomainError> {
        let parsed = ProcessPriority::parse_writable(priority_raw).map_err(DomainError::Validation)?;
        let process_name = verify_target_unprotected(frame, pid, current_pid)?;

        let win_flag = match parsed {
            ProcessPriority::Idle => IDLE_PRIORITY_CLASS,
            ProcessPriority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
            ProcessPriority::Normal => NORMAL_PRIORITY_CLASS,
            ProcessPriority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            ProcessPriority::High => HIGH_PRIORITY_CLASS,
            _ => return Err(DomainError::Validation("Priority tidak didukung".into())),
        };

        unsafe {
            let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if handle.is_null() {
                return Err(map_win32_error(
                    GetLastError(),
                    &format!("Gagal membuka proses {process_name} (PID {pid})"),
                ));
            }
            let ok = SetPriorityClass(handle, win_flag);
            let err = GetLastError();
            CloseHandle(handle);

            if ok == 0 {
                return Err(map_win32_error(
                    err,
                    &format!("SetPriorityClass gagal untuk PID {pid}"),
                ));
            }
        }

        Ok(ProcessControlResult {
            pid,
            process_name,
            action: "priority".into(),
            detail: parsed.as_str().into(),
        })
    }

    pub fn set_process_affinity(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        mask: u64,
        current_pid: u32,
    ) -> Result<ProcessControlResult, DomainError> {
        let sys_mask = get_system_affinity_mask_native(
            frame.map(|f| f.cpu.logical_processors).unwrap_or(63),
        );
        if mask == 0 || (mask & !sys_mask) != 0 {
            return Err(DomainError::Validation(format!(
                "Affinity mask 0x{mask:X} tidak valid (maksimal system mask 0x{sys_mask:X})"
            )));
        }

        let process_name = verify_target_unprotected(frame, pid, current_pid)?;

        unsafe {
            let handle = OpenProcess(
                PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            );
            if handle.is_null() {
                return Err(map_win32_error(
                    GetLastError(),
                    &format!("Gagal membuka proses {process_name} (PID {pid})"),
                ));
            }
            let ok = SetProcessAffinityMask(handle, mask as usize);
            let err = GetLastError();
            CloseHandle(handle);

            if ok == 0 {
                return Err(map_win32_error(
                    err,
                    &format!("SetProcessAffinityMask gagal untuk PID {pid}"),
                ));
            }
        }

        Ok(ProcessControlResult {
            pid,
            process_name,
            action: "affinity".into(),
            detail: format!("0x{mask:X}"),
        })
    }

    type SetProcessInformationFn = unsafe extern "system" fn(HANDLE, i32, *const c_void, u32) -> i32;

    pub fn set_process_efficiency_mode(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        enabled: bool,
        current_pid: u32,
        tracker: &ControlStateTracker,
    ) -> Result<ProcessControlResult, DomainError> {
        let process_name = verify_target_unprotected(frame, pid, current_pid)?;
        let mut used_fallback = false;

        unsafe {
            let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if handle.is_null() {
                return Err(map_win32_error(
                    GetLastError(),
                    &format!("Gagal membuka proses {process_name} (PID {pid})"),
                ));
            }

            let throttling = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: if enabled {
                    PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                } else {
                    0
                },
            };

            let kernel32_wide = to_wide_null("kernel32.dll");
            let kernel32 = GetModuleHandleW(kernel32_wide.as_ptr());
            let ecoqos_ok = if !kernel32.is_null() {
                if let Some(addr) = GetProcAddress(kernel32, b"SetProcessInformation\0".as_ptr()) {
                    let func: SetProcessInformationFn = std::mem::transmute(addr);
                    func(
                        handle,
                        ProcessPowerThrottling,
                        (&throttling as *const PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
                        size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
                    ) != 0
                } else {
                    false
                }
            } else {
                false
            };

            let err = GetLastError();
            if ecoqos_ok {
                let target_prio = if enabled {
                    IDLE_PRIORITY_CLASS
                } else {
                    NORMAL_PRIORITY_CLASS
                };
                let _ = SetPriorityClass(handle, target_prio);
                CloseHandle(handle);
            } else if err == ERROR_ACCESS_DENIED {
                CloseHandle(handle);
                return Err(map_win32_error(
                    err,
                    &format!("SetProcessInformation (EcoQoS) gagal untuk PID {pid}"),
                ));
            } else {
                // Graceful fallback for Windows 10 pre-1709 & Windows Server 2016/2019
                let fallback_prio = if enabled {
                    BELOW_NORMAL_PRIORITY_CLASS
                } else {
                    NORMAL_PRIORITY_CLASS
                };
                let prio_ok = SetPriorityClass(handle, fallback_prio);
                let prio_err = GetLastError();
                CloseHandle(handle);
                if prio_ok == 0 {
                    return Err(map_win32_error(
                        prio_err,
                        &format!("SetPriorityClass fallback gagal untuk PID {pid}"),
                    ));
                }
                used_fallback = true;
            }
        }

        tracker.set_efficiency(pid, enabled);

        let detail = if used_fallback {
            if enabled {
                "Low Priority (fallback)"
            } else {
                "Normal Priority (restored)"
            }
        } else if enabled {
            "enabled"
        } else {
            "disabled"
        };

        Ok(ProcessControlResult {
            pid,
            process_name,
            action: "efficiency".into(),
            detail: detail.into(),
        })
    }

    type NtProcessFn = unsafe extern "system" fn(HANDLE) -> i32;

    pub fn set_process_suspended(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        suspend: bool,
        current_pid: u32,
        tracker: &ControlStateTracker,
    ) -> Result<ProcessControlResult, DomainError> {
        let process_name = verify_target_unprotected(frame, pid, current_pid)?;

        unsafe {
            let ntdll_wide = to_wide_null("ntdll.dll");
            let ntdll = GetModuleHandleW(ntdll_wide.as_ptr());
            if ntdll.is_null() {
                return Err(DomainError::Internal("Gagal mengakses handle ntdll.dll".into()));
            }
            let sym_name = if suspend {
                b"NtSuspendProcess\0".as_ptr()
            } else {
                b"NtResumeProcess\0".as_ptr()
            };
            let proc_addr = GetProcAddress(ntdll, sym_name)
                .ok_or_else(|| DomainError::Internal("Simbol NtSuspend/Resume tidak ditemukan".into()))?;
            let func: NtProcessFn = std::mem::transmute(proc_addr);

            let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
            if handle.is_null() {
                return Err(map_win32_error(
                    GetLastError(),
                    &format!("Gagal membuka proses {process_name} (PID {pid})"),
                ));
            }
            let nt_status = func(handle);
            CloseHandle(handle);

            if nt_status < 0 {
                return Err(DomainError::Internal(format!(
                    "NTSTATUS 0x{nt_status:08X} saat mengubah status suspend PID {pid}"
                )));
            }
        }

        tracker.set_suspended(pid, suspend);

        Ok(ProcessControlResult {
            pid,
            process_name,
            action: if suspend { "suspend" } else { "resume" }.into(),
            detail: if suspend { "suspended" } else { "running" }.into(),
        })
    }

    const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED_RUN_SUBKEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    fn read_approved_map(root: HKEY) -> HashMap<String, bool> {
        let mut map = HashMap::new();
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            let wide = to_wide_null(APPROVED_RUN_SUBKEY);
            if RegOpenKeyExW(root, wide.as_ptr(), 0, KEY_READ, &mut hkey) != 0 || hkey.is_null() {
                return map;
            }

            let mut idx = 0_u32;
            loop {
                let mut name_buf = vec![0_u16; 260];
                let mut name_len = name_buf.len() as u32;
                let mut data_type: u32 = 0;
                let mut data_buf = vec![0_u8; 64];
                let mut data_len = data_buf.len() as u32;

                let res = RegEnumValueW(
                    hkey,
                    idx,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    &mut data_type,
                    data_buf.as_mut_ptr(),
                    &mut data_len,
                );
                if res == ERROR_NO_MORE_ITEMS {
                    break;
                }
                idx += 1;
                if res != 0 {
                    continue;
                }
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if data_type == REG_BINARY && data_len >= 1 {
                    let is_disabled = (data_buf[0] & 1) == 1;
                    map.insert(name.to_ascii_lowercase(), !is_disabled);
                }
            }
            RegCloseKey(hkey);
        }
        map
    }

    fn read_run_scope(root: HKEY, scope: StartupScope, items: &mut Vec<StartupAppItem>) {
        let approved = read_approved_map(root);
        let prefix = match scope {
            StartupScope::Hkcu | StartupScope::User => "HKCU",
            StartupScope::Hklm | StartupScope::System => "HKLM",
        };
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            let wide = to_wide_null(RUN_SUBKEY);
            if RegOpenKeyExW(root, wide.as_ptr(), 0, KEY_READ, &mut hkey) != 0 || hkey.is_null() {
                return;
            }

            let mut idx = 0_u32;
            loop {
                let mut name_buf = vec![0_u16; 260];
                let mut name_len = name_buf.len() as u32;
                let mut data_type: u32 = 0;
                let mut data_buf = vec![0_u8; 2048];
                let mut data_len = data_buf.len() as u32;

                let res = RegEnumValueW(
                    hkey,
                    idx,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    &mut data_type,
                    data_buf.as_mut_ptr(),
                    &mut data_len,
                );
                if res == ERROR_NO_MORE_ITEMS {
                    break;
                }
                idx += 1;
                if res != 0 {
                    continue;
                }
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if name.trim().is_empty() {
                    continue;
                }
                let command = if (data_type == REG_SZ || data_type == REG_EXPAND_SZ) && data_len >= 2
                {
                    let u16s = std::slice::from_raw_parts(
                        data_buf.as_ptr() as *const u16,
                        (data_len as usize) / 2,
                    );
                    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
                    String::from_utf16_lossy(&u16s[..end])
                } else {
                    String::new()
                };

                let enabled = approved
                    .get(&name.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(true);

                items.push(StartupAppItem {
                    id: format!("{}:{}", scope.as_str(), name),
                    name,
                    command,
                    scope,
                    enabled,
                    registry_path: format!(r"{prefix}\{RUN_SUBKEY}"),
                    requires_elevation: scope == StartupScope::Hklm,
                });
            }
            RegCloseKey(hkey);
        }
    }

    pub fn list_startup_apps() -> Vec<StartupAppItem> {
        let mut items = Vec::new();
        read_run_scope(HKEY_CURRENT_USER, StartupScope::Hkcu, &mut items);
        read_run_scope(HKEY_LOCAL_MACHINE, StartupScope::Hklm, &mut items);
        items.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        items
    }

    pub fn toggle_startup_app(
        scope: StartupScope,
        name: &str,
        enabled: bool,
    ) -> Result<StartupAppItem, DomainError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DomainError::Validation("Nama startup app wajib diisi".into()));
        }

        let existing = list_startup_apps()
            .into_iter()
            .find(|item| item.scope == scope && item.name.eq_ignore_ascii_case(trimmed))
            .ok_or_else(|| DomainError::NotFound(format!("Startup entry '{trimmed}' tidak ditemukan")))?;

        let root = match scope {
            StartupScope::Hkcu | StartupScope::User => HKEY_CURRENT_USER,
            StartupScope::Hklm | StartupScope::System => HKEY_LOCAL_MACHINE,
        };

        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            let wide_subkey = to_wide_null(APPROVED_RUN_SUBKEY);
            let res = RegCreateKeyExW(
                root,
                wide_subkey.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_READ,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            );
            if res != 0 || hkey.is_null() {
                return Err(map_win32_error(
                    res,
                    if scope == StartupScope::Hklm {
                        "Mengubah Startup HKLM"
                    } else {
                        "Membuka registry StartupApproved"
                    },
                ));
            }

            let wide_name = to_wide_null(&existing.name);
            let mut payload: [u8; 12] = [0; 12];
            if enabled {
                payload[0] = 0x02;
            } else {
                payload[0] = 0x03;
                let now_bytes = chrono::Utc::now().timestamp_micros().to_le_bytes();
                payload[4..12].copy_from_slice(&now_bytes);
            }

            let mut existing_type: u32 = 0;
            let mut existing_len: u32 = 0;
            let _ = RegQueryValueExW(
                hkey,
                wide_name.as_ptr(),
                std::ptr::null_mut(),
                &mut existing_type,
                std::ptr::null_mut(),
                &mut existing_len,
            );

            let set_res = RegSetValueExW(
                hkey,
                wide_name.as_ptr(),
                0,
                REG_BINARY,
                payload.as_ptr(),
                payload.len() as u32,
            );
            RegCloseKey(hkey);

            if set_res != 0 {
                return Err(map_win32_error(
                    set_res,
                    &format!("Gagal menyimpan status Startup '{}'", existing.name),
                ));
            }
        }

        Ok(StartupAppItem {
            enabled,
            ..existing
        })
    }

    fn map_wts_state(state: i32) -> &'static str {
        match state {
            0 => "Active",
            1 => "Connected",
            2 => "ConnectQuery",
            3 => "Shadow",
            4 => "Disconnected",
            5 => "Idle",
            6 => "Listen",
            _ => "System",
        }
    }

    pub fn list_user_sessions(frame: &TelemetryFrame) -> Vec<WindowsUserSession> {
        let mut session_by_user: HashMap<String, (u32, String)> = HashMap::new();
        unsafe {
            let mut p_info: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
            let mut count: u32 = 0;
            if WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut p_info, &mut count) != 0
                && !p_info.is_null()
            {
                let sessions = std::slice::from_raw_parts(p_info, count as usize);
                for sess in sessions {
                    let mut p_user: *mut u16 = std::ptr::null_mut();
                    let mut bytes_ret: u32 = 0;
                    if WTSQuerySessionInformationW(
                        WTS_CURRENT_SERVER_HANDLE,
                        sess.SessionId,
                        WTSUserName,
                        &mut p_user,
                        &mut bytes_ret,
                    ) != 0
                        && !p_user.is_null()
                    {
                        let username = utf16_ptr_to_string(p_user);
                        WTSFreeMemory(p_user.cast::<c_void>());
                        if !username.trim().is_empty() {
                            session_by_user.insert(
                                username.to_ascii_lowercase(),
                                (sess.SessionId, map_wts_state(sess.State).to_owned()),
                            );
                        }
                    }
                }
                WTSFreeMemory(p_info.cast::<c_void>());
            }
        }

        struct Bucket {
            display_name: String,
            session_id: Option<u32>,
            session_state: String,
            process_count: usize,
            cpu_pct: f32,
            memory_bytes: u64,
            disk_bps: u64,
            procs: Vec<WindowsUserProcessSummary>,
        }

        let mut buckets: HashMap<String, Bucket> = HashMap::new();
        for p in &frame.processes {
            let raw_user = p.user.as_deref().unwrap_or("SYSTEM / Service").trim();
            let short_user = raw_user.rsplit(['\\', '/']).next().unwrap_or(raw_user);
            let key = short_user.to_ascii_lowercase();

            let entry = buckets.entry(key.clone()).or_insert_with(|| {
                let matched = session_by_user.get(&key);
                Bucket {
                    display_name: short_user.to_owned(),
                    session_id: matched.map(|m| m.0),
                    session_state: matched
                        .map(|m| m.1.clone())
                        .unwrap_or_else(|| "Background".into()),
                    process_count: 0,
                    cpu_pct: 0.0,
                    memory_bytes: 0,
                    disk_bps: 0,
                    procs: Vec::new(),
                }
            });

            entry.process_count += 1;
            entry.cpu_pct += p.cpu_pct;
            entry.memory_bytes = entry.memory_bytes.saturating_add(p.memory_bytes);
            entry.disk_bps = entry
                .disk_bps
                .saturating_add(p.disk_read_bps + p.disk_write_bps);
            entry.procs.push(WindowsUserProcessSummary {
                pid: p.pid,
                name: p.name.clone(),
                cpu_pct: p.cpu_pct,
                memory_bytes: p.memory_bytes,
                is_protected: p.is_protected,
            });
        }

        let mut sessions: Vec<WindowsUserSession> = buckets
            .into_values()
            .map(|mut b| {
                b.procs.sort_by(|a, c| {
                    c.cpu_pct
                        .partial_cmp(&a.cpu_pct)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| c.memory_bytes.cmp(&a.memory_bytes))
                });
                b.procs.truncate(15);
                WindowsUserSession {
                    username: b.display_name,
                    session_id: b.session_id,
                    session_state: b.session_state,
                    process_count: b.process_count,
                    cpu_pct: b.cpu_pct.clamp(0.0, 100.0),
                    memory_bytes: b.memory_bytes,
                    disk_bps: b.disk_bps,
                    top_processes: b.procs,
                }
            })
            .collect();

        sessions.sort_by(|a, b| {
            b.session_id
                .is_some()
                .cmp(&a.session_id.is_some())
                .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
        });
        sessions
    }

    fn map_service_status(raw: u32) -> ServiceStatus {
        match raw {
            SERVICE_RUNNING => ServiceStatus::Running,
            SERVICE_STOPPED => ServiceStatus::Stopped,
            SERVICE_PAUSED => ServiceStatus::Paused,
            SERVICE_START_PENDING => ServiceStatus::StartPending,
            SERVICE_STOP_PENDING => ServiceStatus::StopPending,
            _ => ServiceStatus::Unknown,
        }
    }

    fn map_start_type(raw: u32) -> ServiceStartType {
        match raw {
            SERVICE_AUTO_START => ServiceStartType::Auto,
            SERVICE_DEMAND_START => ServiceStartType::Manual,
            SERVICE_DISABLED => ServiceStartType::Disabled,
            SERVICE_BOOT_START | SERVICE_SYSTEM_START => ServiceStartType::System,
            _ => ServiceStartType::Unknown,
        }
    }

    unsafe fn query_service_metadata(
        scm: SC_HANDLE,
        service_name_ptr: *const u16,
    ) -> (ServiceStartType, String) {
        let hservice = OpenServiceW(scm, service_name_ptr, SERVICE_QUERY_CONFIG);
        if hservice.is_null() {
            return (ServiceStartType::Unknown, String::new());
        }

        let mut start_type = ServiceStartType::Unknown;
        let mut needed: u32 = 0;
        let mut cfg_buf = vec![0_u8; 2048];
        if QueryServiceConfigW(
            hservice,
            cfg_buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>(),
            cfg_buf.len() as u32,
            &mut needed,
        ) != 0
        {
            let cfg = &*(cfg_buf.as_ptr().cast::<QUERY_SERVICE_CONFIGW>());
            start_type = map_start_type(cfg.dwStartType);
        }

        let mut desc = String::new();
        let mut desc_needed: u32 = 0;
        let mut desc_buf = vec![0_u8; 2048];
        if QueryServiceConfig2W(
            hservice,
            SERVICE_CONFIG_DESCRIPTION,
            desc_buf.as_mut_ptr(),
            desc_buf.len() as u32,
            &mut desc_needed,
        ) != 0
        {
            let d = &*(desc_buf.as_ptr().cast::<SERVICE_DESCRIPTIONW>());
            desc = utf16_ptr_to_string(d.lpDescription);
        }

        CloseServiceHandle(hservice);
        (start_type, desc)
    }

    pub fn list_windows_services() -> Result<Vec<WindowsServiceItem>, DomainError> {
        unsafe {
            let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ENUMERATE_SERVICE);
            if scm.is_null() {
                return Err(map_win32_error(
                    GetLastError(),
                    "Gagal membuka Windows Service Control Manager",
                ));
            }

            let mut bytes_needed: u32 = 0;
            let mut services_returned: u32 = 0;
            let mut resume_handle: u32 = 0;

            let _ = EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                std::ptr::null_mut(),
                0,
                &mut bytes_needed,
                &mut services_returned,
                &mut resume_handle,
                std::ptr::null(),
            );

            if bytes_needed == 0 {
                CloseServiceHandle(scm);
                return Ok(Vec::new());
            }

            let mut buf = vec![0_u8; bytes_needed as usize + 1024];
            let ok = EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut bytes_needed,
                &mut services_returned,
                &mut resume_handle,
                std::ptr::null(),
            );
            let err = GetLastError();
            if ok == 0 && err != ERROR_INSUFFICIENT_BUFFER && services_returned == 0 {
                CloseServiceHandle(scm);
                return Err(map_win32_error(err, "EnumServicesStatusExW gagal"));
            }

            let entries = std::slice::from_raw_parts(
                buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                services_returned as usize,
            );

            let mut out = Vec::with_capacity(entries.len());
            for entry in entries {
                let name = utf16_ptr_to_string(entry.lpServiceName);
                if name.is_empty() {
                    continue;
                }
                let display_name = utf16_ptr_to_string(entry.lpDisplayName);
                let pid = if entry.ServiceStatusProcess.dwProcessId != 0 {
                    Some(entry.ServiceStatusProcess.dwProcessId)
                } else {
                    None
                };
                let status = map_service_status(entry.ServiceStatusProcess.dwCurrentState);
                let (start_type, description) = query_service_metadata(scm, entry.lpServiceName);
                let is_protected = is_hard_protected_service(&name);

                out.push(WindowsServiceItem {
                    name,
                    display_name,
                    description,
                    pid,
                    status,
                    start_type,
                    is_protected,
                });
            }

            CloseServiceHandle(scm);

            out.sort_by(|a, b| {
                let a_run = a.status == ServiceStatus::Running;
                let b_run = b.status == ServiceStatus::Running;
                b_run
                    .cmp(&a_run)
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            });

            Ok(out)
        }
    }

    pub fn control_windows_service(
        name: &str,
        action: &str,
    ) -> Result<ServiceControlResult, DomainError> {
        let normalized_action = action.trim().to_ascii_lowercase();
        if !matches!(normalized_action.as_str(), "start" | "stop" | "restart") {
            return Err(DomainError::Validation(format!(
                "Aksi service tidak valid: {action} (harus start, stop, atau restart)"
            )));
        }

        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DomainError::Validation("Nama service wajib diisi".into()));
        }

        if normalized_action != "start" && is_hard_protected_service(trimmed) {
            return Err(DomainError::ProtectedProcess(format!(
                "Service inti Windows '{trimmed}' dilindungi dari aksi {normalized_action}"
            )));
        }

        unsafe {
            let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
            if scm.is_null() {
                return Err(map_win32_error(GetLastError(), "Gagal membuka SCM"));
            }

            let wide_name = to_wide_null(trimmed);
            let hservice = OpenServiceW(
                scm,
                wide_name.as_ptr(),
                SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS,
            );
            if hservice.is_null() {
                let err = GetLastError();
                CloseServiceHandle(scm);
                return Err(map_win32_error(
                    err,
                    &format!("Gagal membuka service '{trimmed}'"),
                ));
            }

            let mut final_status = ServiceStatus::Unknown;
            match normalized_action.as_str() {
                "start" => {
                    let ok = StartServiceW(hservice, 0, std::ptr::null());
                    let err = GetLastError();
                    if ok == 0 {
                        CloseServiceHandle(hservice);
                        CloseServiceHandle(scm);
                        return Err(map_win32_error(
                            err,
                            &format!("Gagal menjalankan service '{trimmed}'"),
                        ));
                    }
                    final_status = ServiceStatus::StartPending;
                }
                "stop" => {
                    let mut svc_status = zeroed();
                    let ok = ControlService(hservice, SERVICE_CONTROL_STOP, &mut svc_status);
                    let err = GetLastError();
                    if ok == 0 {
                        CloseServiceHandle(hservice);
                        CloseServiceHandle(scm);
                        return Err(map_win32_error(
                            err,
                            &format!("Gagal menghentikan service '{trimmed}'"),
                        ));
                    }
                    final_status = map_service_status(svc_status.dwCurrentState);
                }
                "restart" => {
                    let mut svc_status = zeroed();
                    let stop_ok = ControlService(hservice, SERVICE_CONTROL_STOP, &mut svc_status);
                    if stop_ok != 0 {
                        std::thread::sleep(std::time::Duration::from_millis(800));
                    }
                    let start_ok = StartServiceW(hservice, 0, std::ptr::null());
                    let err = GetLastError();
                    if start_ok == 0 {
                        CloseServiceHandle(hservice);
                        CloseServiceHandle(scm);
                        return Err(map_win32_error(
                            err,
                            &format!("Gagal me-restart service '{trimmed}'"),
                        ));
                    }
                    final_status = ServiceStatus::StartPending;
                }
                _ => {}
            }

            CloseServiceHandle(hservice);
            CloseServiceHandle(scm);

            Ok(ServiceControlResult {
                name: trimmed.to_owned(),
                action: normalized_action,
                status: final_status,
            })
        }
    }

    pub fn elevate_self_priority_high() {
        unsafe {
            let _ = SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
        }
    }
}

#[cfg(unix)]
mod platform {
    use super::ControlStateTracker;
    use crate::domain::entities::system::OsFamily;
    use crate::domain::entities::telemetry::TelemetryFrame;
    use crate::domain::entities::win32_control::{
        ProcessControlResult, ProcessDetailItem, ProcessPriority, ServiceControlResult,
        ServiceStatus, StartupAppItem, StartupScope, WindowsServiceItem, WindowsUserProcessSummary,
        WindowsUserSession,
    };
    use crate::domain::errors::DomainError;
    use crate::domain::policies::hard_whitelist::{
        is_hard_protected_process, is_hard_protected_service,
    };
    use crate::infrastructure::system::unix_parsers::{
        parse_linux_desktop_entry, parse_linux_systemd_units, parse_macos_launchctl_list,
        parse_macos_launchd_plist, priority_to_unix_nice, unix_nice_to_priority,
    };
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn verify_target_unprotected(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        current_pid: u32,
    ) -> Result<String, DomainError> {
        let name = frame
            .and_then(|f| f.processes.iter().find(|p| p.pid == pid))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("PID {pid}"));

        if is_hard_protected_process(&name, pid, current_pid) {
            return Err(DomainError::ProtectedProcess(format!(
                "{name} (PID {pid}) dilindungi Anti-Crash Whitelist"
            )));
        }
        Ok(name)
    }

    fn read_unix_nice(pid: u32) -> i32 {
        unsafe { libc::getpriority(libc::PRIO_PROCESS, pid as libc::id_t) }
    }

    fn read_unix_affinity(pid: u32, logical_cores: usize) -> (u64, u64) {
        #[cfg(target_os = "linux")]
        unsafe {
            let bits = logical_cores.clamp(1, 63) as u32;
            let sys_mask = 1_u64.checked_shl(bits).map(|v| v - 1).unwrap_or(u64::MAX);
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            if libc::sched_getaffinity(
                pid as libc::pid_t,
                std::mem::size_of::<libc::cpu_set_t>(),
                &mut set,
            ) == 0
            {
                let mut mask: u64 = 0;
                for cpu in 0..logical_cores.min(63) {
                    if libc::CPU_ISSET(cpu, &set) {
                        mask |= 1_u64 << cpu;
                    }
                }
                return (mask.max(1), sys_mask);
            }
            return (sys_mask, sys_mask);
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (pid, logical_cores);
            (0, 0)
        }
    }

    pub fn collect_process_details(
        frame: &TelemetryFrame,
        tracker: &ControlStateTracker,
    ) -> Vec<ProcessDetailItem> {
        frame
            .processes
            .iter()
            .map(|p| {
                let (affinity_mask, system_affinity_mask) =
                    read_unix_affinity(p.pid, frame.cpu.logical_processors);
                let suspended = tracker.is_suspended(p.pid);
                let efficiency_mode = tracker.is_efficiency(p.pid);
                let status = if suspended {
                    "suspended".to_owned()
                } else if efficiency_mode {
                    "efficiency".to_owned()
                } else {
                    "running".to_owned()
                };

                ProcessDetailItem {
                    pid: p.pid,
                    parent_pid: p.parent_pid,
                    name: p.name.clone(),
                    status,
                    user: p.user.clone(),
                    cpu_pct: p.cpu_pct,
                    memory_bytes: p.memory_bytes,
                    priority: unix_nice_to_priority(read_unix_nice(p.pid)),
                    affinity_mask,
                    system_affinity_mask,
                    efficiency_mode,
                    suspended,
                    exe_path: p.exe_path.clone(),
                    is_protected: p.is_protected,
                }
            })
            .collect()
    }

    pub fn set_process_priority(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        priority_raw: &str,
        current_pid: u32,
    ) -> Result<ProcessControlResult, DomainError> {
        let parsed =
            ProcessPriority::parse_writable(priority_raw).map_err(DomainError::Validation)?;
        let process_name = verify_target_unprotected(frame, pid, current_pid)?;
        let nice = priority_to_unix_nice(parsed);

        let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, nice) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            return Err(if err.raw_os_error() == Some(libc::EACCES) || err.raw_os_error() == Some(libc::EPERM) {
                DomainError::Forbidden(format!(
                    "Butuh sudo / CAP_SYS_NICE untuk menurunkan/menaikkan nice proses PID {pid}"
                ))
            } else {
                DomainError::Internal(format!("setpriority gagal untuk PID {pid}: {err}"))
            });
        }

        Ok(ProcessControlResult {
            pid,
            process_name,
            action: "priority".into(),
            detail: format!("{} (nice {nice})", parsed.as_str()),
        })
    }

    pub fn set_process_affinity(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        mask: u64,
        current_pid: u32,
    ) -> Result<ProcessControlResult, DomainError> {
        if mask == 0 {
            return Err(DomainError::Validation("Affinity mask cannot be zero".into()));
        }
        let process_name = verify_target_unprotected(frame, pid, current_pid)?;

        #[cfg(target_os = "linux")]
        {
            unsafe {
                let mut set: libc::cpu_set_t = std::mem::zeroed();
                libc::CPU_ZERO(&mut set);
                for cpu in 0..64_usize {
                    if (mask & (1_u64 << cpu)) != 0 {
                        libc::CPU_SET(cpu, &mut set);
                    }
                }
                let rc = libc::sched_setaffinity(
                    pid as libc::pid_t,
                    std::mem::size_of::<libc::cpu_set_t>(),
                    &set,
                );
                if rc != 0 {
                    let err = std::io::Error::last_os_error();
                    return Err(DomainError::Internal(format!(
                        "sched_setaffinity gagal untuk PID {pid}: {err}"
                    )));
                }
            }
            Ok(ProcessControlResult {
                pid,
                process_name,
                action: "affinity".into(),
                detail: format!("0x{mask:X}"),
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = process_name;
            Err(DomainError::Validation(
                "CPU Affinity pinning tidak didukung oleh kernel macOS".into(),
            ))
        }
    }

    pub fn set_process_efficiency_mode(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        enabled: bool,
        current_pid: u32,
        tracker: &ControlStateTracker,
    ) -> Result<ProcessControlResult, DomainError> {
        let process_name = verify_target_unprotected(frame, pid, current_pid)?;

        #[cfg(target_os = "macos")]
        {
            let flag = if enabled { "-b" } else { "-B" };
            let status = std::process::Command::new("taskpolicy")
                .args([flag, "-p", &pid.to_string()])
                .status();
            let nice = if enabled { 15 } else { 0 };
            let nice_rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, nice) };
            if status.map(|s| !s.success()).unwrap_or(true) && nice_rc != 0 {
                return Err(DomainError::Forbidden(
                    "Gagal mengubah E-Core taskpolicy / nice (butuh hak milik proses atau sudo)".into(),
                ));
            }
            tracker.set_efficiency(pid, enabled);
            return Ok(ProcessControlResult {
                pid,
                process_name,
                action: "efficiency".into(),
                detail: if enabled {
                    "E-Core background (taskpolicy)"
                } else {
                    "Standard QoS"
                }
                .into(),
            });
        }

        #[cfg(not(target_os = "macos"))]
        {
            let target_nice = if enabled { 19 } else { 0 };
            let rc = unsafe {
                libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, target_nice)
            };
            if rc != 0 {
                let err = std::io::Error::last_os_error();
                return Err(DomainError::Forbidden(format!(
                    "Gagal set Nice={target_nice} pada PID {pid}: {err}"
                )));
            }
            let ionice_class = if enabled { "3" } else { "2" };
            let _ = std::process::Command::new("ionice")
                .args(["-c", ionice_class, "-p", &pid.to_string()])
                .status();
            tracker.set_efficiency(pid, enabled);
            Ok(ProcessControlResult {
                pid,
                process_name,
                action: "efficiency".into(),
                detail: if enabled {
                    "Nice +19 & Ionice Idle"
                } else {
                    "Normal Priority & I/O"
                }
                .into(),
            })
        }
    }

    pub fn set_process_suspended(
        frame: Option<&TelemetryFrame>,
        pid: u32,
        suspend: bool,
        current_pid: u32,
        tracker: &ControlStateTracker,
    ) -> Result<ProcessControlResult, DomainError> {
        let process_name = verify_target_unprotected(frame, pid, current_pid)?;
        let sig = if suspend { libc::SIGSTOP } else { libc::SIGCONT };
        let rc = unsafe { libc::kill(pid as libc::pid_t, sig) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            return Err(if err.raw_os_error() == Some(libc::EPERM) {
                DomainError::Forbidden("Permission denied — butuh sudo untuk suspend proses ini".into())
            } else {
                DomainError::Internal(format!("kill({pid}, {sig}) gagal: {err}"))
            });
        }
        tracker.set_suspended(pid, suspend);
        Ok(ProcessControlResult {
            pid,
            process_name,
            action: if suspend { "suspend" } else { "resume" }.into(),
            detail: if suspend { "suspended (SIGSTOP)" } else { "running (SIGCONT)" }.into(),
        })
    }

    fn home_dir() -> Option<PathBuf> {
        std::env::var_os("HOME").map(PathBuf::from)
    }

    pub fn list_startup_apps() -> Vec<StartupAppItem> {
        let mut items = Vec::new();
        #[cfg(target_os = "linux")]
        {
            let mut dirs: Vec<(StartupScope, PathBuf)> = Vec::new();
            if let Some(home) = home_dir() {
                dirs.push((StartupScope::User, home.join(".config/autostart")));
            }
            dirs.push((StartupScope::System, PathBuf::from("/etc/xdg/autostart")));

            for (scope, dir) in dirs {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                        continue;
                    }
                    if let (Some(fname), Ok(raw)) = (
                        path.file_name().and_then(|n| n.to_str()),
                        std::fs::read_to_string(&path),
                    ) {
                        if let Some(item) =
                            parse_linux_desktop_entry(&raw, fname, scope, &path.to_string_lossy())
                        {
                            items.push(item);
                        }
                    }
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            let mut dirs: Vec<(StartupScope, PathBuf)> = Vec::new();
            if let Some(home) = home_dir() {
                dirs.push((StartupScope::User, home.join("Library/LaunchAgents")));
            }
            dirs.push((StartupScope::System, PathBuf::from("/Library/LaunchAgents")));
            dirs.push((StartupScope::System, PathBuf::from("/Library/LaunchDaemons")));

            for (scope, dir) in dirs {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("plist") {
                        continue;
                    }
                    if let Ok(raw) = std::fs::read_to_string(&path) {
                        if let Some(item) =
                            parse_macos_launchd_plist(&raw, scope, &path.to_string_lossy())
                        {
                            items.push(item);
                        }
                    }
                }
            }
        }
        items.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        items
    }

    pub fn toggle_startup_app(
        scope: StartupScope,
        name: &str,
        enabled: bool,
    ) -> Result<StartupAppItem, DomainError> {
        let existing = list_startup_apps()
            .into_iter()
            .find(|item| item.scope == scope && item.name.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| DomainError::NotFound(format!("Startup entry '{name}' tidak ditemukan")))?;

        #[cfg(target_os = "linux")]
        {
            let raw = std::fs::read_to_string(&existing.registry_path)
                .map_err(|e| DomainError::Forbidden(format!("Gagal membaca .desktop: {e}")))?;
            let mut lines: Vec<String> = raw
                .lines()
                .filter(|l| !l.trim_start().starts_with("X-GNOME-Autostart-enabled="))
                .map(str::to_owned)
                .collect();
            lines.push(format!("X-GNOME-Autostart-enabled={enabled}"));
            std::fs::write(&existing.registry_path, lines.join("\n") + "\n")
                .map_err(|e| DomainError::Forbidden(format!("Gagal menyimpan .desktop: {e}")))?;
            return Ok(StartupAppItem { enabled, ..existing });
        }

        #[cfg(target_os = "macos")]
        {
            let uid = unsafe { libc::getuid() };
            let target = format!("gui/{uid}/{}", existing.name);
            let subcmd = if enabled { "enable" } else { "disable" };
            let out = std::process::Command::new("launchctl")
                .args([subcmd, &target])
                .output()
                .map_err(|e| DomainError::Internal(format!("launchctl error: {e}")))?;
            if !out.status.success() {
                return Err(DomainError::Forbidden(
                    String::from_utf8_lossy(&out.stderr).trim().to_owned(),
                ));
            }
            return Ok(StartupAppItem { enabled, ..existing });
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = enabled;
            Err(DomainError::NotFound(existing.name))
        }
    }

    pub fn list_user_sessions(frame: &TelemetryFrame) -> Vec<WindowsUserSession> {
        let mut by_user: HashMap<String, Vec<WindowsUserProcessSummary>> = HashMap::new();
        for p in &frame.processes {
            let user = p.user.clone().unwrap_or_else(|| "root".into());
            by_user.entry(user).or_default().push(WindowsUserProcessSummary {
                pid: p.pid,
                name: p.name.clone(),
                cpu_pct: p.cpu_pct,
                memory_bytes: p.memory_bytes,
                is_protected: p.is_protected,
            });
        }
        let mut sessions: Vec<WindowsUserSession> = by_user
            .into_iter()
            .map(|(username, mut procs)| {
                procs.sort_by(|a, b| {
                    b.cpu_pct
                        .partial_cmp(&a.cpu_pct)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
                });
                let process_count = procs.len();
                let cpu_pct = procs.iter().map(|p| p.cpu_pct).sum();
                let memory_bytes = procs.iter().map(|p| p.memory_bytes).sum();
                procs.truncate(8);
                WindowsUserSession {
                    username,
                    session_id: Some(1),
                    session_state: "Active".into(),
                    process_count,
                    cpu_pct,
                    memory_bytes,
                    disk_bps: 0,
                    top_processes: procs,
                }
            })
            .collect();
        sessions.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes));
        sessions
    }

    pub fn list_windows_services() -> Result<Vec<WindowsServiceItem>, DomainError> {
        #[cfg(target_os = "linux")]
        {
            let units_out = std::process::Command::new("systemctl")
                .args([
                    "list-units",
                    "--type=service",
                    "--all",
                    "--no-pager",
                    "--no-legend",
                    "--plain",
                ])
                .output();
            let Ok(units) = units_out else {
                return Ok(Vec::new());
            };
            if !units.status.success() {
                return Ok(Vec::new());
            }
            let files_str = std::process::Command::new("systemctl")
                .args([
                    "list-unit-files",
                    "--type=service",
                    "--no-pager",
                    "--no-legend",
                    "--plain",
                ])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            return Ok(parse_linux_systemd_units(
                &String::from_utf8_lossy(&units.stdout),
                &files_str,
            ));
        }

        #[cfg(target_os = "macos")]
        {
            let out = std::process::Command::new("launchctl")
                .arg("list")
                .output();
            if let Ok(res) = out {
                if res.status.success() {
                    return Ok(parse_macos_launchctl_list(&String::from_utf8_lossy(&res.stdout)));
                }
            }
            return Ok(Vec::new());
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        Ok(Vec::new())
    }

    pub fn control_windows_service(
        name: &str,
        action: &str,
    ) -> Result<ServiceControlResult, DomainError> {
        let normalized_action = action.trim().to_ascii_lowercase();
        if !matches!(normalized_action.as_str(), "start" | "stop" | "restart") {
            return Err(DomainError::Validation(format!(
                "Aksi service tidak valid: {action} (harus start, stop, atau restart)"
            )));
        }

        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DomainError::Validation("Nama service wajib diisi".into()));
        }

        if normalized_action != "start" && is_hard_protected_service(trimmed) {
            return Err(DomainError::ProtectedProcess(format!(
                "Service inti {:?} '{}' dilindungi dari aksi {normalized_action}",
                OsFamily::default(),
                trimmed
            )));
        }

        #[cfg(target_os = "linux")]
        {
            let out = std::process::Command::new("systemctl")
                .args([normalized_action.as_str(), trimmed])
                .output()
                .map_err(|e| DomainError::Internal(format!("Gagal memanggil systemctl: {e}")))?;
            if !out.status.success() {
                let err_msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                return Err(DomainError::Forbidden(if err_msg.is_empty() {
                    "Butuh hak root / sudo untuk mengontrol service systemd".into()
                } else {
                    err_msg
                }));
            }
            let status = if normalized_action == "stop" {
                ServiceStatus::Stopped
            } else {
                ServiceStatus::Running
            };
            return Ok(ServiceControlResult {
                name: trimmed.to_owned(),
                action: normalized_action,
                status,
            });
        }

        #[cfg(target_os = "macos")]
        {
            let uid = unsafe { libc::getuid() };
            let target_gui = format!("gui/{uid}/{trimmed}");
            let out = match normalized_action.as_str() {
                "start" => std::process::Command::new("launchctl")
                    .args(["kickstart", &target_gui])
                    .output(),
                "restart" => std::process::Command::new("launchctl")
                    .args(["kickstart", "-k", &target_gui])
                    .output(),
                _ => std::process::Command::new("launchctl")
                    .args(["stop", trimmed])
                    .output(),
            }
            .map_err(|e| DomainError::Internal(format!("Gagal memanggil launchctl: {e}")))?;
            if !out.status.success() {
                let err_msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                return Err(DomainError::Forbidden(if err_msg.is_empty() {
                    "launchctl menolak aksi service ini".into()
                } else {
                    err_msg
                }));
            }
            let status = if normalized_action == "stop" {
                ServiceStatus::Stopped
            } else {
                ServiceStatus::Running
            };
            return Ok(ServiceControlResult {
                name: trimmed.to_owned(),
                action: normalized_action,
                status,
            });
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        Err(DomainError::Internal("Unsupported Unix service manager".into()))
    }

    pub fn elevate_self_priority_high() {
        unsafe {
            let _ = libc::setpriority(libc::PRIO_PROCESS, 0, -5);
        }
    }
}

pub use platform::{
    collect_process_details, control_windows_service, elevate_self_priority_high,
    list_startup_apps, list_user_sessions, list_windows_services, set_process_affinity,
    set_process_efficiency_mode, set_process_priority, set_process_suspended, toggle_startup_app,
};
