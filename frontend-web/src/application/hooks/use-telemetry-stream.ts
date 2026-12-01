import { queryClient } from "@/application/query-client";
import type {
  TelemetryFrame,
  TelemetrySnapshotPayload,
  TerminateProcessResult,
  TrimMemoryResult,
} from "@/domain/entities/telemetry.entity";
import type { SpikeEvent } from "@/domain/entities/watchdog.entity";
import { apiClient } from "@/infrastructure/http/axios.client";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useTelemetryStore } from "@/presentation/stores/telemetry.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { useMutation } from "@tanstack/react-query";
import { useEffect, useRef } from "react";

type WsInboundMessage =
  | {
      type: "init";
      snapshot: TelemetryFrame;
      history: TelemetrySnapshotPayload["history"];
    }
  | {
      type: "tick";
      snapshot: TelemetryFrame;
    }
  | {
      type: "spike_alert";
      event: SpikeEvent;
    };

export function useTelemetryStream(): void {
  const accessToken = useAuthStore((s) => s.accessToken);
  const updateSpeed = useUiStore((s) => s.updateSpeed);
  const activePcId = useUiStore((s) => s.activePcId);
  const socketRef = useRef<WebSocket | null>(null);
  const speedRef = useRef(updateSpeed);
  speedRef.current = updateSpeed;

  useEffect(() => {
    const store = useTelemetryStore.getState();

    if (!accessToken) {
      store.reset();
      return;
    }

    store.reset();
    let disposed = false;
    let reconnectTimer: number | null = null;
    let attempt = 0;
    const pcQuery = encodeURIComponent(activePcId || "local");

    // Seed initial REST snapshot immediately while WebSocket handshakes
    void apiClient
      .get<TelemetrySnapshotPayload>(`/api/v1/telemetry/snapshot?pc_id=${pcQuery}`)
      .then((res) => {
        if (!disposed) {
          useTelemetryStore.getState().applyInit(res.data);
        }
      })
      .catch(() => {
        // WebSocket fallback or auth refresh interceptor handles transient failure
      });

    const connect = () => {
      if (disposed) return;
      const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      const wsUrl = `${protocol}//${window.location.host}/api/v1/ws/telemetry?token=${encodeURIComponent(accessToken)}&speed=${encodeURIComponent(speedRef.current)}&pc_id=${pcQuery}`;

      useTelemetryStore.getState().setStatus(attempt === 0 ? "connecting" : "reconnecting");

      const ws = new WebSocket(wsUrl);
      socketRef.current = ws;

      ws.onopen = () => {
        if (disposed) {
          ws.close();
          return;
        }
        attempt = 0;
        useTelemetryStore.getState().setStatus(speedRef.current === "paused" ? "paused" : "live");
      };

      ws.onmessage = (event) => {
        if (disposed || typeof event.data !== "string") return;
        try {
          const msg = JSON.parse(event.data) as WsInboundMessage;
          const tStore = useTelemetryStore.getState();
          if (msg.type === "init") {
            tStore.applyInit({ snapshot: msg.snapshot, history: msg.history });
          } else if (msg.type === "tick") {
            tStore.applyTick(msg.snapshot);
          } else if (msg.type === "spike_alert") {
            tStore.pushAlert(msg.event);
            void queryClient.invalidateQueries({ queryKey: ["events", "spikes"] });
            void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
          }
        } catch {
          // Ignore malformed frame
        }
      };

      ws.onclose = () => {
        if (socketRef.current === ws) {
          socketRef.current = null;
        }
        if (disposed) return;
        attempt += 1;
        const delayMs = Math.min(5000, 1000 * 2 ** Math.min(attempt - 1, 2));
        useTelemetryStore.getState().setStatus("reconnecting");
        reconnectTimer = window.setTimeout(connect, delayMs);
      };

      ws.onerror = () => {
        ws.close();
      };
    };

    connect();

    return () => {
      disposed = true;
      if (reconnectTimer !== null) {
        window.clearTimeout(reconnectTimer);
      }
      if (socketRef.current) {
        socketRef.current.close();
        socketRef.current = null;
      }
    };
  }, [accessToken, activePcId]);

  useEffect(() => {
    const ws = socketRef.current;
    const tStore = useTelemetryStore.getState();
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: "set_speed", speed: updateSpeed }));
      tStore.setStatus(updateSpeed === "paused" ? "paused" : "live");
    }
  }, [updateSpeed]);
}

export function useTerminateProcessMutation() {
  return useMutation({
    mutationFn: async (params: { pid: number; tree: boolean; signal?: "term" | "kill" }) => {
      const pcId = encodeURIComponent(useUiStore.getState().activePcId || "local");
      const { data } = await apiClient.post<TerminateProcessResult>(
        `/api/v1/processes/${params.pid}/terminate?pc_id=${pcId}`,
        { tree: params.tree, signal: params.signal },
      );
      return data;
    },
  });
}

export function useTrimMemoryMutation() {
  return useMutation({
    mutationFn: async () => {
      const pcId = encodeURIComponent(useUiStore.getState().activePcId || "local");
      const { data } = await apiClient.post<TrimMemoryResult>(
        `/api/v1/system/memory/trim?pc_id=${pcId}`,
      );
      return data;
    },
  });
}
