import type { TelemetryFrame } from "@/domain/entities/telemetry.entity";
import { ProcessesPage } from "@/presentation/pages/ProcessesPage";
import { useTelemetryStore } from "@/presentation/stores/telemetry.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const SAMPLE_FRAME: TelemetryFrame = {
  pc_id: "local",
  timestamp_ms: 1_700_000_000_000,
  cpu: {
    brand: "AMD Ryzen 5 6600H",
    total_usage_pct: 42,
    per_core_usage_pct: Array.from({ length: 12 }, () => 42),
    frequency_mhz: 3600,
    base_frequency_mhz: 3300,
    physical_cores: 6,
    logical_processors: 12,
    process_count: 4,
    thread_count: 100,
    handle_count: 2000,
    uptime_seconds: 1200,
  },
  memory: {
    total_bytes: 16 * 1024 ** 3,
    used_bytes: 8 * 1024 ** 3,
    available_bytes: 8 * 1024 ** 3,
    usage_pct: 50,
    committed_bytes: 9 * 1024 ** 3,
    commit_limit_bytes: 20 * 1024 ** 3,
    cached_bytes: 2 * 1024 ** 3,
    paged_pool_bytes: 400 * 1024 ** 2,
    non_paged_pool_bytes: 200 * 1024 ** 2,
  },
  disks: [],
  networks: [],
  gpu: {
    name: "AMD Radeon(TM) Graphics",
    utilization_pct: 12,
    dedicated_used_bytes: 256 * 1024 ** 2,
    shared_used_bytes: 128 * 1024 ** 2,
    available: true,
  },
  processes: [
    {
      pid: 1010,
      parent_pid: 500,
      name: "chrome.exe",
      category: "app",
      status: "running",
      cpu_pct: 22.5,
      memory_bytes: 900 * 1024 * 1024,
      disk_read_bps: 0,
      disk_write_bps: 1024 * 50,
      exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
      user: "arya",
      is_protected: false,
    },
    {
      pid: 1011,
      parent_pid: 1010,
      name: "chrome.exe",
      category: "app",
      status: "running",
      cpu_pct: 8.5,
      memory_bytes: 300 * 1024 * 1024,
      disk_read_bps: 0,
      disk_write_bps: 0,
      exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
      user: "arya",
      is_protected: false,
    },
    {
      pid: 4,
      parent_pid: 0,
      name: "System",
      category: "windows",
      status: "running",
      cpu_pct: 1.2,
      memory_bytes: 64 * 1024 * 1024,
      disk_read_bps: 0,
      disk_write_bps: 0,
      exe_path: null,
      user: "SYSTEM",
      is_protected: true,
    },
  ],
};

function renderProcesses() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <ProcessesPage />
    </QueryClientProvider>,
  );
}

describe("ProcessesPage (1:1 Windows 11 Processes)", () => {
  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(960);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(540);
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      width: 960,
      height: 540,
      top: 0,
      left: 0,
      bottom: 540,
      right: 960,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    } as DOMRect);
    useUiStore.getState().setSearchQuery("");
    useTelemetryStore.getState().reset();
    useTelemetryStore.getState().applyInit({ snapshot: SAMPLE_FRAME, history: [] });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders grouped Apps and Windows processes sections and filters by search", () => {
    renderProcesses();

    expect(screen.getByText(/Apps \(2\)/i)).toBeInTheDocument();
    expect(screen.getByText(/Windows processes \(1\)/i)).toBeInTheDocument();
    expect(screen.getByText("chrome.exe")).toBeInTheDocument();

    act(() => {
      useUiStore.getState().setSearchQuery("System");
    });
    expect(screen.queryByText("chrome.exe")).not.toBeInTheDocument();
    expect(screen.getByText("System")).toBeInTheDocument();
  });

  it("disables End task for Hard-Protected System process and enables it for user apps", () => {
    renderProcesses();

    const endTaskBtn = screen.getByRole("button", { name: /End task/i });
    expect(endTaskBtn).toBeDisabled();

    // Select protected System row -> must remain disabled
    fireEvent.click(screen.getByText("System"));
    expect(endTaskBtn).toBeDisabled();

    // Select chrome.exe -> becomes enabled
    fireEvent.click(screen.getByText("chrome.exe"));
    expect(endTaskBtn).toBeEnabled();
  });
});
