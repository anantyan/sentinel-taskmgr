use sentinel_taskmgr::application::ports::crypto_port::CryptoPort;
use sentinel_taskmgr::config::{AppConfig, CookieSecureMode};
use sentinel_taskmgr::domain::entities::system::{
    OsFamily, ServiceManagerKind, StartupManagerKind,
};
use sentinel_taskmgr::domain::entities::win32_control::{
    ProcessPriority, ServiceStartType, ServiceStatus, StartupScope,
};
#[cfg(unix)]
use sentinel_taskmgr::domain::errors::DomainError;
use sentinel_taskmgr::domain::policies::hard_whitelist::{
    is_hard_protected_process_for_os, is_hard_protected_service_for_os,
};
use sentinel_taskmgr::domain::repositories::{
    AuditRepository, AuthRepository, PcProfileRepository, WatchdogRepository,
};
use sentinel_taskmgr::infrastructure::database::sqlite_audit_repo::SqliteAuditRepository;
use sentinel_taskmgr::infrastructure::database::sqlite_auth_repo::SqliteAuthRepository;
use sentinel_taskmgr::infrastructure::database::sqlite_pc_repo::SqlitePcProfileRepository;
use sentinel_taskmgr::infrastructure::database::sqlite_pool::create_sqlite_pool;
use sentinel_taskmgr::infrastructure::database::sqlite_watchdog_repo::SqliteWatchdogRepository;
use sentinel_taskmgr::infrastructure::security::aes_gcm_adapter::AesGcmCryptoAdapter;
use sentinel_taskmgr::infrastructure::security::ed25519_jwt_adapter::Ed25519JwtAdapter;
use sentinel_taskmgr::infrastructure::system::remote_hub::{
    run_reverse_agent_loop, RemoteNodeHub,
};
use sentinel_taskmgr::infrastructure::system::telemetry_hub::TelemetryHub;
use sentinel_taskmgr::infrastructure::system::unix_parsers::{
    build_host_capabilities, classify_windows_variant, parse_linux_desktop_entry,
    parse_linux_meminfo, parse_linux_nvidia_smi, parse_linux_systemd_units,
    parse_macos_launchctl_list, parse_macos_launchd_plist, parse_macos_vm_stat,
    priority_to_unix_nice, unix_nice_to_priority,
};
use sentinel_taskmgr::infrastructure::system::watchdog_engine::WatchdogEngine;
use sentinel_taskmgr::infrastructure::system::win32_controls::{
    set_process_affinity, set_process_efficiency_mode, set_process_priority,
    set_process_suspended, ControlStateTracker,
};
#[cfg(windows)]
use sentinel_taskmgr::infrastructure::system::win32_perf::terminate_process_native;
#[cfg(unix)]
use sentinel_taskmgr::infrastructure::system::win32_perf::terminate_process_with_signal;
use sentinel_taskmgr::presentation::router::build_router;
use sentinel_taskmgr::presentation::state::AppState;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TEST_AES_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const TEST_HMAC_KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const TEST_ED_SEED: &str = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

/// Drop guard guaranteeing no spawned child processes ever leak even on assertion failure.
struct ChildCleanupGuard(Child);

impl ChildCleanupGuard {
    fn pid(&self) -> u32 {
        self.0.id()
    }

    fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        self.0.try_wait()
    }
}

impl Drop for ChildCleanupGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn test_layer2_windows_variants_and_cross_os_capabilities() {
    assert_eq!(
        classify_windows_variant("Windows 11 Pro", "10.0.22631"),
        ("Windows 11".to_owned(), true)
    );
    assert_eq!(
        classify_windows_variant("Windows 10 Enterprise", "10.0.19045"),
        ("Windows 10".to_owned(), true)
    );
    assert_eq!(
        classify_windows_variant("Windows 10", "10.0.15063"),
        ("Windows 10 (Legacy)".to_owned(), false)
    );
    assert_eq!(
        classify_windows_variant("Windows Server 2016 Standard", "10.0.14393"),
        ("Windows Server 2016".to_owned(), false)
    );
    assert_eq!(
        classify_windows_variant("Windows Server 2019 Datacenter", "10.0.17763"),
        ("Windows Server 2019".to_owned(), false)
    );
    assert_eq!(
        classify_windows_variant("Windows Server 2022 Standard", "10.0.20348"),
        ("Windows Server 2022".to_owned(), true)
    );
    assert_eq!(
        classify_windows_variant("Windows Server 2025 Datacenter", "10.0.26100"),
        ("Windows Server 2025".to_owned(), true)
    );

