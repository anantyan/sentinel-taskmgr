import { queryClient } from "@/application/query-client";
import type {
  AppPreferences,
  CreatePcProfileRequest,
  CreatePcProfileResponse,
  HostOverview,
  PcProfile,
  RotateTokenResponse,
  TestConnectionResponse,
  UpdatePcProfileRequest,
} from "@/domain/entities/pc-profile.entity";
import { apiClient } from "@/infrastructure/http/axios.client";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { useMutation, useQuery } from "@tanstack/react-query";

export function useSystemOverviewQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  const activePcId = useUiStore((s) => s.activePcId);
  return useQuery({
    queryKey: ["system", "overview", activePcId],
    queryFn: async ({ signal }) => {
      const pcId = encodeURIComponent(activePcId || "local");
      const { data } = await apiClient.get<HostOverview>(`/api/v1/system/overview?pc_id=${pcId}`, {
        signal,
      });
      return data;
    },
    enabled: hasToken,
    staleTime: 10_000,
  });
}

export function usePcProfilesQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  return useQuery({
    queryKey: ["system", "profiles"],
    queryFn: async ({ signal }) => {
      const { data } = await apiClient.get<PcProfile[]>("/api/v1/profiles", { signal });
      return data;
    },
    enabled: hasToken,
    staleTime: 15_000,
  });
}

export function useCreatePcProfileMutation() {
  return useMutation({
    mutationFn: async (payload: CreatePcProfileRequest) => {
      const { data } = await apiClient.post<CreatePcProfileResponse>("/api/v1/profiles", payload);
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["system", "profiles"] });
      void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
    },
  });
}

export function useUpdatePcProfileMutation() {
  return useMutation({
    mutationFn: async (params: { id: string; body: UpdatePcProfileRequest }) => {
      const { data } = await apiClient.put<PcProfile>(
        `/api/v1/profiles/${encodeURIComponent(params.id)}`,
        params.body,
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["system", "profiles"] });
      void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
    },
  });
}

export function useDeletePcProfileMutation() {
  return useMutation({
    mutationFn: async (id: string) => {
      await apiClient.delete(`/api/v1/profiles/${encodeURIComponent(id)}`);
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["system", "profiles"] });
      void queryClient.invalidateQueries({ queryKey: ["events", "audit"] });
    },
  });
}

export function useRotateProfileTokenMutation() {
  return useMutation({
    mutationFn: async (id: string) => {
      const { data } = await apiClient.post<RotateTokenResponse>(
        `/api/v1/profiles/${encodeURIComponent(id)}/rotate-token`,
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["system", "profiles"] });
    },
  });
}

export function useTestProfileConnectionMutation() {
  return useMutation({
    mutationFn: async (id: string) => {
      const { data } = await apiClient.post<TestConnectionResponse>(
        `/api/v1/profiles/${encodeURIComponent(id)}/test`,
      );
      return data;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["system", "profiles"] });
    },
  });
}

export function useSettingsQuery() {
  const hasToken = useAuthStore((s) => Boolean(s.accessToken));
  return useQuery({
    queryKey: ["system", "settings"],
    queryFn: async ({ signal }) => {
      const { data } = await apiClient.get<AppPreferences>("/api/v1/settings", { signal });
      return data;
    },
    enabled: hasToken,
    staleTime: 30_000,
  });
}

export function useUpdateSettingsMutation() {
  return useMutation({
    mutationFn: async (payload: AppPreferences) => {
      const { data } = await apiClient.put<AppPreferences>("/api/v1/settings", payload);
      return data;
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["system", "settings"], data);
    },
  });
}
