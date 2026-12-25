export type {
  AppPreferences,
  ConnectionMode,
  CreatePcProfileRequest,
  CreatePcProfileResponse,
  PcProfile,
  RotateTokenResponse,
  TestConnectionResponse,
  UpdatePcProfileRequest,
  UpdatePreferencesRequest,
} from "@/domain/generated";

export const ALLOWED_START_PAGES = [
  "/processes",
  "/performance",
  "/startup",
  "/users",
  "/details",
  "/services",
  "/kill-switch",
  "/settings",
] as const;
export type StartPageRoute = (typeof ALLOWED_START_PAGES)[number];

export const ALLOWED_UPDATE_SPEEDS = ["high", "normal", "low", "paused"] as const;
export type UpdateSpeed = (typeof ALLOWED_UPDATE_SPEEDS)[number];

export const ALLOWED_THEMES = ["dark", "light"] as const;
export type ThemeMode = (typeof ALLOWED_THEMES)[number];

export function resolveSafeStartPage(raw?: string | null): StartPageRoute {
  if (raw && (ALLOWED_START_PAGES as readonly string[]).includes(raw)) {
    return raw as StartPageRoute;
  }
  return "/processes";
}

export function resolveSafeUpdateSpeed(raw?: string | null): UpdateSpeed {
  const normalized = raw?.toLowerCase();
  if (normalized && (ALLOWED_UPDATE_SPEEDS as readonly string[]).includes(normalized)) {
    return normalized as UpdateSpeed;
  }
  return "normal";
}

export function resolveSafeTheme(raw?: string | null): ThemeMode | null {
  const normalized = raw?.toLowerCase();
  if (normalized && (ALLOWED_THEMES as readonly string[]).includes(normalized)) {
    return normalized as ThemeMode;
  }
  return null;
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