    let win11_caps =
        build_host_capabilities(OsFamily::Windows, "Windows 11", "10.0.26300", false, true, true);
    assert_eq!(win11_caps.os_family, OsFamily::Windows);
    assert_eq!(win11_caps.service_manager, ServiceManagerKind::Scm);
    assert_eq!(win11_caps.startup_manager, StartupManagerKind::Registry);
    assert_eq!(win11_caps.throttle_label, "EcoQoS");
    assert!(!win11_caps.supports_graceful_stop);
    assert!(win11_caps.supports_affinity);

    let win_srv19_caps = build_host_capabilities(
        OsFamily::Windows,
        "Windows Server 2019",
        "10.0.17763",
        true,
        false,
        true,
    );
    assert_eq!(win_srv19_caps.throttle_label, "Low Priority");

    let linux_user =
        build_host_capabilities(OsFamily::Linux, "Ubuntu", "24.04", false, true, true);
    assert_eq!(linux_user.os_family, OsFamily::Linux);
    assert_eq!(linux_user.service_manager, ServiceManagerKind::Systemd);
    assert_eq!(linux_user.startup_manager, StartupManagerKind::XdgSystemd);
    assert_eq!(linux_user.throttle_label, "Nice + Ionice");
    assert!(linux_user.supports_graceful_stop);
    assert!(linux_user.supports_affinity);
    assert!(!linux_user.supports_trim_ram);

    let linux_root = build_host_capabilities(OsFamily::Linux, "Debian", "12", true, false, true);
    assert!(linux_root.supports_trim_ram);
    assert!(!linux_root.supports_gpu_metrics);

    let mac_caps = build_host_capabilities(OsFamily::Macos, "macOS", "15.2 Sequoia", true, false, true);
    assert_eq!(mac_caps.os_family, OsFamily::Macos);
    assert_eq!(mac_caps.service_manager, ServiceManagerKind::Launchd);
    assert_eq!(mac_caps.startup_manager, StartupManagerKind::Launchagents);
    assert_eq!(mac_caps.throttle_label, "E-Core (taskpolicy)");
    assert!(mac_caps.supports_graceful_stop);
    assert!(!mac_caps.supports_affinity);

    for prio in [
        ProcessPriority::Idle,
        ProcessPriority::BelowNormal,
        ProcessPriority::Normal,
        ProcessPriority::AboveNormal,
        ProcessPriority::High,
    ] {
        let nice = priority_to_unix_nice(prio);
        assert_eq!(unix_nice_to_priority(nice), prio);
    }
}

