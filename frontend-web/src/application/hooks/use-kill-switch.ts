import { queryClient } from "@/application/query-client";
import type {
  AuditLogEntry,
  EmergencyOffendersResponse,
  PanicReliefMode,
  PanicReliefResult,
  SpikeEvent,
  WatchdogAction,
  WatchdogMetric,
  WatchdogRule,
  WhitelistEntry,
  WhitelistResponse,
} from "@/domain/entities/watchdog.entity";
import { apiClient } from "@/infrastructure/http/axios.client";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { useMutation, useQuery } from "@tanstack/react-query";

export function useOffendersQuery(enabled = true) {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  const activePcId = useUiStore((s) => s.activePcId);
  return useQuery({
    queryKey: ["kill-switch", "offenders", activePcId],
    queryFn: async ({ signal }) => {
      const pcId = encodeURIComponent(activePcId || "local");
      const { data } = await apiClient.get<EmergencyOffendersResponse>(
        `/api/v1/kill-switch/offenders?pc_id=${pcId}`,
        { signal },
      );
      return data;
    },
    enabled: hasToken && enabled,
    refetchInterval: enabled ? 2000 : false,
    staleTime: 1000,
  });
}

export function useWatchdogRulesQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  return useQuery({
    queryKey: ["watchdog", "rules"],
    queryFn: async ({ signal }) => {
      const { data } = await apiClient.get<WatchdogRule[]>("/api/v1/watchdog/rules", { signal });
      return data;
    },
    enabled: hasToken,
    staleTime: 10_000,
  });
}

export function useWhitelistQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  return useQuery({
    queryKey: ["watchdog", "whitelist"],
    queryFn: async ({ signal }) => {
      const { data } = await apiClient.get<WhitelistResponse>("/api/v1/whitelist", { signal });
      return data;
    },
    enabled: hasToken,
    staleTime: 15_000,
  });
}

export function useSpikeEventsQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  return useQuery({
    queryKey: ["events", "spikes"],
    queryFn: async ({ signal }) => {
      const { data } = await apiClient.get<SpikeEvent[]>("/api/v1/events/spikes", { signal });
      return data;
    },
    enabled: hasToken,
    staleTime: 5_000,
  });
}

export function useAuditLogsQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  return useQuery({
    queryKey: ["events", "audit"],
    queryFn: async ({ signal }) => {
      const { data } = await apiClient.get<AuditLogEntry[]>("/api/v1/events/audit", { signal });
      return data;
    },
    enabled: hasToken,
    staleTime: 5_000,
  });
}

export function usePanicReliefMutation() {
  return useMutation({
    mutationFn: async (params: {
      mode: PanicReliefMode;
      target_pids?: number[];
      top_n?: number;
    }) => {
      const pcId = encodeURIComponent(useUiStore.getState().activePcId || "local");
      const { data } = await apiClient.post<PanicReliefResult>(
        `/api/v1/kill-switch/panic?pc_id=${pcId}`,
        params,
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["kill-switch", "offenders"] });
      void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
      void queryClient.invalidateQueries({ queryKey: ["details", "processes"] });
    },
  });
}

export function useCreateRuleMutation() {
  return useMutation({
    mutationFn: async (params: {
      name: string;
      metric: WatchdogMetric;
      threshold: number;
      duration_secs: number;
      process_pattern?: string;
      action: WatchdogAction;
      cooldown_secs: number;
      enabled?: boolean;
    }) => {
      const { data } = await apiClient.post<WatchdogRule>("/api/v1/watchdog/rules", params);
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["watchdog", "rules"] });
      void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
    },
  });
}

export function useUpdateRuleMutation() {
  return useMutation({
    mutationFn: async (params: { id: string; enabled: boolean }) => {
      const { data } = await apiClient.put<WatchdogRule>(`/api/v1/watchdog/rules/${params.id}`, {
        enabled: params.enabled,
      });
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["watchdog", "rules"] });
    },
  });
}

export function useDeleteRuleMutation() {
  return useMutation({
    mutationFn: async (id: string) => {
      await apiClient.delete(`/api/v1/watchdog/rules/${id}`);
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["watchdog", "rules"] });
      void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
    },
  });
}

export function useAddWhitelistMutation() {
  return useMutation({
    mutationFn: async (params: { process_name: string; reason?: string }) => {
      const { data } = await apiClient.post<WhitelistEntry>("/api/v1/whitelist", params);
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["watchdog", "whitelist"] });
      void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
    },
  });
}

export function useRemoveWhitelistMutation() {
  return useMutation({
    mutationFn: async (id: string) => {
      await apiClient.delete(`/api/v1/whitelist/${id}`);
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["watchdog", "whitelist"] });
      void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
    },
  });
}
