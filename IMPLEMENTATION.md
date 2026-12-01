# IMPLEMENTATION.md — 5-Phase Execution Roadmap

`sentinel-taskmgr` is built as a **single unified Rust Axum binary** (`Hub + Local Windows 11 Agent + Static React 19 SPA`) backed by **SQLite (WAL)**, **Pure-Rust Cryptography**, and an **Ultra-Low Browser RAM React 19 + Vite 6 + TanStack + Zustand v5** frontend.

---

## Phase 1 — Clean Architecture Monorepo, Crypto/Auth/PIN, SQLite WAL & Adaptive Fluent Shell (Completed)
- **Goal**: Establish the production-grade 4-layer Clean Architecture across `backend-rust` and `frontend-web`, security primitives, Windows 11 host elevation/hardware detection, and the 1:1 adaptive Task Manager UI shell.
- **Deliverables**:
  - Pure-Rust cryptography (`Argon2id`, `AES-256-GCM` with AAD, `HMAC-SHA256` blind index, `Ed25519` RFC 8037 `EdDSA` JWT) compiled cleanly on `x86_64-pc-windows-gnu`.
  - SQLite (`sqlx` WAL mode) schema covering `admin_users`, `refresh_tokens`, `pc_profiles`, `watchdog_rules`, `custom_whitelist`, `audit_logs`, `spike_events`, and `app_settings`.
  - Immutable domain-level Hard-Locked System Process Whitelist (anti-BSOD protection).
  - Real Windows 11 `local_probe` reading CPU brand, cores/logical processors, total RAM, uptime, LAN/Tailscale IPv4 addresses, and Win32 `TokenElevation` privilege status.
  - Adaptive Windows 11 Fluent React 19 SPA with Setup Wizard, Login, 5-minute Action PIN Safety Lock, Active PC Switcher, and all 8 Task Manager routes.
  - Comprehensive Rust unit + Axum/SQLite HTTP integration tests and Frontend Vitest suite.

---

## Phase 2 — Real-Time Telemetry Collector, WebSocket Hub, 1:1 Processes & Performance Tabs (Completed)
- **Goal**: Stream live 1-second OS telemetry from the local Windows host over WebSockets to the UI.
- **Deliverables**:
  - Background Tokio telemetry collector (process tree grouping, parent-child hierarchy, per-core CPU load, committed/cached RAM, Disk & Network throughput, GPU utilization).
  - Authenticated WebSocket endpoint with backpressure-safe ring-buffer broadcast.
  - **Processes Tab**: Virtualized 1:1 process tree (`Apps`, `Background processes`, `Windows processes`) with color-coded heatmap cells and instant search/sort.
  - **Performance Tab**: Interactive 60fps HTML5 `<canvas>` graphs for CPU (Overall + 12 Logical Processors), Memory (In Use / Available / Committed / Cached + **Trim Working Set** button), Disk, Network, and GPU.

---

## Phase 3 — Native Win32 Control Engine (Details, Startup Apps, Users, Services) (Completed)
- **Goal**: Implement safe remote Win32 process, registry, session, and service execution gated by `ActionUnlocked` PIN + Anti-BSOD whitelist.
- **Deliverables**:
  - **Details Tab**: Flat PID table with Set Priority (`Realtime` down to `Idle`), Set CPU Affinity bitmask modal, Windows 11 **Efficiency Mode (EcoQoS)** toggle, Suspend/Resume threads, and End Process / End Process Tree.
  - **Startup Apps Tab**: Read & toggle Windows Registry Run keys (`HKCU`/`HKLM`) with UAC elevation awareness.
  - **Users Tab**: Active logged-in Windows user sessions and per-user resource rollup.
  - **Services Tab**: Windows Service Control Manager (`Start`, `Stop`, `Restart`, status & startup type) with protected service guards.

---

