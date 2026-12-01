import { queryClient } from "@/application/query-client";
import type { AuthSessionResponse } from "@/domain/entities/auth.entity";
import { useAuthStore } from "@/presentation/stores/auth.store";
import axios, { type AxiosError, type InternalAxiosRequestConfig } from "axios";

export const apiClient = axios.create({
  baseURL: "",
  timeout: 15_000,
  withCredentials: true,
});

let isRefreshing = false;
let failedQueue: Array<{
  resolve: (token: string) => void;
  reject: (err: unknown) => void;
}> = [];

function flushQueue(error: unknown, token: string | null = null): void {
  for (const item of failedQueue) {
    if (error) {
      item.reject(error);
    } else if (token) {
      item.resolve(token);
    }
  }
  failedQueue = [];
}

apiClient.interceptors.request.use((config: InternalAxiosRequestConfig) => {
  const { accessToken, actionToken, actionUnlockExpiresAt, clearActionUnlock } =
    useAuthStore.getState();

  if (accessToken && config.headers) {
    config.headers.Authorization = `Bearer ${accessToken}`;
  }

  if (actionToken && actionUnlockExpiresAt && config.headers) {
    const nowSecs = Math.floor(Date.now() / 1000);
    if (actionUnlockExpiresAt > nowSecs) {
      config.headers["X-Action-Token"] = actionToken;
    } else {
      clearActionUnlock();
    }
  }

  return config;
});

apiClient.interceptors.response.use(
  (response) => response,
  async (error: AxiosError) => {
    const originalRequest = error.config as
      | (InternalAxiosRequestConfig & { _retry?: boolean })
      | undefined;

    const url = originalRequest?.url ?? "";
    const skipRefresh =
      url.includes("/api/v1/auth/login") ||
      url.includes("/api/v1/auth/setup") ||
      url.includes("/api/v1/auth/refresh") ||
      url.includes("/api/v1/auth/unlock-actions");

    if (
      error.response?.status === 401 &&
      originalRequest &&
      !originalRequest._retry &&
      !skipRefresh
    ) {
      if (isRefreshing) {
        return new Promise<string>((resolve, reject) => {
          failedQueue.push({ resolve, reject });
        }).then((newToken) => {
          originalRequest.headers.Authorization = `Bearer ${newToken}`;
          return apiClient(originalRequest);
        });
      }

      originalRequest._retry = true;
      isRefreshing = true;

      try {
        const { data } = await axios.post<AuthSessionResponse>(
          "/api/v1/auth/refresh",
          {},
          { withCredentials: true, timeout: 10_000 },
        );
        useAuthStore.getState().setSession(data.access_token, data.user);
        flushQueue(null, data.access_token);
        originalRequest.headers.Authorization = `Bearer ${data.access_token}`;
        return apiClient(originalRequest);
      } catch (refreshErr) {
        flushQueue(refreshErr, null);
        useAuthStore.getState().clearSession();
        queryClient.clear();
        return Promise.reject(refreshErr);
      } finally {
        isRefreshing = false;
      }
    }

    return Promise.reject(error);
  },
);