#[test]
fn test_layer2_linux_and_macos_parsers_and_whitelists() {
    let meminfo = "\
MemTotal:       16384000 kB
MemFree:         2048000 kB
Buffers:          512000 kB
Cached:          4096000 kB
SReclaimable:     256000 kB
SUnreclaim:       128000 kB
CommitLimit:    24576000 kB
Committed_AS:    8192000 kB
";
    let parsed_mem = parse_linux_meminfo(meminfo);
    assert_eq!(parsed_mem.cached_bytes, (512_000 + 4_096_000) * 1024);
    assert_eq!(parsed_mem.committed_bytes, 8_192_000 * 1024);
    assert_eq!(parsed_mem.commit_limit_bytes, 24_576_000 * 1024);
    assert_eq!(parsed_mem.paged_pool_bytes, 256_000 * 1024);
    assert_eq!(parsed_mem.non_paged_pool_bytes, 128_000 * 1024);

    let list_units = "\
sshd.service             loaded active running OpenBSD Secure Shell server
systemd-journald.service loaded active running Journal Service
tailscaled.service       loaded active running Tailscale node agent
nginx.service            loaded active running A high performance web server
cron.service             loaded inactive dead  Regular background program processing daemon
";
    let list_unit_files = "\
sshd.service             enabled
systemd-journald.service static
tailscaled.service       enabled
nginx.service            enabled
cron.service             disabled
";
    let svcs = parse_linux_systemd_units(list_units, list_unit_files);
    assert_eq!(svcs.len(), 5);
    assert!(svcs.iter().find(|s| s.name == "sshd.service").unwrap().is_protected);
    assert!(svcs.iter().find(|s| s.name == "systemd-journald.service").unwrap().is_protected);
    assert!(svcs.iter().find(|s| s.name == "tailscaled.service").unwrap().is_protected);
    let nginx = svcs.iter().find(|s| s.name == "nginx.service").unwrap();
    assert!(!nginx.is_protected);
    assert_eq!(nginx.status, ServiceStatus::Running);
    assert_eq!(nginx.start_type, ServiceStartType::Auto);
    let cron = svcs.iter().find(|s| s.name == "cron.service").unwrap();
    assert_eq!(cron.status, ServiceStatus::Stopped);
    assert_eq!(cron.start_type, ServiceStartType::Disabled);

    let desktop_enabled = "\
[Desktop Entry]
Type=Application
Name=Sentinel Helper
Exec=/usr/local/bin/sentinel-helper --minimized
Hidden=false
X-GNOME-Autostart-enabled=true
";
    let parsed_dt = parse_linux_desktop_entry(
        desktop_enabled,
        "sentinel-helper.desktop",
        StartupScope::User,
        "/home/ops/.config/autostart/sentinel-helper.desktop",
    )
    .unwrap();
    assert!(parsed_dt.enabled);
    assert!(!parsed_dt.requires_elevation);
    assert_eq!(parsed_dt.name, "Sentinel Helper");

    let desktop_disabled = desktop_enabled.replace("Hidden=false", "Hidden=true");
    let parsed_dt_disabled = parse_linux_desktop_entry(
        &desktop_disabled,
        "sentinel-helper.desktop",
        StartupScope::System,
        "/etc/xdg/autostart/sentinel-helper.desktop",
    )
    .unwrap();
    assert!(!parsed_dt_disabled.enabled);
    assert!(parsed_dt_disabled.requires_elevation);

    let gpu = parse_linux_nvidia_smi("NVIDIA RTX 4090, 67, 8192\n").unwrap();
    assert_eq!(gpu.0, "NVIDIA RTX 4090");
    assert!((gpu.1 - 67.0).abs() < 0.01);
    assert_eq!(gpu.2, 8192 * 1024 * 1024);

    let vm_stat_arm = "\
Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages active:                             1000.
Pages inactive:                            500.
Pages wired down:                          250.
Pages occupied by compressor:              100.
File-backed pages:                         700.
";
    let mac_mem = parse_macos_vm_stat(vm_stat_arm);
    assert_eq!(mac_mem.committed_bytes, (1000 + 250 + 100) * 16384);
    assert_eq!(mac_mem.cached_bytes, 700 * 16384);
    assert_eq!(mac_mem.non_paged_pool_bytes, 250 * 16384);

    let vm_stat_intel = "\
Mach Virtual Memory Statistics: (page size of 4096 bytes)
Pages active:                              200.
Pages wired down:                          100.
";
    let mac_mem_intel = parse_macos_vm_stat(vm_stat_intel);
    assert_eq!(mac_mem_intel.committed_bytes, 300 * 4096);

    let launchctl_out = "\
PID\tStatus\tLabel
1\t0\tcom.apple.launchd
412\t0\tcom.apple.WindowServer
-\t0\tcom.example.worker
";
    let mac_jobs = parse_macos_launchctl_list(launchctl_out);
    assert_eq!(mac_jobs.len(), 3);
    assert!(mac_jobs.iter().find(|j| j.name == "com.apple.WindowServer").unwrap().is_protected);
    let worker = mac_jobs.iter().find(|j| j.name == "com.example.worker").unwrap();
    assert!(!worker.is_protected);
    assert_eq!(worker.status, ServiceStatus::Stopped);

    let plist_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.sentinel.taskmgr.agent</string>
    <key>ProgramArguments</key>
    <array>
        <string>/usr/local/bin/sentinel-taskmgr</string>
        <string>--agent-connect</string>
    </array>
    <key>Disabled</key>
    <true/>
</dict>
</plist>"#;
    let parsed_plist = parse_macos_launchd_plist(
        plist_xml,
        StartupScope::User,
        "/Users/ops/Library/LaunchAgents/com.sentinel.taskmgr.agent.plist",
    )
    .unwrap();
    assert_eq!(parsed_plist.name, "com.sentinel.taskmgr.agent");
    assert!(!parsed_plist.enabled);
    assert!(parsed_plist.command.contains("--agent-connect"));

    // OS-specific Hard Whitelist guarantees
    let self_pid = 99999;
    assert!(is_hard_protected_process_for_os(OsFamily::Windows, "lsass.exe", 700, self_pid));
    assert!(is_hard_protected_process_for_os(OsFamily::Windows, "winlogon.exe", 800, self_pid));
    assert!(!is_hard_protected_process_for_os(OsFamily::Windows, "notepad.exe", 1234, self_pid));

    assert!(is_hard_protected_process_for_os(OsFamily::Linux, "anything", 1, self_pid));
    assert!(is_hard_protected_process_for_os(OsFamily::Linux, "systemd-journald", 420, self_pid));
    assert!(is_hard_protected_process_for_os(OsFamily::Linux, "tailscaled", 555, self_pid));
    assert!(!is_hard_protected_process_for_os(OsFamily::Linux, "nginx", 2222, self_pid));

    assert!(is_hard_protected_process_for_os(OsFamily::Macos, "kernel_task", 0, self_pid));
    assert!(is_hard_protected_process_for_os(OsFamily::Macos, "WindowServer", 180, self_pid));
    assert!(is_hard_protected_process_for_os(OsFamily::Macos, "launchd", 1, self_pid));
    assert!(!is_hard_protected_process_for_os(OsFamily::Macos, "node", 3333, self_pid));

    assert!(is_hard_protected_service_for_os(OsFamily::Windows, "RpcSs"));
    assert!(is_hard_protected_service_for_os(OsFamily::Linux, "sshd.service"));
    assert!(is_hard_protected_service_for_os(OsFamily::Macos, "com.apple.securityd"));
}

