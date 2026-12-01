export type ProcessPriority =
  | "idle"
  | "below_normal"
  | "normal"
  | "above_normal"
  | "high"
  | "realtime"
  | "unknown";

export interface ProcessDetailItem {
  pid: number;
  parent_pid: number | null;
  name: string;
  status: string;
  user: string | null;
  cpu_pct: number;
  memory_bytes: number;
  priority: ProcessPriority;
  affinity_mask: number;
  system_affinity_mask: number;
  efficiency_mode: boolean;
  suspended: boolean;
  exe_path: string | null;
  is_protected: boolean;
}

export interface ProcessControlResult {
  pid: number;
  process_name: string;
  action: string;
  detail: string;
}

export type StartupScope = "hkcu" | "hklm" | "user" | "system";

export interface StartupAppItem {
  id: string;
  name: string;
  command: string;
  scope: StartupScope;
  enabled: boolean;
  registry_path: string;
  requires_elevation: boolean;
}

export interface WindowsUserProcessSummary {
  pid: number;
  name: string;
  cpu_pct: number;
  memory_bytes: number;
  is_protected: boolean;
}

export interface WindowsUserSession {
  username: string;
  session_id: number | null;
  session_state: string;
  process_count: number;
  cpu_pct: number;
  memory_bytes: number;
  disk_bps: number;
  top_processes: WindowsUserProcessSummary[];
}

export type ServiceStatus =
  | "running"
  | "stopped"
  | "paused"
  | "start_pending"
  | "stop_pending"
  | "unknown";

export type ServiceStartType = "auto" | "manual" | "disabled" | "system" | "unknown";

export interface WindowsServiceItem {
  name: string;
  display_name: string;
  description: string;
  pid: number | null;
  status: ServiceStatus;
  start_type: ServiceStartType;
  is_protected: boolean;
}

export interface ServiceControlResult {
  name: string;
  action: string;
  status: ServiceStatus;
}
