# DESIGN.md — Sentinel Task Manager (`sentinel-taskmgr`)

## 1. Design Philosophy: Adaptive Windows 11 Fluent UI (1:1 Task Manager)

`sentinel-taskmgr` brings the authentic **Windows 11 Home Task Manager** ergonomics, information density, and live telemetry clarity to any browser—scaling seamlessly from a full desktop workspace to a one-handed Android mobile emergency console without sacrificing clarity or browser RAM.

---

## 2. Color System (Fluent Dark Mica & Light Mica)

### Dark Mode (Default)
| Token | Hex | Role |
|---|---|---|
| `--win-bg` | `#202020` | Primary window Mica backdrop |
| `--win-surface` | `#272727` | Cards, panels, sticky headers, navigation rail |
| `--win-surface-elevated` | `#323232` | Hover states, dropdowns, modals, elevated controls |
| `--win-surface-subtle` | `#2B2B2B` | Subtle table stripes & alternating containers |
| `--win-border` | `#383838` | Crisp 1px Fluent stroke dividers |
| `--win-accent` | `#60CDFF` | Active navigation pill, primary telemetry chart, focus ring |
| `--win-accent-hover` | `#4CC2FF` | Interactive hover for primary Fluent accent |
| `--win-text-primary` | `#FFFFFF` | Headings, active process names, primary figures |
| `--win-text-secondary` | `#A6A6A6` | Column labels, units, metadata |

### Light Mode
| Token | Hex | Role |
|---|---|---|
| `--win-bg` | `#F3F3F3` | Primary window Mica backdrop |
| `--win-surface` | `#FFFFFF` | Cards, panels, tables, navigation rail |
| `--win-surface-elevated` | `#F9F9F9` | Hover & modal surfaces |
| `--win-surface-subtle` | `#F6F6F6` | Alternating rows & input fills |
| `--win-border` | `#E5E5E5` | 1px dividers |
| `--win-accent` | `#0067C0` | Fluent Cobalt accent |
| `--win-accent-hover` | `#005A9E` | Interactive hover |
| `--win-text-primary` | `#1A1A1A` | Primary text |
| `--win-text-secondary` | `#5F5F5F` | Secondary text |

### Windows 11 Heatmap Intensity & Safety Tokens
- **Heatmap Very Low (`< 5%`)**: `#FFF4CE` (Light) / `rgba(255, 244, 206, 0.10)` (Dark)
- **Heatmap Moderate (`5% - 25%`)**: `#FCE100` (Light) / `rgba(252, 225, 0, 0.22)` (Dark)
- **Heatmap High (`25% - 60%`)**: `#FFB900` (Light) / `rgba(255, 185, 0, 0.34)` (Dark)
- **Heatmap Critical (`> 60%`)**: `#D83B01` (Light) / `rgba(216, 59, 1, 0.44)` (Dark)
- **Semantic Status**: Success `#6CCB5F` / `#0F7B0F`, Warning `#FCE100` / `#9D5D00`, Danger `#FF99A4` / `#C42B1C`.

---

## 3. Typography & Telemetry Readability
- **UI Sans**: `@fontsource-variable/plus-jakarta-sans` (self-hosted, zero Google Fonts network dependency).
- **Monospace & Numerals**: `@fontsource-variable/geist-mono` for PIDs, ports, token badges, and timestamps.
- **Numeric Precision**: All CPU `%`, RAM `MB/GB`, Disk I/O, and Network throughput columns **MUST** enforce `font-variant-numeric: tabular-nums` so numbers never jitter vertically during 1-second updates.

---

## 4. Adaptive Breakpoints & Navigation Architecture

### Desktop (`>= 768px`) — 1:1 Windows 11 Task Manager
- **Top Title & Command Bar (`52px`)**:
  - Brand glyph + Window Title (`Sentinel Task Manager`).
  - Centered Fluent Search Input (`Type a name, publisher, or PID to search`).
  - Right Control Cluster: Active PC Switcher dropdown, Privilege Badge (`Admin` / `Standard`), Safety Lock / PIN Unlock pill (live countdown when unlocked), Theme Toggle (`Dark` / `Light`), and `Kill Switch` Panic shortcut.
- **Left Navigation Rail (`220px` expanded / `52px` collapsed)**:
  - Active item marked by a `3px` vertical Fluent pill (`--win-accent`) aligned to the left edge.
  - 7 primary Task Manager views + bottom-anchored `Settings`:
    1. `Processes`
    2. `Performance`
    3. `Startup apps`
    4. `Users`
    5. `Details`
    6. `Services`
    7. `Kill Switch`
    8. `Settings` (bottom-anchored)

### Mobile (`< 768px`) — Android Browser One-Handed Ergonomics
- **Compact Sticky Header**: Active PC Switcher pill + Safety Lock status button + 1-tap `Panic` icon + expandable search bar.
- **Fixed Bottom Navigation Bar (`>= 44px` tap targets)**:
  - `Processes`
  - `Performance`
  - `Kill Switch`
  - `More` (opens slide-up Fluent sheet with `Details`, `Services`, `Startup apps`, `Users`, `Settings`, and Theme toggle).

---

## 5. Performance & Browser RAM Budget
- **Target V8 JS Heap**: `< 40 MB` sustained even during live 1 Hz telemetry streaming.
- **DOM Virtualization**: Process and Details tables use `@tanstack/react-virtual` (max ~25 rendered row nodes regardless of 300+ OS processes).
- **60fps Telemetry Charts**: High-frequency Performance graphs use HTML5 `<canvas>` ring buffers rather than heavy SVG DOM recalculations.
- **Zero Sourcemaps in Production**: Built via Vite 6 with manual vendor chunking (`react-core`, `tanstack-suite`, `state-and-validation`).