#[test]
fn test_layer1a_live_kernel_child_process_lifecycle() {
    #[cfg(windows)]
    let child = Command::new("cmd")
        .args(["/C", "ping -n 30 127.0.0.1 >NUL"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn disposable Windows child");

    #[cfg(unix)]
    let child = Command::new("sleep")
        .arg("30")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn disposable Unix child");

    let mut guard = ChildCleanupGuard(child);
    let child_pid = guard.pid();
    let self_pid = std::process::id();
    let tracker = ControlStateTracker::default();

    // Give the kernel a brief moment to register child state before control calls
    std::thread::sleep(Duration::from_millis(120));

    // 1. Live Priority control & kernel readback
    let prio_res = set_process_priority(None, child_pid, "below_normal", self_pid)
        .expect("set_process_priority(below_normal) on disposable child");
    assert_eq!(prio_res.action, "priority");

    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            GetPriorityClass, OpenProcess, BELOW_NORMAL_PRIORITY_CLASS,
            PROCESS_QUERY_LIMITED_INFORMATION,
        };
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, child_pid);
        assert!(!handle.is_null(), "OpenProcess failed for child PID");
        let cls = GetPriorityClass(handle);
        CloseHandle(handle);
        assert_eq!(cls, BELOW_NORMAL_PRIORITY_CLASS);
    }

    #[cfg(unix)]
    unsafe {
        let nice_val = libc::getpriority(libc::PRIO_PROCESS, child_pid as libc::id_t);
        assert_eq!(nice_val, 10);
    }

    // 2. Live CPU Affinity control & kernel verification
    let affinity_res = set_process_affinity(None, child_pid, 0x1, self_pid);
    #[cfg(any(windows, target_os = "linux"))]
    {
        let aff = affinity_res.expect("set_process_affinity(0x1) on Windows/Linux");
        assert_eq!(aff.action, "affinity");
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Threading::{
                GetProcessAffinityMask, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            };
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, child_pid);
            assert!(!handle.is_null());
            let mut pmask: usize = 0;
            let mut smask: usize = 0;
            let ok = GetProcessAffinityMask(handle, &mut pmask, &mut smask);
            CloseHandle(handle);
            assert_ne!(ok, 0);
            assert_eq!(pmask, 1);
        }
    }
    #[cfg(target_os = "macos")]
    assert!(matches!(affinity_res, Err(DomainError::Validation(_))));

    // 3. Live Efficiency / Throttle & Suspend / Resume toggle
    set_process_efficiency_mode(None, child_pid, true, self_pid, &tracker)
        .expect("enable efficiency/throttle on child");
    let restore_res = set_process_efficiency_mode(None, child_pid, false, self_pid, &tracker);
    #[cfg(windows)]
    restore_res.expect("disable efficiency/throttle on Windows child");
    #[cfg(unix)]
    assert!(
        restore_res.is_ok() || matches!(restore_res, Err(DomainError::Forbidden(_))),
        "unexpected Unix efficiency restore result: {restore_res:?}"
    );

    set_process_suspended(None, child_pid, true, self_pid, &tracker)
        .expect("suspend disposable child");
    set_process_suspended(None, child_pid, false, self_pid, &tracker)
        .expect("resume disposable child");

    // 4. Live Termination (tree=true on Windows; SIGTERM/SIGKILL on Unix) & wait for OS exit
    #[cfg(windows)]
    let term_res =
        terminate_process_native(child_pid, true, self_pid).expect("terminate Windows child tree");
    #[cfg(unix)]
    let term_res = terminate_process_with_signal(child_pid, true, self_pid, Some("kill"))
        .expect("terminate Unix child tree");
    assert!(term_res.terminated_pids.contains(&child_pid));

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut exited = false;
    while Instant::now() < deadline {
        if guard.try_wait().expect("try_wait child").is_some() {
            exited = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(exited, "disposable child process did not exit within 3s");
}

#[tokio::test]
async fn test_layer1b_live_reverse_agent_hub_8tab_loopback() {
    let pool = create_sqlite_pool(None).await.unwrap();
    let crypto = Arc::new(AesGcmCryptoAdapter::new(TEST_AES_KEY, TEST_HMAC_KEY).unwrap());
    let jwt = Arc::new(Ed25519JwtAdapter::new(TEST_ED_SEED, "sentinel-taskmgr").unwrap());

    let auth_repo: Arc<dyn AuthRepository> = Arc::new(SqliteAuthRepository::new(pool.clone()));
    let pc_repo: Arc<dyn PcProfileRepository> =
        Arc::new(SqlitePcProfileRepository::new(pool.clone()));
    let audit_repo: Arc<dyn AuditRepository> = Arc::new(SqliteAuditRepository::new(pool.clone()));
    let watchdog_repo: Arc<dyn WatchdogRepository> =
        Arc::new(SqliteWatchdogRepository::new(pool.clone()));

    pc_repo
        .ensure_local_profile("HUB-HOST".into(), "Multi-OS".into(), "Test CPU".into())
        .await
        .unwrap();

    let hub_shutdown = Arc::new(AtomicBool::new(false));
    let telemetry = TelemetryHub::start(Arc::clone(&hub_shutdown));
    let remote_hub = RemoteNodeHub::new();
    let control_tracker = ControlStateTracker::default();
    let watchdog = WatchdogEngine::start(
        telemetry.clone(),
        Arc::clone(&watchdog_repo),
        Arc::clone(&audit_repo),
        control_tracker.clone(),
        Arc::clone(&hub_shutdown),
    );

    let config = AppConfig {
        bind: "127.0.0.1:0".into(),
        data_dir: PathBuf::from("./target/test-data-p6"),
        static_dir: PathBuf::from("./target/nonexistent-static"),
        cookie_secure: CookieSecureMode::Auto,
        cors_origin: None,
        aes_master_key: None,
        hmac_secret: None,
        ed25519_seed: None,
        agent_connect: None,
        agent_token: None,
        agent_name: None,
    };

    let state = AppState {
        db_pool: pool.clone(),
        crypto: crypto as Arc<dyn CryptoPort>,
        jwt,
        auth_repo,
        pc_repo,
        audit_repo,
        watchdog_repo,
        telemetry,
        remote_hub,
        control_tracker,
        watchdog,
        config,
        is_shutting_down: Arc::clone(&hub_shutdown),
    };

    let router = build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_http = format!("http://{addr}");
    let ws_hub_url = format!("ws://{addr}/api/v1/agent/ws");

    let server_shutdown = Arc::clone(&hub_shutdown);
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                while !server_shutdown.load(Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await;
    });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();

    // 1. Setup Admin & unlock PIN
    let setup_resp = client
        .post(format!("{base_http}/api/v1/auth/setup"))
        .json(&json!({
            "username": "ops",
            "password": "StrongPassword#2026",
            "action_pin": "2580"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(setup_resp.status().as_u16(), 201);
    let setup_json: Value = setup_resp.json().await.unwrap();
    let access_token = setup_json["access_token"].as_str().unwrap().to_owned();

    let unlock_resp = client
        .post(format!("{base_http}/api/v1/auth/unlock-actions"))
        .bearer_auth(&access_token)
        .json(&json!({ "pin": "2580" }))
        .send()
        .await
        .unwrap();
    assert!(unlock_resp.status().is_success());
    let unlock_json: Value = unlock_resp.json().await.unwrap();
    let action_token = unlock_json["action_token"].as_str().unwrap().to_owned();

    // 2. Create Reverse Agent profile & launch real WS agent loop
    let create_prof = client
        .post(format!("{base_http}/api/v1/profiles"))
        .bearer_auth(&access_token)
        .header("x-action-token", &action_token)
        .json(&json!({
            "name": "Loopback Remote Host",
            "mode": "reverse",
            "rustdesk_id": "998877665"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_prof.status().as_u16(), 201);
    let prof_json: Value = create_prof.json().await.unwrap();
    let rev_id = prof_json["profile"]["id"].as_str().unwrap().to_owned();
    let enrollment_token = prof_json["enrollment_token"].as_str().unwrap().to_owned();

    let agent_shutdown = Arc::new(AtomicBool::new(false));
    let agent_shutdown_clone = Arc::clone(&agent_shutdown);
    let agent_handle = tokio::spawn(async move {
        let _ = run_reverse_agent_loop(
            ws_hub_url,
            enrollment_token,
            Some("Loopback-Agent".into()),
            agent_shutdown_clone,
        )
        .await;
    });

    // 3. Poll until reverse agent is reported online
    let mut online = false;
    for _ in 0..40 {
        let list: Vec<Value> = client
            .get(format!("{base_http}/api/v1/profiles"))
            .bearer_auth(&access_token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if list
            .iter()
            .any(|p| p["id"].as_str() == Some(&rev_id) && p["is_online"].as_bool() == Some(true))
        {
            online = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    assert!(online, "Reverse WS agent never came online within 6s");

    // 4. Exercise all 8-tab ?pc_id=<rev_id> endpoints end-to-end through the real WS tunnel
    let overview: Value = client
        .get(format!("{base_http}/api/v1/system/overview?pc_id={rev_id}"))
        .bearer_auth(&access_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        overview["capabilities"]["os_variant"]
            .as_str()
            .map(|s| !s.is_empty())
            .unwrap_or(false),
        "overview missing capabilities.os_variant: {overview}"
    );

    let snap_payload: Value = client
        .get(format!("{base_http}/api/v1/telemetry/snapshot?pc_id={rev_id}"))
        .bearer_auth(&access_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(snap_payload["snapshot"]["pc_id"].as_str(), Some(rev_id.as_str()));

    let details_resp = client
        .get(format!("{base_http}/api/v1/details/processes?pc_id={rev_id}"))
        .bearer_auth(&access_token)
        .send()
        .await
        .unwrap();
    assert_eq!(details_resp.status().as_u16(), 200);
    let details_json: Value = details_resp.json().await.unwrap();
    assert!(
        details_json.as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "expected non-empty details list over reverse tunnel"
    );

    for path in [
        format!("/api/v1/startup?pc_id={rev_id}"),
        format!("/api/v1/users?pc_id={rev_id}"),
        format!("/api/v1/services?pc_id={rev_id}"),
    ] {
        let resp = client
            .get(format!("{base_http}{path}"))
            .bearer_auth(&access_token)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200, "failed GET {path}");
        let body: Value = resp.json().await.unwrap();
        assert!(body.is_array(), "expected JSON array from {path}, got: {body}");
    }

    let offenders_resp = client
        .get(format!("{base_http}/api/v1/kill-switch/offenders?pc_id={rev_id}"))
        .bearer_auth(&access_token)
        .send()
        .await
        .unwrap();
    assert_eq!(offenders_resp.status().as_u16(), 200);
    let offenders_body: Value = offenders_resp.json().await.unwrap();
    assert!(
        offenders_body["offenders"].is_array(),
        "expected offenders array, got: {offenders_body}"
    );

    agent_shutdown.store(true, Ordering::Release);
    hub_shutdown.store(true, Ordering::Release);
    let _ = tokio::time::timeout(Duration::from_secs(3), agent_handle).await;
    let _ = tokio::time::timeout(Duration::from_secs(3), server_handle).await;
}