## Phase 4 — 24/7 Kill Switch, Graduated Relief Watchdog & Audit Trail (Completed)
- **Goal**: Protect the PC automatically even when no browser is open, and provide 1-tap emergency recovery from mobile.
- **Deliverables**:
  - Persistent high-priority Tokio watchdog loop evaluating `watchdog_rules` from SQLite (`process_cpu`, `process_ram_mb`, `total_cpu`, `total_ram_pct`) over sustained `duration_secs` with `cooldown_secs`.
  - **Graduated Relief Escalation**: `Alert` -> `EcoQoS / Lower Priority` -> `Suspend` -> `Kill Process Tree` + RAM Trim.
  - **Emergency Relief Panic Modal**: 1-tap interactive triage listing top non-system offenders for instant batch throttle or kill.
  - **Custom Whitelist & Audit Log**: Manage safe-listed apps per PC and inspect tamper-evident spike/action history.

---

## Phase 5 — Multi-PC Switching, Reverse WebSocket Agent & Windows 11 Self-Host Tooling (Completed)
- **Goal**: Control multiple Windows/Linux PCs seamlessly from Settings -> Profile Switcher across Wi-Fi LAN and Tailscale.
- **Deliverables**:
  - Direct Pull Proxy mode (hub connects to remote `sentinel-taskmgr` instances using `AES-256-GCM` decrypted tokens).
  - Reverse WebSocket Agent mode (`sentinel-taskmgr.exe --agent-connect ws://... --agent-token ...`) for PCs behind NAT/CGNAT with outbound `tokio-tungstenite` telemetry + remote command dispatch.
  - Optional `rustdesk://<id>` deep-link launcher per PC profile, Action PIN change flow, and persistent preferences (`app_settings`).
  - Clinical UI spacing/padding harmonization (`dialog { margin: 0; }`, symmetric shell padding, mobile 5-tile strip & bottom-nav clearance).
  - Windows 11 self-host PowerShell scripts (`build-release.ps1`, `setup-windows-host.ps1`, `start-dev.ps1`).
  - Clinical Playwright E2E + responsive overflow geometry + CDP V8 Heap memory audit (`< 45 MB` & delta `< 12 MB`).

---

## Phase 6 — Multi-OS Support (Linux, macOS, Windows 10/11 & Server 2016–2025) & 4-Layer Clinical Suite (Completed)
- **Goal**: Expand `sentinel-taskmgr` into a cross-platform Hub & Remote Agent across Windows 10/11/Server 2016–2025, Linux (`systemd`), and macOS (`launchd`) with full 8-tab `?pc_id=` RPC parity and adaptive capabilities UI.
- **Deliverables**:
  - `HostCapabilities` & `classify_windows_variant` (`Windows 11`, `Windows 10`, `Windows 10 (Legacy)`, `Windows Server 2016–2025`) with dynamic `GetProcAddress("SetProcessInformation")` EcoQoS + `BELOW_NORMAL_PRIORITY_CLASS` fallback on Windows and Unix `#[cfg(unix)]` native backends (`libc::kill`, `setpriority`, `sched_setaffinity`, `taskpolicy`, `systemctl`, `launchctl`, XDG `.desktop`, `.plist`).
  - Full 8-tab `?pc_id=` RPC forwarding across Local, Direct Pull Proxy (`proxy_direct_get/post`), and Reverse WebSocket Agent (`overview`, `details`, `priority`, `affinity`, `efficiency`, `suspend`, `startup`, `users`, `services`, `terminate`, `trim_ram`, `panic`).
  - Adaptive Capability-Driven UI (`SIGTERM`/`SIGKILL` on Unix, dynamic throttle labels, macOS disabled CPU Affinity badge, XDG/LaunchAgents scopes, RAM cache purge labels).
  - Native installers (`scripts/install-linux.sh`, `scripts/install-macos.sh`, updated `scripts/setup-windows-host.ps1`), multi-stage `Dockerfile`, and `.github/workflows/ci-multi-os.yml` matrix (`windows-latest`, `ubuntu-latest`, `macos-latest`).
  - 4-Layer Clinical Verification (`phase6_clinical_cross_os_test.rs`, `multi-os-adaptive-ui.test.tsx`, `sentinel-multi-os.spec.ts`).
