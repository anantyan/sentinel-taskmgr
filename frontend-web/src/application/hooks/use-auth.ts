import { queryClient } from "@/application/query-client";
import type {
  ActionUnlockResponse,
  AuthSessionResponse,
  AuthStatus,
} from "@/domain/entities/auth.entity";
import { apiClient } from "@/infrastructure/http/axios.client";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useMutation, useQuery } from "@tanstack/react-query";
import axios from "axios";

export function useAuthStatusQuery() {
  return useQuery({
    queryKey: ["auth", "status"],
    queryFn: async ({ signal }) => {
      const { data } = await apiClient.get<AuthStatus>("/api/v1/auth/status", { signal });
      return data;
    },
    staleTime: 10_000,
  });
}

export async function bootstrapAuthSession(): Promise<boolean> {
  const store = useAuthStore.getState();
  if (store.accessToken && store.user) {
    if (!store.bootstrapped) {
      store.markBootstrapped();
    }
    return true;
  }

  if (store.bootstrapped) {
    return false;
  }

  try {
    const statusRes = await axios.get<AuthStatus>("/api/v1/auth/status", {
      withCredentials: true,
      timeout: 8_000,
    });
    if (!statusRes.data.has_session_cookie) {
      useAuthStore.getState().clearSession();
      return false;
    }

    const { data } = await axios.post<AuthSessionResponse>(
      "/api/v1/auth/refresh",
      {},
      { withCredentials: true, timeout: 8_000 },
    );
    useAuthStore.getState().setSession(data.access_token, data.user);
    return true;
  } catch {
    useAuthStore.getState().clearSession();
    return false;
  }
}

export function useSetupMutation() {
  return useMutation({
    mutationFn: async (payload: { username: string; password: string; action_pin: string }) => {
      const { data } = await apiClient.post<AuthSessionResponse>("/api/v1/auth/setup", payload);
      return data;
    },
    onSuccess: (data) => {
      useAuthStore.getState().setSession(data.access_token, data.user);
      void queryClient.invalidateQueries({ queryKey: ["auth", "status"] });
    },
  });
}

export function useLoginMutation() {
  return useMutation({
    mutationFn: async (payload: { username: string; password: string }) => {
      const { data } = await apiClient.post<AuthSessionResponse>("/api/v1/auth/login", payload);
      return data;
    },
    onSuccess: (data) => {
      useAuthStore.getState().setSession(data.access_token, data.user);
    },
  });
}

export function useLogoutMutation() {
  return useMutation({
    mutationFn: async () => {
      await apiClient.post("/api/v1/auth/logout");
    },
    onSettled: () => {
      useAuthStore.getState().clearSession();
      queryClient.clear();
    },
  });
}

export function useUnlockActionsMutation() {
  return useMutation({
    mutationFn: async (payload: { pin: string }) => {
      const { data } = await apiClient.post<ActionUnlockResponse>(
        "/api/v1/auth/unlock-actions",
        payload,
      );
      return data;
    },
    onSuccess: (data) => {
      useAuthStore.getState().setActionUnlock(data.action_token, data.expires_at);
    },
  });
}

export function useChangePinMutation() {
  return useMutation({
    mutationFn: async (payload: { current_pin: string; new_pin: string }) => {
      const { data } = await apiClient.post<{ ok: boolean }>("/api/v1/auth/change-pin", payload);
      return data;
    },
  });
}
