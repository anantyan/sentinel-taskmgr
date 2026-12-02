export type ProcessCategory = "app" | "background" | "windows";
export type ProcessRuntimeStatus = "running" | "suspended" | "efficiency" | "unknown";

export interface ProcessItem {
  pid: number;
  parent_pid: number | null;
  name: string;
  category: ProcessCategory;
  status: ProcessRuntimeStatus;
  cpu_pct: number;
  memory_bytes: number;
  disk_read_bps: number;
  disk_write_bps: number;
  exe_path: string | null;
  user: string | null;
  is_protected: boolean;
}

export interface CpuTelemetry {
  brand: string;
  total_usage_pct: number;
  per_core_usage_pct: number[];
  frequency_mhz: number;
  base_frequency_mhz: number;
  physical_cores: number;
  logical_processors: number;
  process_count: number;
  thread_count: number;
  handle_count: number;
  uptime_seconds: number;
}

export interface MemoryTelemetry {
  total_bytes: number;
  used_bytes: number;
  available_bytes: number;
  usage_pct: number;
  committed_bytes: number;
  commit_limit_bytes: number;
  cached_bytes: number;
  paged_pool_bytes: number;
  non_paged_pool_bytes: number;
}

export interface DiskTelemetry {
  name: string;
  mount_point: string;
  file_system: string;
  disk_kind: string;
  total_bytes: number;
  available_bytes: number;
  read_bytes_per_sec: number;
  write_bytes_per_sec: number;
  active_time_pct: number;
}

export type NetworkAdapterKind = "wifi" | "ethernet" | "bluetooth" | "vpn" | "other";

export interface NetworkTelemetry {
  name: string;
  rx_bytes_per_sec: number;
  tx_bytes_per_sec: number;
  total_rx_bytes: number;
  total_tx_bytes: number;
  ipv4: string | null;
  ipv6: string | null;
  is_tailscale: boolean;
  adapter_kind?: NetworkAdapterKind;
  description?: string | null;
  link_speed_bps?: number | null;
  is_connected?: boolean;
}

export interface NetworkHistorySample {
  rx_bps: number;
  tx_bps: number;
}

export interface GpuTelemetry {
  name: string;
  utilization_pct: number;
  dedicated_used_bytes: number;
  shared_used_bytes: number;
  available: boolean;
}

export interface PerfHistoryPoint {
  timestamp_ms: number;
  cpu_total: number;
  per_core: number[];
  memory_pct: number;
  disk_active_pct: number;
  disk_read_bps: number;
  disk_write_bps: number;
  net_rx_bps: number;
  net_tx_bps: number;
  gpu_pct: number;
  per_network?: Record<string, NetworkHistorySample>;
}

export interface TelemetryFrame {
  pc_id: string;
  timestamp_ms: number;
  cpu: CpuTelemetry;
  memory: MemoryTelemetry;
  disks: DiskTelemetry[];
  networks: NetworkTelemetry[];
  gpu: GpuTelemetry;
  processes: ProcessItem[];
}

export interface TelemetrySnapshotPayload {
  snapshot: TelemetryFrame;
  history: PerfHistoryPoint[];
}

export interface TerminateProcessResult {
  pid: number;
  process_name: string;
  tree: boolean;
  terminated_pids: number[];
  skipped_protected_pids: number[];
}

export interface TrimMemoryResult {
  trimmed_processes: number;
  before_used_bytes: number;
  after_used_bytes: number;
  reclaimed_bytes: number;
}
