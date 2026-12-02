import type { TelemetryFrame } from "@/domain/entities/telemetry.entity";
import { useTelemetryStore } from "@/presentation/stores/telemetry.store";
import { beforeEach, describe, expect, it } from "vitest";

function makeFrame(ts: number, cpuTotal = 12): TelemetryFrame {
  return {
    pc_id: "local",
    timestamp_ms: ts,
    cpu: {
      brand: "AMD Ryzen 5 6600H",
      total_usage_pct: cpuTotal,
      per_core_usage_pct: Array.from({ length: 12 }, () => cpuTotal),
      frequency_mhz: 3300,
      base_frequency_mhz: 3300,
      physical_cores: 6,
      logical_processors: 12,
      process_count: 140,
      thread_count: 1800,
      handle_count: 72000,
      uptime_seconds: 3600,
    },
    memory: {
      total_bytes: 16 * 1024 ** 3,
      used_bytes: 8 * 1024 ** 3,
      available_bytes: 8 * 1024 ** 3,
      usage_pct: 50,
      committed_bytes: 10 * 1024 ** 3,
      commit_limit_bytes: 20 * 1024 ** 3,
      cached_bytes: 2 * 1024 ** 3,
      paged_pool_bytes: 512 * 1024 ** 2,
      non_paged_pool_bytes: 256 * 1024 ** 2,
    },
    disks: [],
    networks: [],
    gpu: {
      name: "AMD Radeon(TM) Graphics",
      utilization_pct: 8,
      dedicated_used_bytes: 512 * 1024 ** 2,
      shared_used_bytes: 256 * 1024 ** 2,
      available: true,
    },
    processes: [],
  };
}

describe("useTelemetryStore (Bounded 60-Point Ring Buffer)", () => {
  beforeEach(() => {
    useTelemetryStore.getState().reset();
  });

  it("caps history length at 60 points to prevent V8 heap growth", () => {
    const initialHistory = Array.from({ length: 75 }, (_, i) => ({
      timestamp_ms: i * 1000,
      cpu_total: i % 100,
      per_core: [10],
      memory_pct: 50,
      disk_active_pct: 5,
      disk_read_bps: 0,
      disk_write_bps: 0,
      net_rx_bps: 100,
      net_tx_bps: 50,
      gpu_pct: 3,
    }));

    useTelemetryStore.getState().applyInit({
      snapshot: makeFrame(75_000, 22),
      history: initialHistory,
    });
    expect(useTelemetryStore.getState().history).toHaveLength(60);

    for (let i = 76; i <= 110; i++) {
      const f = makeFrame(i * 1000, 44);
      f.networks = [
        {
          name: "Wi-Fi 3",
          rx_bytes_per_sec: i * 1000,
          tx_bytes_per_sec: 500,
          total_rx_bytes: 1_000_000,
          total_tx_bytes: 20_000,
          ipv4: "192.168.1.10",
          ipv6: null,
          is_tailscale: false,
          adapter_kind: "wifi",
        },
        {
          name: "Bluetooth Network Connection",
          rx_bytes_per_sec: 0,
          tx_bytes_per_sec: 0,
          total_rx_bytes: 100,
          total_tx_bytes: 50,
          ipv4: "192.168.44.5",
          ipv6: null,
          is_tailscale: false,
          adapter_kind: "bluetooth",
        },
      ];
      useTelemetryStore.getState().applyTick(f);
    }

    const history = useTelemetryStore.getState().history;
    expect(history).toHaveLength(60);
    const last = history[history.length - 1];
    expect(last?.cpu_total).toBe(44);
    expect(last?.per_network?.["Wi-Fi 3"]).toEqual({ rx_bps: 110_000, tx_bps: 500 });
    expect(last?.per_network?.["Bluetooth Network Connection"]).toEqual({ rx_bps: 0, tx_bps: 0 });
  });
});
