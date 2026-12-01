import type { HostOverview } from "@/domain/entities/pc-profile.entity";
import type { TelemetryFrame } from "@/domain/entities/telemetry.entity";
import type {
  ProcessDetailItem,
  StartupAppItem,
  WindowsServiceItem,
} from "@/domain/entities/win32-control.entity";
import { DetailsPage } from "@/presentation/pages/DetailsPage";
import { PerformancePage } from "@/presentation/pages/PerformancePage";
import { ProcessesPage } from "@/presentation/pages/ProcessesPage";
import { ServicesPage } from "@/presentation/pages/ServicesPage";
import { StartupAppsPage } from "@/presentation/pages/StartupAppsPage";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useTelemetryStore } from "@/presentation/stores/telemetry.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { mockOverviewState, mockServicesState, mockStartupState, mockDetailsState } = vi.hoisted(
  () => ({
    mockOverviewState: { current: null as HostOverview | null },
    mockServicesState: { current: [] as WindowsServiceItem[] },
    mockStartupState: { current: [] as StartupAppItem[] },
    mockDetailsState: { current: [] as ProcessDetailItem[] },
  }),
);

vi.mock("@/application/hooks/use-system", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/application/hooks/use-system")>();
  return {
    ...actual,
    useSystemOverviewQuery: () => ({
      data: mockOverviewState.current,
      isLoading: false,
      refetch: vi.fn(),
    }),
  };
});

vi.mock("@/application/hooks/use-win32-controls", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/application/hooks/use-win32-controls")>();
  return {
    ...actual,
    useProcessDetailsQuery: () => ({
      data: mockDetailsState.current,
      isLoading: false,
      refetch: vi.fn(),
    }),
    useServicesQuery: () => ({
      data: mockServicesState.current,
      isLoading: false,
      refetch: vi.fn(),
    }),
    useStartupAppsQuery: () => ({
      data: mockStartupState.current,
      isLoading: false,
      refetch: vi.fn(),
    }),
  };
});

function buildOverview(overrides: Partial<HostOverview>): HostOverview {
  return {
    hostname: "host-node",
    os_name: "Windows",
    os_version: "10.0.22631",
    kernel_version: "22631",
    cpu_brand: "AMD Ryzen 5",
    physical_cores: 6,
    logical_processors: 12,
    total_memory_bytes: 16 * 1024 ** 3,
    used_memory_bytes: 8 * 1024 ** 3,
    uptime_seconds: 3600,
    is_elevated: true,
    agent_pid: 4242,
    ip_addresses: ["100.64.0.10"],
    process_count: 2,
    ...overrides,
  };
}

const BASE_FRAME: TelemetryFrame = {
  pc_id: "remote-node",
  timestamp_ms: 1_700_000_000_000,
  cpu: {
    brand: "Multi-OS CPU",
    total_usage_pct: 31,
    per_core_usage_pct: [25, 35, 30, 34],
    frequency_mhz: 3200,
    base_frequency_mhz: 3000,
    physical_cores: 4,
    logical_processors: 4,
    process_count: 2,
    thread_count: 64,
    handle_count: 512,
    uptime_seconds: 1200,
  },
  memory: {
    total_bytes: 16 * 1024 ** 3,
    used_bytes: 6 * 1024 ** 3,
    available_bytes: 10 * 1024 ** 3,
    usage_pct: 37.5,
    committed_bytes: 6 * 1024 ** 3,
    commit_limit_bytes: 16 * 1024 ** 3,
    cached_bytes: 2 * 1024 ** 3,
    paged_pool_bytes: 0,
    non_paged_pool_bytes: 0,
  },
  disks: [],
  networks: [],
  gpu: {
    name: "Apple M2 Pro GPU",
    utilization_pct: 0,
    dedicated_used_bytes: 0,
    shared_used_bytes: 0,
    available: false,
  },
  processes: [
    {
      pid: 2222,
      parent_pid: 1,
      name: "nginx",
      category: "background",
      status: "running",
      cpu_pct: 4.5,
      memory_bytes: 64 * 1024 * 1024,
      disk_read_bps: 0,
      disk_write_bps: 0,
      exe_path: "/usr/sbin/nginx",
      user: "www-data",
      is_protected: false,
    },
  ],
};

