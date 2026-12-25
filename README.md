<div align="center">

# Sentinel Task Manager

**Self-hosted multi-OS remote Task Manager & 24/7 Kill-Switch Watchdog engine.**<br>
A single unified Rust + Axum binary serving a low-RAM React 19 desktop & mobile workspace<br>
over **Wi-Fi LAN** and **Tailscale**, with optional `rustdesk://` GUI launch.

<p>
  <img alt="Rust Axum 0.8" src="https://img.shields.io/badge/Rust-Axum%200.8%20%2B%20SQLx%200.8-b7410e?style=flat-square&logo=rust">
  <img alt="React 19 Vite" src="https://img.shields.io/badge/React%2019-Vite%20%2B%20Tailwind%204-2563eb?style=flat-square&logo=react&logoColor=white">
  <img alt="SQLite WAL" src="https://img.shields.io/badge/SQLite-WAL%20%2B%20FromRow-0f766e?style=flat-square&logo=sqlite&logoColor=white">
  <img alt="Cross-OS" src="https://img.shields.io/badge/OS-Windows%20%7C%20Linux%20%7C%20macOS-334155?style=flat-square">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-3a3a3a?style=flat-square">
  <br>
  <a href="https://github.com/anantyan/sentinel-taskmgr/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/anantyan/sentinel-taskmgr/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/anantyan/sentinel-taskmgr/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/anantyan/sentinel-taskmgr?style=flat-square"></a>
</p>

<p>
  <a href="#screenshots">Screenshots</a> ·
  <a href="#quick-start-1-command">Quick start</a> ·
  <a href="#testing-cli">Testing</a> ·
  <a href="#system-design--clean-architecture">System design</a> ·
  <a href="#modules">Modules</a> ·
  <a href="#multi-os-capabilities">Multi-OS</a> ·
  <a href="#security-model">Security</a>
</p>

</div>

---

## Screenshots

| Processes (Mica Dark · Live Heatmap) | Performance (12-Core Logical Sparklines) |
| :---: | :---: |
| ![Processes tab in Mica Dark theme showing 331 live grouped processes and resource heatmaps](docs/images/processes-dark.png) | ![Performance tab in Mica Dark theme showing 12 logical processor sparklines, RAM, Disk, Wi-Fi, and GPU](docs/images/performance-dark.png) |

| Kill Switch & 24/7 Watchdog Engine | Settings & Multi-PC Profiles (Mica Light) |
| :---: | :---: |
| ![Kill Switch tab showing active watchdog rules, protected whitelist, and emergency relief panel](docs/images/kill-switch-dark.png) | ![Settings tab in Mica Light theme showing local PC profile, SQLite-synced preferences, and Action PIN controls](docs/images/settings-light.png) |

---

## Highlights

<table>
  <tr>
    <td width="25%" valign="top">
      <h3>🦀 Single Unified Binary</h3>
      Pure Rust (<code>Axum 0.8</code>, <code>Tokio</code>, <code>SQLx 0.8</code> SQLite WAL, <code>sysinfo</code>) bundling the compiled React 19 SPA with zero external runtime dependencies.
    </td>
    <td width="25%" valign="top">
      <h3>⚡ Real-Time Streaming</h3>
      WebSocket telemetry with live update speed throttling (<code>High 0.5s</code>, <code>Normal 1s</code>, <code>Low 2s</code>, <code>Paused</code>), virtualized tables, and 60fps canvas sparklines.
    </td>
    <td width="25%" valign="top">
      <h3>🛡️ Graduated Kill Switch</h3>
      Autonomous watchdog rules (<code>Alert</code> → <code>Throttle</code> → <code>Suspend</code> → <code>Kill Tree</code>) with an Anti-BSOD core process &amp; service whitelist.
    </td>
    <td width="25%" valign="top">
      <h3>🌐 NAT-Safe Multi-PC</h3>
      Manage your local host plus remote Windows, Linux, or macOS machines via <b>Direct Pull</b> or outbound <b>Reverse WebSocket Agent</b> (<code>--agent-connect</code>).
    </td>
  </tr>
