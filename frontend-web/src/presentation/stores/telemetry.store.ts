import type {
  PerfHistoryPoint,
  TelemetryFrame,
  TelemetrySnapshotPayload,
} from "@/domain/entities/telemetry.entity";
import type { SpikeEvent } from "@/domain/entities/watchdog.entity";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";

export type TelemetryStreamStatus = "connecting" | "live" | "reconnecting" | "paused" | "offline";

const MAX_HISTORY_POINTS = 60;
const MAX_RECENT_ALERTS = 5;

function frameToHistoryPoint(frame: TelemetryFrame): PerfHistoryPoint {
  let diskActivePct = 0;
  let diskReadBps = 0;
  let diskWriteBps = 0;
  for (const d of frame.disks) {
    if (d.active_time_pct > diskActivePct) {
      diskActivePct = d.active_time_pct;
    }
    diskReadBps += d.read_bytes_per_sec;
    diskWriteBps += d.write_bytes_per_sec;
  }

  let netRxBps = 0;
  let netTxBps = 0;
  const perNetwork: Record<string, { rx_bps: number; tx_bps: number }> = {};
  for (const n of frame.networks) {
    netRxBps += n.rx_bytes_per_sec;
    netTxBps += n.tx_bytes_per_sec;
    perNetwork[n.name] = {
      rx_bps: n.rx_bytes_per_sec,
      tx_bps: n.tx_bytes_per_sec,
    };
  }

  return {
    timestamp_ms: frame.timestamp_ms,
    cpu_total: frame.cpu.total_usage_pct,
    per_core: frame.cpu.per_core_usage_pct,
    memory_pct: frame.memory.usage_pct,
    disk_active_pct: diskActivePct,
    disk_read_bps: diskReadBps,
    disk_write_bps: diskWriteBps,
    net_rx_bps: netRxBps,
    net_tx_bps: netTxBps,
    gpu_pct: frame.gpu.utilization_pct,
    per_network: perNetwork,
  };
}

interface TelemetryState {
  status: TelemetryStreamStatus;
  snapshot: TelemetryFrame | null;
  history: PerfHistoryPoint[];
  recentAlerts: SpikeEvent[];
  lastUpdatedAt: number | null;
  setStatus: (status: TelemetryStreamStatus) => void;
  applyInit: (payload: TelemetrySnapshotPayload) => void;
  applyTick: (frame: TelemetryFrame) => void;
  pushAlert: (event: SpikeEvent) => void;
  dismissAlert: (id: string) => void;
  reset: () => void;
}

export const useTelemetryStore = create<TelemetryState>()((set) => ({
  status: "offline",
  snapshot: null,
  history: [],
  recentAlerts: [],
  lastUpdatedAt: null,
  setStatus: (status) => set({ status }),
  applyInit: (payload) =>
    set({
      snapshot: payload.snapshot,
      history: payload.history.slice(-MAX_HISTORY_POINTS),
      lastUpdatedAt: Date.now(),
    }),
  applyTick: (frame) =>
    set((state) => {
      const point = frameToHistoryPoint(frame);
      const nextHistory = [...state.history, point];
      return {
        snapshot: frame,
        history:
          nextHistory.length > MAX_HISTORY_POINTS
            ? nextHistory.slice(nextHistory.length - MAX_HISTORY_POINTS)
            : nextHistory,
        lastUpdatedAt: Date.now(),
      };
    }),
  pushAlert: (event) =>
    set((state) => ({
      recentAlerts: [event, ...state.recentAlerts.filter((a) => a.id !== event.id)].slice(
        0,
        MAX_RECENT_ALERTS,
      ),
    })),
  dismissAlert: (id) =>
    set((state) => ({
      recentAlerts: state.recentAlerts.filter((a) => a.id !== id),
    })),
  reset: () =>
    set({
      status: "offline",
      snapshot: null,
      history: [],
      recentAlerts: [],
      lastUpdatedAt: null,
    }),
}));

export const useTelemetryStatus = () => useTelemetryStore((s) => s.status);

export const useRecentSpikeAlerts = () => useTelemetryStore(useShallow((s) => s.recentAlerts));

export const useLatestTelemetry = () =>
  useTelemetryStore(
    useShallow((s) => ({
      snapshot: s.snapshot,
      lastUpdatedAt: s.lastUpdatedAt,
    })),
  );

export const usePerfHistory = () => useTelemetryStore(useShallow((s) => s.history));
