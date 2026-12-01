import type { AuthUser } from "@/domain/entities/auth.entity";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";

interface AuthState {
  accessToken: string | null;
  user: AuthUser | null;
  actionToken: string | null;
  actionUnlockExpiresAt: number | null;
  bootstrapped: boolean;
  setSession: (accessToken: string, user: AuthUser) => void;
  setAccessToken: (accessToken: string) => void;
  setActionUnlock: (actionToken: string, expiresAt: number) => void;
  clearActionUnlock: () => void;
  markBootstrapped: () => void;
  clearSession: () => void;
}

export const useAuthStore = create<AuthState>()((set) => ({
  accessToken: null,
  user: null,
  actionToken: null,
  actionUnlockExpiresAt: null,
  bootstrapped: false,
  setSession: (accessToken, user) => set({ accessToken, user, bootstrapped: true }),
  setAccessToken: (accessToken) => set({ accessToken }),
  setActionUnlock: (actionToken, expiresAt) =>
    set({ actionToken, actionUnlockExpiresAt: expiresAt }),
  clearActionUnlock: () => set({ actionToken: null, actionUnlockExpiresAt: null }),
  markBootstrapped: () => set({ bootstrapped: true }),
  clearSession: () =>
    set({
      accessToken: null,
      user: null,
      actionToken: null,
      actionUnlockExpiresAt: null,
      bootstrapped: true,
    }),
}));

export const useAuthUser = () => useAuthStore(useShallow((s) => s.user));

export const useActionUnlockState = () =>
  useAuthStore(
    useShallow((s) => ({
      actionToken: s.actionToken,
      expiresAt: s.actionUnlockExpiresAt,
    })),
  );