</table>

---

## System Design & Clean Architecture

Both backend and frontend follow strict layered boundaries with shared DTO contracts generated deterministically from Rust via **`ts-rs`**:

```mermaid
flowchart LR
  subgraph Client["Frontend SPA (React 19 + Vite + Tailwind v4)"]
    UI["Presentation<br/>8 Routes, TanStack Router/Virtual, Zustand v5"]
    Hooks["Application<br/>TanStack Query v5, WS Telemetry Stream"]
    GenTS["Domain<br/>ts-rs Generated DTOs & Allowlist Guards"]
    UI --> Hooks --> GenTS
  end

  subgraph Server["sentinel-taskmgr (Pure Rust + Axum 0.8)"]
    Pres["Presentation<br/>Thin HTTP/WS Handlers & Ed25519 JWT Guard"]
    App["Application<br/>Auth, Profile & Settings Use Cases + Ports"]
    Dom["Domain<br/>Entities, Errors, Anti-BSOD Hard Whitelist"]
    Infra["Infrastructure<br/>SQLx FromRow (SQLite WAL), AES-256-GCM,<br/>OS Probes & RemoteNodeHub"]
    Pres --> App --> Dom
    Infra -.-> App
  end

  Agent["Remote PC Agent<br/>--agent-connect (Outbound WS)"]

  Client -- "HTTP REST / WebSocket" --> Pres
  Agent -- "Reverse WS + Token Auth" --> Pres
```

### Layer Responsibilities

- **`backend-rust/src/domain/`**: Core entities (`pc_profile`, `auth`, `telemetry`, `watchdog`, `win32_control`), repository traits, domain errors, and `hard_whitelist` safety policies — zero HTTP or database imports.
- **`backend-rust/src/application/`**: Ports (`CryptoPort`, `JwtPort`, `NodePort`) and focused use-case modules (`auth_use_cases.rs`, `profile_use_cases.rs`, `settings_use_cases.rs`).
- **`backend-rust/src/infrastructure/`**: Typed `#[derive(sqlx::FromRow)]` SQLite WAL repositories (`sqlite_pc_repo.rs`, `sqlite_auth_repo.rs`, `sqlite_watchdog_repo.rs`, `sqlite_audit_repo.rs`), `AES-256-GCM` + `HMAC-SHA256` blind indexing, `Ed25519` JWT, cross-OS probes, and `RemoteNodeHub`.
- **`backend-rust/src/presentation/`**: Thin Axum route adapters, JWT / Action PIN extractors, WebSocket handlers, and static SPA fallback.
- **Cross-Language DTO Parity (`ts-rs`)**: `cargo test` runs `export_ts_bindings` to keep `frontend-web/src/domain/generated/` strictly synchronized with Rust structs (`ConnectionMode`, `PcProfile`, `AppPreferences`, `UpdatePreferencesRequest`, profile request/response payloads).

---

## Modules

| # | Route | Purpose |
| :--- | :--- | :--- |
| 1 | `/processes` | Grouped (`Apps` / `Background` / `System`) or flat tree, live CPU/RAM/Disk/Network/GPU heatmap, search, sort, `End task` / `End tree`. |
| 2 | `/performance` | Canvas sparklines for CPU (overall & per-core), Memory (+ **Trim Working Sets**), Disk, Network (RX/TX), and GPU. |
| 3 | `/startup` | Inspect and toggle startup items (`HKCU`/`HKLM`, XDG/systemd, or `LaunchAgents`). |
| 4 | `/users` | Active OS user sessions and per-user resource rollup. |
| 5 | `/details` | Flat PID table with Priority, CPU Affinity bitmask, Efficiency / Throttle Mode, Suspend/Resume, and End Process Tree. |
| 6 | `/services` | Service control (`Start` / `Stop` / `Restart`) with core system service protection. |
| 7 | `/kill-switch` | 24/7 Watchdog rules, Emergency Relief (Panic) modal, custom whitelist, and spike/audit timeline. |
| 8 | `/settings` | Multi-PC profile CRUD (`Local`, `Direct Pull`, `Reverse Agent`), connectivity test, `rustdesk://<id>` deep-link, Action PIN rotation, and SQLite-persisted preferences (`default_start_page`, `update_speed`, `theme`). |

