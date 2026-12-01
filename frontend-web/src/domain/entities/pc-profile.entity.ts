export type ConnectionMode = "local" | "direct" | "reverse";

export interface PcProfile {
  id: string;
  name: string;
  mode: ConnectionMode;
  endpoint_url: string | null;
  has_token: boolean;
  rustdesk_id: string | null;
  os_label: string | null;
  cpu_label: string | null;
  is_default: boolean;
  is_online?: boolean;
  created_at: string;
  updated_at: string;
}

export interface CreatePcProfileRequest {
  name: string;
  mode: "direct" | "reverse";
  endpoint_url?: string;
  token?: string;
  rustdesk_id?: string;
}

export interface CreatePcProfileResponse {
  profile: PcProfile;
  enrollment_token?: string | null;
  reverse_command?: string | null;
}

export interface UpdatePcProfileRequest {
  name: string;
  mode: "direct" | "reverse";
  endpoint_url?: string;
  token?: string;
  rustdesk_id?: string;
}

export interface RotateTokenResponse {
  profile_id: string;
  token: string;
  reverse_command: string;
}

export interface TestConnectionResponse {
  ok: boolean;
  mode: ConnectionMode;
  latency_ms: number;
  message: string;
  remote_hostname?: string | null;
  os_label?: string | null;
  cpu_label?: string | null;
}

export interface AppPreferences {
  default_start_page: string;
  update_speed: string;
}

export type OsFamily = "windows" | "linux" | "macos";
export type ServiceManagerKind = "scm" | "systemd" | "launchd" | "none";
export type StartupManagerKind = "registry" | "xdg_systemd" | "launchagents" | "none";

export interface HostCapabilities {
  os_family: OsFamily;
  os_variant: string;
  service_manager: ServiceManagerKind;
  startup_manager: StartupManagerKind;
  throttle_label: string;
  supports_priority: boolean;
  supports_affinity: boolean;
  supports_efficiency: boolean;
  supports_suspend: boolean;
  supports_graceful_stop: boolean;
  supports_trim_ram: boolean;
  supports_services: boolean;
  supports_startup: boolean;
  supports_gpu_metrics: boolean;
}

export const DEFAULT_HOST_CAPABILITIES: HostCapabilities = {
  os_family: "windows",
  os_variant: "Windows",
  service_manager: "scm",
  startup_manager: "registry",
  throttle_label: "EcoQoS",
  supports_priority: true,
  supports_affinity: true,
  supports_efficiency: true,
  supports_suspend: true,
  supports_graceful_stop: false,
  supports_trim_ram: true,
  supports_services: true,
  supports_startup: true,
  supports_gpu_metrics: true,
};

export interface HostOverview {
  hostname: string;
  os_name: string;
  os_version: string;
  kernel_version: string;
  cpu_brand: string;
  physical_cores: number;
  logical_processors: number;
  total_memory_bytes: number;
  used_memory_bytes: number;
  uptime_seconds: number;
  is_elevated: boolean;
  agent_pid: number;
  ip_addresses: string[];
  process_count: number;
  capabilities?: HostCapabilities;
}

export function resolveHostCapabilities(overview?: HostOverview | null): HostCapabilities {
  if (overview?.capabilities) {
    return overview.capabilities;
  }
  const osLower = (overview?.os_name ?? "").toLowerCase();
  if (osLower.includes("darwin") || osLower.includes("mac")) {
    return {
      ...DEFAULT_HOST_CAPABILITIES,
      os_family: "macos",
      os_variant: "macOS",
      service_manager: "launchd",
      startup_manager: "launchagents",
      throttle_label: "E-Core (taskpolicy)",
      supports_affinity: false,
      supports_graceful_stop: true,
    };
  }
  if (osLower.includes("linux") || osLower.includes("ubuntu") || osLower.includes("debian")) {
    return {
      ...DEFAULT_HOST_CAPABILITIES,
      os_family: "linux",
      os_variant: overview?.os_name || "Linux",
      service_manager: "systemd",
      startup_manager: "xdg_systemd",
      throttle_label: "Nice + Ionice",
      supports_graceful_stop: true,
    };
  }
  return DEFAULT_HOST_CAPABILITIES;
}