function wrap(ui: React.ReactElement) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

describe("Multi-OS Adaptive Task Manager UI (Phase 6.3)", () => {
  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1024);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      width: 1024,
      height: 600,
      top: 0,
      left: 0,
      bottom: 600,
      right: 1024,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    } as DOMRect);
    useUiStore.getState().setSearchQuery("");
    useAuthStore.getState().setActionUnlock("tok-multi", Math.floor(Date.now() / 1000) + 300);
    act(() => {
      useTelemetryStore.getState().reset();
      useTelemetryStore.getState().applyInit({ snapshot: BASE_FRAME, history: [] });
    });
    mockDetailsState.current = [
      {
        pid: 2222,
        parent_pid: 1,
        name: "nginx",
        status: "running",
        user: "www-data",
        cpu_pct: 4.5,
        memory_bytes: 64 * 1024 * 1024,
        priority: "normal",
        affinity_mask: 0xf,
        system_affinity_mask: 0xf,
        efficiency_mode: false,
        suspended: false,
        exe_path: "/usr/sbin/nginx",
        is_protected: false,
      },
    ];
    mockServicesState.current = [
      {
        name: "nginx.service",
        display_name: "A high performance web server",
        description: "systemd unit",
        status: "running",
        start_type: "auto",
        pid: 2222,
        is_protected: false,
      },
    ];
    mockStartupState.current = [
      {
        id: "user:docker-desktop",
        name: "Docker Desktop",
        command: "/usr/bin/docker-desktop",
        scope: "user",
        registry_path: "/home/ops/.config/autostart/docker.desktop",
        enabled: true,
        requires_elevation: false,
      },
      {
        id: "system:tailscaled",
        name: "Tailscale Agent",
        command: "/usr/sbin/tailscaled",
        scope: "system",
        registry_path: "/etc/xdg/autostart/tailscale.desktop",
        enabled: true,
        requires_elevation: true,
      },
    ];
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders Windows 11 1:1 labels (End task, EcoQoS, Windows SCM, Trim Working Sets)", () => {
    mockOverviewState.current = buildOverview({
      capabilities: {
        os_family: "windows",
        os_variant: "Windows 11",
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
      },
    });

    const procView = wrap(<ProcessesPage />);
    expect(screen.getByRole("button", { name: /End task/i })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Stop \(SIGTERM\)/i })).not.toBeInTheDocument();
    procView.unmount();

    const detailsView = wrap(<DetailsPage />);
    expect(screen.getByRole("button", { name: /EcoQoS/i })).toBeInTheDocument();
    expect(screen.queryByTestId("affinity-unsupported-badge")).not.toBeInTheDocument();
    detailsView.unmount();

    const svcView = wrap(<ServicesPage />);
    expect(screen.getByText(/Windows Service Control Manager \(SCM\)/i)).toBeInTheDocument();
    svcView.unmount();

    const perfView = wrap(<PerformancePage />);
    fireEvent.click(screen.getByRole("button", { name: /Memory/i }));
    expect(screen.getByRole("button", { name: /Trim Working Sets/i })).toBeInTheDocument();
    perfView.unmount();
  });

  it("renders Windows 10 / Server legacy throttle fallback label cleanly", () => {
    mockOverviewState.current = buildOverview({
      os_version: "10.0.19045",
      capabilities: {
        os_family: "windows",
        os_variant: "Windows 10 / Server 2019",
        service_manager: "scm",
        startup_manager: "registry",
        throttle_label: "Low Priority (fallback)",
        supports_priority: true,
        supports_affinity: true,
        supports_efficiency: true,
        supports_suspend: true,
        supports_graceful_stop: false,
        supports_trim_ram: true,
        supports_services: true,
        supports_startup: true,
        supports_gpu_metrics: true,
      },
    });

    wrap(<DetailsPage />);
    expect(screen.getByRole("button", { name: /Low Priority \(fallback\)/i })).toBeInTheDocument();
  });

  it("renders Linux systemd labels (SIGTERM, SIGKILL, Nice + Ionice, Drop Page Cache, XDG)", () => {
    mockOverviewState.current = buildOverview({
      os_name: "Ubuntu 24.04",
      capabilities: {
        os_family: "linux",
        os_variant: "Ubuntu 24.04",
        service_manager: "systemd",
        startup_manager: "xdg_systemd",
        throttle_label: "Nice + Ionice",
        supports_priority: true,
        supports_affinity: true,
        supports_efficiency: true,
        supports_suspend: true,
        supports_graceful_stop: true,
        supports_trim_ram: true,
        supports_services: true,
        supports_startup: true,
        supports_gpu_metrics: true,
      },
    });

    const procView = wrap(<ProcessesPage />);
    expect(screen.getByRole("button", { name: /Stop \(SIGTERM\)/i })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Force Kill \(SIGKILL\)/i })).toBeInTheDocument();
    procView.unmount();

    const detailsView = wrap(<DetailsPage />);
    expect(screen.getByRole("button", { name: /Nice \+ Ionice/i })).toBeInTheDocument();
    detailsView.unmount();

    const svcView = wrap(<ServicesPage />);
    expect(screen.getByText(/Linux systemd Unit Manager/i)).toBeInTheDocument();
    svcView.unmount();

    const startupView = wrap(<StartupAppsPage />);
    expect(screen.getByText(/Linux XDG/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /System \(Root\)/i }));
    expect(screen.getByText("Tailscale Agent")).toBeInTheDocument();
    expect(screen.queryByText("Docker Desktop")).not.toBeInTheDocument();
    startupView.unmount();

    const perfView = wrap(<PerformancePage />);
    fireEvent.click(screen.getByRole("button", { name: /Memory/i }));
    expect(screen.getByRole("button", { name: /Drop Page Cache \(root\)/i })).toBeInTheDocument();
    perfView.unmount();
  });

  it("renders macOS launchd labels, disables CPU affinity with badge, and flags unavailable GPU telemetry", () => {
    mockOverviewState.current = buildOverview({
      os_name: "macOS 15.2 Sequoia",
      capabilities: {
        os_family: "macos",
        os_variant: "macOS 15.2 Sequoia",
        service_manager: "launchd",
        startup_manager: "launchagents",
        throttle_label: "E-Core (taskpolicy)",
        supports_priority: true,
        supports_affinity: false,
        supports_efficiency: true,
        supports_suspend: true,
        supports_graceful_stop: true,
        supports_trim_ram: true,
        supports_services: true,
        supports_startup: true,
        supports_gpu_metrics: false,
      },
    });

    const detailsView = wrap(<DetailsPage />);
    fireEvent.click(screen.getByText("nginx"));
    expect(screen.getByTestId("affinity-unsupported-badge")).toHaveTextContent(
      /Affinity tidak didukung di macOS/i,
    );
    expect(screen.getByRole("button", { name: /Set affinity/i })).toBeDisabled();
    expect(screen.getByRole("button", { name: /E-Core \(taskpolicy\)/i })).toBeInTheDocument();
    detailsView.unmount();

    const svcView = wrap(<ServicesPage />);
    expect(screen.getByText(/macOS launchd Daemon\/Agent Control/i)).toBeInTheDocument();
    svcView.unmount();

    const perfView = wrap(<PerformancePage />);
    fireEvent.click(screen.getByRole("button", { name: /Memory/i }));
    expect(screen.getByRole("button", { name: /Purge Memory \(root\)/i })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /GPU/i }));
    expect(screen.getByText(/Telemetry GPU native tidak diekspos/i)).toBeInTheDocument();
    perfView.unmount();
  });
});