### Preference Persistence & Hydration

User preferences are stored in SQLite (`app_settings` table via `GET`/`PUT /api/v1/settings`):

- **`default_start_page`**: Redirects `/` and post-login `/auth` directly to the saved allowlisted route (fallback: `/processes`).
- **`update_speed`**: Hydrated on shell mount so WebSocket telemetry immediately honors `high`, `normal`, `low`, or `paused` on any tab.
- **`theme`**: Cached in `localStorage["sentinel.theme"]` for zero-flash initial paint and synced with SQLite across reloads and devices (`dark` / `light`).

---

## Multi-OS Capabilities

| Platform | Variant / Init System | Termination & Throttle | Services & Startup Scope |
| :--- | :--- | :--- | :--- |
| **Windows 11 & 10 (1709+)** | Win32 API + `SCM` + Registry | `End task`, `EcoQoS` | `Windows SCM` + `HKCU`/`HKLM` |
| **Windows 10 Legacy & Server 2016–2025** | Auto Build Fallback | `Low Priority` (<16299) / `EcoQoS` | `Windows SCM` + `HKCU`/`HKLM` |
| **Linux (`x86_64` / `arm64`)** | `/proc` + `systemd` + XDG | `SIGTERM` / `SIGKILL`, `Nice + Ionice`, Drop Page Cache (root) | `systemctl` + `~/.config/autostart` / `/etc/xdg/autostart` |
| **macOS (Apple Silicon & Intel)** | Darwin `vm_stat` + `launchd` | `SIGTERM` / `SIGKILL`, `E-Core (taskpolicy)`, Purge Memory (root) *(Affinity disabled)* | `launchctl` + `LaunchAgents` / `LaunchDaemons` |

---

## Quick Start (1 Command)

No complicated CLI flags, no manual `Set-ExecutionPolicy`, and no separate setup scripts.

