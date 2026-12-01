import { queryClient } from "@/application/query-client";
import type {
  ProcessControlResult,
  ProcessDetailItem,
  ServiceControlResult,
  StartupAppItem,
  StartupScope,
  WindowsServiceItem,
  WindowsUserSession,
} from "@/domain/entities/win32-control.entity";
import { apiClient } from "@/infrastructure/http/axios.client";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { useMutation, useQuery } from "@tanstack/react-query";

function currentPcQuery(): string {
  return encodeURIComponent(useUiStore.getState().activePcId || "local");
}

export function useProcessDetailsQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  const updateSpeed = useUiStore((s) => s.updateSpeed);
  const activePcId = useUiStore((s) => s.activePcId);

  return useQuery({
    queryKey: ["details", "processes", activePcId],
    queryFn: async ({ signal }) => {
      const pcId = encodeURIComponent(activePcId || "local");
      const { data } = await apiClient.get<ProcessDetailItem[]>(
        `/api/v1/details/processes?pc_id=${pcId}`,
        { signal },
      );
      return data;
    },
    enabled: hasToken,
    refetchInterval: updateSpeed === "paused" ? false : 3000,
    staleTime: 2000,
  });
}

export function useStartupAppsQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  const activePcId = useUiStore((s) => s.activePcId);
  return useQuery({
    queryKey: ["startup", "apps", activePcId],
    queryFn: async ({ signal }) => {
      const pcId = encodeURIComponent(activePcId || "local");
      const { data } = await apiClient.get<StartupAppItem[]>(`/api/v1/startup?pc_id=${pcId}`, {
        signal,
      });
      return data;
    },
    enabled: hasToken,
    staleTime: 30_000,
  });
}

export function useUsersSessionsQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  const updateSpeed = useUiStore((s) => s.updateSpeed);
  const activePcId = useUiStore((s) => s.activePcId);

  return useQuery({
    queryKey: ["users", "sessions", activePcId],
    queryFn: async ({ signal }) => {
      const pcId = encodeURIComponent(activePcId || "local");
      const { data } = await apiClient.get<WindowsUserSession[]>(`/api/v1/users?pc_id=${pcId}`, {
        signal,
      });
      return data;
    },
    enabled: hasToken,
    refetchInterval: updateSpeed === "paused" ? false : 3000,
    staleTime: 2000,
  });
}

export function useServicesQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  const activePcId = useUiStore((s) => s.activePcId);
  return useQuery({
    queryKey: ["services", "list", activePcId],
    queryFn: async ({ signal }) => {
      const pcId = encodeURIComponent(activePcId || "local");
      const { data } = await apiClient.get<WindowsServiceItem[]>(`/api/v1/services?pc_id=${pcId}`, {
        signal,
      });
      return data;
    },
    enabled: hasToken,
    staleTime: 15_000,
  });
}

export function useSetPriorityMutation() {
  return useMutation({
    mutationFn: async (params: { pid: number; priority: string }) => {
      const { data } = await apiClient.post<ProcessControlResult>(
        `/api/v1/processes/${params.pid}/priority?pc_id=${currentPcQuery()}`,
        { priority: params.priority },
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["details", "processes"] });
    },
  });
}

export function useSetAffinityMutation() {
  return useMutation({
    mutationFn: async (params: { pid: number; affinity_mask: number }) => {
      const { data } = await apiClient.post<ProcessControlResult>(
        `/api/v1/processes/${params.pid}/affinity?pc_id=${currentPcQuery()}`,
        { affinity_mask: params.affinity_mask },
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["details", "processes"] });
    },
  });
}

export function useSetEfficiencyMutation() {
  return useMutation({
    mutationFn: async (params: { pid: number; enabled: boolean }) => {
      const { data } = await apiClient.post<ProcessControlResult>(
        `/api/v1/processes/${params.pid}/efficiency?pc_id=${currentPcQuery()}`,
        { enabled: params.enabled },
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["details", "processes"] });
    },
  });
}

export function useSuspendResumeMutation() {
  return useMutation({
    mutationFn: async (params: { pid: number; suspend: boolean }) => {
      const { data } = await apiClient.post<ProcessControlResult>(
        `/api/v1/processes/${params.pid}/suspend?pc_id=${currentPcQuery()}`,
        { suspend: params.suspend },
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["details", "processes"] });
    },
  });
}

export function useToggleStartupMutation() {
  return useMutation({
    mutationFn: async (params: { scope: StartupScope; name: string; enabled: boolean }) => {
      const { data } = await apiClient.post<StartupAppItem>(
        `/api/v1/startup/toggle?pc_id=${currentPcQuery()}`,
        params,
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["startup", "apps"] });
    },
  });
}

export function useControlServiceMutation() {
  return useMutation({
    mutationFn: async (params: { name: string; action: "start" | "stop" | "restart" }) => {
      const { data } = await apiClient.post<ServiceControlResult>(
        `/api/v1/services/${encodeURIComponent(params.name)}/control?pc_id=${currentPcQuery()}`,
        { action: params.action },
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["services", "list"] });
    },
  });
}
