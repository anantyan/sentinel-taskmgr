export type WatchdogMetric = "process_cpu" | "process_ram_mb" | "total_cpu" | "total_ram_pct";

export type WatchdogAction = "alert" | "throttle" | "suspend" | "kill" | "kill_tree";

export interface WatchdogRule {
  id: string;
  pc_id: string;
  name: string;
  enabled: boolean;
  metric: WatchdogMetric;
  threshold: number;
  duration_secs: number;
  process_pattern: string | null;
  action: WatchdogAction;
  cooldown_secs: number;
  created_at: string;
  updated_at: string;
}

export interface WhitelistEntry {
  id: string;
  pc_id: string;
  process_name: string;
  reason: string | null;
  created_at: string;
}

export interface WhitelistResponse {
  hard_locked: string[];
  custom: WhitelistEntry[];
}

export interface SpikeEvent {
  id: string;
  pc_id: string;
  rule_id: string | null;
  metric: string;
  observed_value: number;
  process_name: string | null;
  pid: number | null;
  action_taken: string;
  created_at: string;
}

export interface AuditLogEntry {
  id: string;
  pc_id: string;
  actor: string;
  action: string;
  target: string;
  outcome: string;
  detail_json: string | null;
  created_at: string;
}

export interface OffenderCandidate {
  pid: number;
  name: string;
  cpu_pct: number;
  memory_bytes: number;
  memory_mb: number;
  category: string;
  severity_score: number;
  user: string | null;
}

export interface EmergencyOffendersResponse {
  host_cpu_pct: number;
  host_memory_pct: number;
  offenders: OffenderCandidate[];
}

export type PanicReliefMode =
  | "throttle_top"
  | "suspend_top"
  | "kill_top"
  | "kill_tree_top"
  | "trim_ram"
  | "full_relief";

export interface PanicReliefActionItem {
  pid: number;
  name: string;
  action: string;
  outcome: string;
  detail: string;
}

export interface PanicReliefResult {
  mode: PanicReliefMode;
  affected: PanicReliefActionItem[];
  skipped_protected: number[];
  trimmed_processes: number;
  reclaimed_bytes: number;
}
