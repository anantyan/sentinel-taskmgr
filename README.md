# Sentinel Task Manager (`sentinel-taskmgr`)

[![CI — Unit & Integration Tests](https://github.com/anantyan/sentinel-taskmgr/actions/workflows/ci-multi-os.yml/badge.svg)](https://github.com/anantyan/sentinel-taskmgr/actions/workflows/ci-multi-os.yml)

Self-hosted **Multi-OS Remote Task Manager** (**Windows 10/11 & Server 2016–2025 + Linux `systemd` + macOS `launchd`**) & **24/7 Kill-Switch Watchdog Engine**, engineered as a single unified Rust Axum binary serving a static **Ultra-Low Browser RAM React 19** workspace—usable from Desktop browsers or an Android phone over **Wi-Fi LAN** and **Tailscale** (+ optional `rustdesk://` GUI launcher).

---

## Architecture Overview

```text
  [ Desktop Browser / Android Chrome (LAN or Tailscale HTTPS) ]
                               │
                               ▼ HTTPS / WSS / HTTP
  ┌─────────────────────────────────────────────────────────────────────┐
  │            sentinel-taskmgr.exe (Pure Rust + Axum Binary)           │
  │                                                                     │
  │  Layer 4 (Presentation) : Axum REST/WS + Ed25519 JWT + Static SPA   │
  │  Layer 2 (Application)  : Auth, PIN Safety Lock, Watchdog UseCases  │
  │  Layer 1 (Domain)       : Entities, Ports, Anti-BSOD Hard Whitelist │
  │  Layer 3 (Infrastructure): SQLite WAL (SQLx), AES-256-GCM, Argon2id │
  │                           Win32 Probe / sysinfo / Process Control   │
  │                           RemoteNodeHub (Direct Pull + Reverse WS)  │
  └─────────────────────────────────────────────────────────────────────┘
            ▲ Outbound Reverse WS (`--agent-connect`) or ▼ Direct Pull
  ┌─────────────────────────────────────────────────────────────────────┐
  │            Secondary / Remote Windows PC (`sentinel-taskmgr.exe`)   │
  └─────────────────────────────────────────────────────────────────────┘
```

### Tech Stack
- **Backend & Agent**: Pure Rust (`Axum 0.8`, `Tokio`, `SQLx` SQLite WAL, `sysinfo`, `windows-sys`, `reqwest` + `tokio-tungstenite` via Windows `native-tls`) — compiles cleanly on `x86_64-pc-windows-gnu` with zero MSVC/`ring` dependencies.
- **Cryptography**: `Argon2id` (`m=65536, t=3, p=4`), `AES-256-GCM` with AAD, `HMAC-SHA256` blind indexing, pure-Rust `Ed25519` (`EdDSA`) asymmetric JWT + `HttpOnly` refresh cookie + 5-minute Action PIN lock.
- **Frontend**: `React 19`, `Vite 6`, `TypeScript` (Strict), `Tailwind CSS v4`, `TanStack Router`, `TanStack Query v5`, `TanStack Virtual`, `Zustand v5`, `React Hook Form`, `Zod`, `@phosphor-icons/react`, self-hosted `@fontsource-variable` fonts.
- **QA & Clinical Verification (4-Layer Suite)**:
  - Layer 1: Live OS Kernel Child-Process Lifecycle + Live Reverse WebSocket Agent <-> Hub 8-tab loopback (`cargo test`)
  - Layer 2: Cross-OS Pure-Rust Parsers, Windows Variant Classifier, Capabilities & Hard-Whitelist policies
  - Layer 3: Multi-OS Playwright E2E + Responsive Geometry (`1440×900` & `390×844`) + CDP V8 JS Heap Audit
  - Layer 4: GitHub Actions CI ([ci-multi-os.yml](.github/workflows/ci-multi-os.yml)) — Frontend Unit Tests (`Vitest` + `Biome` + `tsc`) + Multi-OS Rust Unit & Integration Tests (`windows-latest`, `ubuntu-latest`, `macos-latest`)

---

## Multi-OS Support & Adaptive Capabilities (`HostCapabilities`)

| Platform | Variant / Init System | Termination & Throttle | Services & Startup Scope |
| :--- | :--- | :--- | :--- |
| **Windows 11 & 10 (1709+)** | Win32 API + `SCM` + Registry | `End task`, `EcoQoS` | `Windows SCM` + `HKCU`/`HKLM` |
| **Windows 10 Legacy & Server 2016–2025** | Auto Build Fallback (`Server 2016–2025`) | `Low Priority (fallback)` (<16299) / `EcoQoS` | `Windows SCM` + `HKCU`/`HKLM` |
| **Linux (`x86_64` / `arm64`)** | `/proc` + `systemd` + XDG | `Stop (SIGTERM)` / `Force Kill (SIGKILL)`, `Nice + Ionice`, `Drop Page Cache (root)` | `systemctl` + `~/.config/autostart` / `/etc/xdg/autostart` |
| **macOS (Apple Silicon & Intel)** | Darwin `vm_stat` + `launchd` | `Stop (SIGTERM)` / `Force Kill (SIGKILL)`, `E-Core (taskpolicy)`, `Purge Memory (root)` *(Affinity cleanly disabled)* | `launchctl` + `LaunchAgents` / `LaunchDaemons` |

---

## 8 Task Manager Pages (1:1 Windows 11 Parity)

1. **Processes**: Grouped (`Apps` / `Background` / `Windows`) or Flat tree, real-time CPU/Memory/Disk/Network/GPU heatmap, search/sort, `End task` / `End tree` with Anti-BSOD protection.
2. **Performance**: 60fps HTML5 `<canvas>` graphs for CPU (`Overall` + all logical processors), Memory (+ **Trim Working Sets**), Disk, Network (RX/TX), and GPU.
3. **Startup apps**: View & toggle `HKCU`/`HKLM` `StartupApproved\Run` Windows Registry entries.
4. **Users**: Live Windows WTS sessions & per-user resource rollup.
5. **Details**: Flat PID table with **Priority**, **CPU Affinity** bitmask dialog, **Efficiency Mode (EcoQoS)**, **Suspend/Resume**, and **End Process Tree**.
6. **Services**: Windows Service Control Manager (`Start`/`Stop`/`Restart`) with 27 protected Core Windows Services.
7. **Kill Switch**: 24/7 autonomous Watchdog (`Alert` -> `EcoQoS` -> `Suspend` -> `Kill Tree`), **Emergency Relief (Panic)** modal, Custom Whitelist, and Spike/Audit Timeline.
8. **Settings**: Multi-PC profile CRUD (`Local`, `Direct Pull`, `Reverse WebSocket Agent`), Latency/Connection Test, `rustdesk://<id>` launcher, Theme (`Dark`/`Light`), Update Speed, Default Page, & Action PIN update.

---

## Production Build & Self-Hosting on Windows 11

> **Note:** On a fresh Windows 11 Home install, allow local PowerShell scripts once if needed:
> `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`

### 1. Build Unified Release Binary
```powershell
.\scripts\build-release.ps1
```
Produces `backend-rust\target\release\sentinel-taskmgr.exe` bundled with the minified Vite SPA in `backend-rust\static-web\`.

### 2. Configure Firewall, LAN/Tailscale URLs, & Startup Task
```powershell
# Open Windows Firewall TCP 9470 (Run in Elevated PowerShell) + inspect LAN/Tailscale URLs
.\scripts\setup-windows-host.ps1

# Optional: auto-start at Windows logon (add -RunElevated for Services/HKLM write control)
.\scripts\setup-windows-host.ps1 -InstallStartupTask -RunElevated
```

### 3. Connect a Secondary Remote PC via Reverse WebSocket Agent (NAT-safe)
1. Open **Settings** -> **Add Remote PC** -> select **Reverse WebSocket Agent**.
2. Copy the generated enrollment token / command and run on the secondary PC:
```powershell
.\sentinel-taskmgr.exe --agent-connect ws://<HUB-LAN-OR-TAILSCALE-IP>:9470/api/v1/agent/ws --agent-token <TOKEN>
```
3. Switch active PCs anytime from the Top Bar selector.

---

### 4. Self-Hosting on Linux (`systemd`), macOS (`launchd`), or Docker
```bash
# Linux (Ubuntu / Debian / RHEL / Arch) — Hub or Reverse Agent
sudo ./scripts/install-linux.sh --role hub --port 9470
# Or connect secondary Linux server back to your Windows Hub behind NAT:
sudo ./scripts/install-linux.sh --role agent --hub-url ws://<HUB-TAILSCALE-IP>:9470/api/v1/agent/ws --token <TOKEN>

# macOS (Apple Silicon / Intel) — User LaunchAgent or --system LaunchDaemon
./scripts/install-macos.sh --role hub --port 9470
./scripts/install-macos.sh --role agent --hub-url ws://<HUB-TAILSCALE-IP>:9470/api/v1/agent/ws --token <TOKEN>

# Docker (Linux Hub container)
docker build -t sentinel-taskmgr .
docker run -d --name sentinel -p 9470:9470 -v sentinel-data:/data sentinel-taskmgr
```

---

## Running Verification Suites
```powershell
# Backend (Phases 1-6 unit, kernel child-process, reverse WS loopback & parser tests)
cd backend-rust; cargo test; cargo check --all-targets

# Frontend (Biome + TypeScript + Vitest + Vite build)
cd ..\frontend-web; npm run format; npm run typecheck; npm run check; npm run test; npm run build

# Clinical Playwright E2E + Multi-OS UI + Responsive Geometry + CDP V8 Heap Audit
npm run test:e2e
```
