import type { TelemetryFrame } from "@/domain/entities/telemetry.entity";
import { PerformancePage } from "@/presentation/pages/PerformancePage";
import { useTelemetryStore } from "@/presentation/stores/telemetry.store";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";

const PERF_FRAME: TelemetryFrame = {
  pc_id: "local",
  timestamp_ms: 1_700_000_000_000,
  cpu: {
    brand: "AMD Ryzen 5 6600H with Radeon Graphics",
    total_usage_pct: 37,
    per_core_usage_pct: [40, 35, 30, 28, 45, 50, 25, 22, 60, 18, 42, 49],
    frequency_mhz: 3850,
    base_frequency_mhz: 3300,
    physical_cores: 6,
    logical_processors: 12,
    process_count: 185,
    thread_count: 2450,
    handle_count: 91000,
    uptime_seconds: 9000,
  },
  memory: {
    total_bytes: 16 * 1024 ** 3,
    used_bytes: 9.2 * 1024 ** 3,
    available_bytes: 6.8 * 1024 ** 3,
    usage_pct: 58,
    committed_bytes: 11 * 1024 ** 3,
    commit_limit_bytes: 22 * 1024 ** 3,
    cached_bytes: 3 * 1024 ** 3,
    paged_pool_bytes: 500 * 1024 ** 2,
    non_paged_pool_bytes: 220 * 1024 ** 2,
  },
  disks: [
    {
      name: "NVMe SSD",
      mount_point: "C:\\",
      file_system: "NTFS",
      disk_kind: "SSD",
      total_bytes: 512 * 1024 ** 3,
      available_bytes: 210 * 1024 ** 3,
      read_bytes_per_sec: 1024 * 1024 * 12,
      write_bytes_per_sec: 1024 * 1024 * 4,
      active_time_pct: 14,
    },
  ],
  networks: [
    {
      name: "Tailscale",
      rx_bytes_per_sec: 125_000,
      tx_bytes_per_sec: 48_000,
      total_rx_bytes: 50_000_000,
      total_tx_bytes: 12_000_000,
      ipv4: "100.88.12.34",
      ipv6: null,
      is_tailscale: true,
    },
  ],
  gpu: {
    name: "AMD Radeon(TM) Graphics",
    utilization_pct: 18,
    dedicated_used_bytes: 512 * 1024 ** 2,
    shared_used_bytes: 384 * 1024 ** 2,
    available: true,
  },
  processes: [],
};

function renderPerformance() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <PerformancePage />
    </QueryClientProvider>,
  );
}

describe("PerformancePage (1:1 Windows 11 Canvas Charts)", () => {
  beforeEach(() => {
    useTelemetryStore.getState().reset();
    useTelemetryStore.getState().applyInit({
      snapshot: PERF_FRAME,
      history: [
        {
          timestamp_ms: 1_700_000_000_000,
          cpu_total: 37,
          per_core: PERF_FRAME.cpu.per_core_usage_pct,
          memory_pct: 58,
          disk_active_pct: 14,
          disk_read_bps: 12_000_000,
          disk_write_bps: 4_000_000,
          net_rx_bps: 125_000,
          net_tx_bps: 48_000,
          gpu_pct: 18,
        },
      ],
    });
  });

  it("renders 12 logical processor graphs by default and toggles to overall view", () => {
    renderPerformance();

    expect(screen.getAllByTestId("logical-core-card")).toHaveLength(12);
    expect(screen.getByText(/AMD Ryzen 5 6600H with Radeon Graphics/i)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Overall utilization/i }));
    expect(screen.queryAllByTestId("logical-core-card")).toHaveLength(0);
    expect(screen.getByLabelText(/CPU overall utilization chart/i)).toBeInTheDocument();
  });

  it("switches across Memory (Trim Working Sets), Tailscale Network & GPU tabs", () => {
    renderPerformance();

    fireEvent.click(screen.getByRole("button", { name: /Memory/i }));
    expect(screen.getByRole("button", { name: /Trim Working Sets/i })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Tailscale/i }));
    expect(screen.getByText("100.88.12.34")).toBeInTheDocument();
    expect(screen.getByText(/Tailscale Active/i)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /GPU 0/i }));
    expect(screen.getByText(/Dedicated GPU memory/i)).toBeInTheDocument();
  });

  it("isolates Bluetooth graph scale from Wi-Fi and removes Bluetooth card immediately when turned off", () => {
    useTelemetryStore.getState().reset();
    const frameBothOn: TelemetryFrame = {
      ...PERF_FRAME,
      networks: [
        {
          name: "Wi-Fi 3",
          rx_bytes_per_sec: 2_500_000,
          tx_bytes_per_sec: 100_000,
          total_rx_bytes: 90_000_000,
          total_tx_bytes: 5_000_000,
          ipv4: "192.168.1.25",
          ipv6: null,
          is_tailscale: false,
          adapter_kind: "wifi",
          description: "TP-Link Wireless USB Adapter",
          link_speed_bps: 72_200_000,
          is_connected: true,
        },
        {
          name: "Bluetooth Network Connection",
          rx_bytes_per_sec: 4_000,
          tx_bytes_per_sec: 1_000,
          total_rx_bytes: 12_000,
          total_tx_bytes: 4_000,
          ipv4: "192.168.44.8",
          ipv6: null,
          is_tailscale: false,
          adapter_kind: "bluetooth",
          description: "Bluetooth Device (Personal Area Network)",
          link_speed_bps: 3_000_000,
          is_connected: true,
        },
      ],
    };
    useTelemetryStore.getState().applyInit({
      snapshot: frameBothOn,
      history: [
        {
          timestamp_ms: 1_700_000_000_000,
          cpu_total: 37,
          per_core: PERF_FRAME.cpu.per_core_usage_pct,
          memory_pct: 58,
          disk_active_pct: 14,
          disk_read_bps: 12_000_000,
          disk_write_bps: 4_000_000,
          net_rx_bps: 2_504_000,
          net_tx_bps: 101_000,
          gpu_pct: 18,
          per_network: {
            "Wi-Fi 3": { rx_bps: 2_500_000, tx_bps: 100_000 },
            "Bluetooth Network Connection": { rx_bps: 4_000, tx_bps: 1_000 },
          },
        },
      ],
    });

    renderPerformance();

    // Click Bluetooth card and confirm it uses Bluetooth's own 32 Kbps / 131 Kbps floor scale, NOT Wi-Fi's 20.0 Mbps
    fireEvent.click(screen.getByRole("button", { name: /Bluetooth Network Connection/i }));
    expect(screen.getByText("Bluetooth PAN Active")).toBeInTheDocument();
    expect(screen.getByTestId("net-chart-max-scale")).toHaveTextContent("131 Kbps");
    expect(screen.getByText("32 Kbps")).toBeInTheDocument();

    // Now switch to Wi-Fi 3 and verify its scale is 20.0 Mbps
    fireEvent.click(screen.getByRole("button", { name: /Wi-Fi 3/i }));
    expect(screen.getByTestId("net-chart-max-scale")).toHaveTextContent("20.0 Mbps");

    // Simulate Bluetooth turning off (only Wi-Fi 3 remains in next tick)
    act(() => {
      useTelemetryStore.getState().applyTick({
        ...frameBothOn,
        timestamp_ms: 1_700_000_001_000,
        networks: frameBothOn.networks.slice(0, 1),
      });
    });
    expect(
      screen.queryByRole("button", { name: /Bluetooth Network Connection/i }),
    ).not.toBeInTheDocument();
  });
});