> **Prerequisite (first build from source only):** Install [Node.js 22+](https://nodejs.org) and [Rust](https://rustup.rs). Everything else (`npm ci`, production build, OS firewall permission, and opening your browser) is handled automatically. Prebuilt archives for Windows, Linux, and macOS are published on [GitHub Releases](https://github.com/anantyan/sentinel-taskmgr/releases) when tagged.

### Windows (10 / 11 / Server)

Double-click **`start.bat`** in File Explorer, or run one command:

```powershell
.\start.bat
```

- Automatically requests Administrator permission (for Windows Firewall `TCP 9470` and full Services/Startup controls). If you click **No** on the UAC prompt, it still starts cleanly in Standard mode.
- Automatically builds the app on first run, detects your Local / Wi-Fi LAN / Tailscale URLs, and opens `http://127.0.0.1:9470` in your browser.
- Want it to start automatically when Windows logs in? Run `.\start.bat -InstallStartup`.

### macOS & Linux

```bash
./start.sh
```

- Automatically builds on first run, checks firewall settings (`ufw` hint/allow on Linux), prints your Local / LAN / Tailscale URLs, and opens the browser.
- Want it installed as a background service (`systemd` / `launchd`)? Run `./start.sh --install`.

---

## Testing CLI

One simple command for developers and contributors — automatically installs missing `frontend-web/node_modules` and prints a clear `PASS` / `FAIL` summary.

| Goal | Windows | macOS / Linux | What it runs |
| :--- | :--- | :--- | :--- |
| **Everything (BE + FE)** | `.\test.bat` | `./test.sh` | Backend + Frontend checks & tests |
| **Backend only** | `.\test.bat be` | `./test.sh be` | `cargo check --all-targets` + `cargo test` (syncs `ts-rs` DTOs) |
| **Frontend only** | `.\test.bat fe` | `./test.sh fe` | TypeScript (`tsc`) + Biome + Vitest + Vite build |
| **End-to-End** | `.\test.bat e2e` | `./test.sh e2e` | Playwright browser suite |

---

<details>
<summary><b>Advanced Configuration</b> (Reverse Agent, Docker, Local Dev, Runtime Flags)</summary>

### Connect a Remote PC via Reverse WebSocket Agent (NAT-Safe)

1. Open **Settings** → **Add Remote PC** → choose **Reverse WebSocket Agent**.
2. Copy the generated enrollment command and run it on the secondary machine:

```powershell
.\backend-rust\target\release\sentinel-taskmgr.exe `
  --agent-connect ws://<HUB-LAN-OR-TAILSCALE-IP>:9470/api/v1/agent/ws `
  --agent-token <ENROLLMENT-TOKEN>
```

### Linux (`systemd`), macOS (`launchd`), or Docker

```bash
# Linux — Hub or Reverse Agent
sudo ./scripts/install-linux.sh --role hub --port 9470
sudo ./scripts/install-linux.sh --role agent --hub-url ws://<HUB-TAILSCALE-IP>:9470/api/v1/agent/ws --token <TOKEN>

# macOS — LaunchAgent or --system LaunchDaemon
./scripts/install-macos.sh --role hub --port 9470
./scripts/install-macos.sh --role agent --hub-url ws://<HUB-TAILSCALE-IP>:9470/api/v1/agent/ws --token <TOKEN>

# Docker
docker build -t sentinel-taskmgr .
docker run -d --name sentinel -p 9470:9470 -v sentinel-data:/data sentinel-taskmgr
```

### Local Development Mode (Hot Reload)

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\start-dev.ps1
```

### Launcher Options

- **Windows (`.\start.bat`)**: `-Port 9480`, `-InstallStartup`, `-Rebuild`, `-NoElevate`, `-NoOpen`, `-Help`
- **macOS / Linux (`./start.sh`)**: `--port 9480`, `--install`, `--rebuild`, `--no-open`, `--no-sudo`, `--help`

### Runtime Flags (Binary)

| Flag | Env Var | Default | Description |
| :--- | :--- | :--- | :--- |
| `--bind` | `SENTINEL_BIND` | `0.0.0.0:9470` | HTTP/WebSocket listen address. |
| `--data-dir` | `SENTINEL_DATA_DIR` | `./data` | SQLite WAL database (`sentinel.db`) and `keys.json` directory. |
| `--static-dir` | `SENTINEL_STATIC_DIR` | `./static-web` | Compiled static SPA directory. |
| `--cookie-secure` | `COOKIE_SECURE` | `auto` | Refresh cookie `Secure` policy (`auto`, `true`, `false`). |
| `--agent-connect` | `SENTINEL_AGENT_CONNECT` | — | Outbound Reverse WebSocket URL when running in agent mode. |
| `--agent-token` | `SENTINEL_AGENT_TOKEN` | — | Enrollment token for authenticating a Reverse Agent. |

</details>

---

## Security Model

- **Authentication**: Asymmetric `Ed25519` (`EdDSA`) JWT access tokens paired with `HttpOnly` rotating refresh cookies.
- **Credential Hashing**: `Argon2id` (`m=65536, t=3, p=4`) for admin passwords and the Action PIN.
- **Action PIN Safety Lock**: Destructive actions (process termination, profile edits/deletes, token rotation, service controls) require a 5-minute unlocked `X-Action-Token`.
- **Secrets at Rest**: Remote agent tokens are encrypted with `AES-256-GCM` using per-profile AAD (`pc_profiles:{id}:token`) and indexed with `HMAC-SHA256` blind indexes.
- **Anti-BSOD Guardrails**: Core OS processes and critical services are protected by a hard-coded whitelist before any manual or watchdog action runs.
- **Safe Redirect Allowlist**: `default_start_page` is validated against an explicit internal route allowlist in both Rust and TypeScript.

CI runs across `ubuntu-latest`, `windows-latest`, and `macos-latest` via [`.github/workflows/ci.yml`](.github/workflows/ci.yml). Releases are built and published via [`.github/workflows/release.yml`](.github/workflows/release.yml).

## License

Licensed under the [MIT License](LICENSE).
