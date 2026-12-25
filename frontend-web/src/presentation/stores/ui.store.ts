import {
  type AppPreferences,
  type StartPageRoute,
  type ThemeMode,
  type UpdateSpeed,
  resolveSafeStartPage,
  resolveSafeTheme,
  resolveSafeUpdateSpeed,
} from "@/domain/entities/pc-profile.entity";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";

export type { StartPageRoute, ThemeMode, UpdateSpeed };

const THEME_STORAGE_KEY = "sentinel.theme";
const SIDEBAR_STORAGE_KEY = "sentinel.sidebar_collapsed";

function readInitialTheme(): ThemeMode {
  try {
    const saved = localStorage.getItem(THEME_STORAGE_KEY);
    return saved === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

function readInitialCollapsed(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

export function applyDocumentTheme(theme: ThemeMode): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.classList.remove("dark", "light");
  root.classList.add(theme);
}

function persistAndApplyTheme(theme: ThemeMode): void {
  try {
    localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // Ignore storage failures in restricted contexts
  }
  applyDocumentTheme(theme);
}

interface UiState {
  theme: ThemeMode;
  sidebarCollapsed: boolean;
  activePcId: string;
  searchQuery: string;
  defaultStartPage: StartPageRoute;
  updateSpeed: UpdateSpeed;
  pinModalOpen: boolean;
  panicModalOpen: boolean;
  mobileMoreOpen: boolean;
  toggleTheme: () => void;
  setTheme: (theme: ThemeMode) => void;
  toggleSidebar: () => void;
  setActivePcId: (pcId: string) => void;
  setSearchQuery: (query: string) => void;
  setDefaultStartPage: (page: StartPageRoute) => void;
  setUpdateSpeed: (speed: UpdateSpeed) => void;
  hydratePreferences: (prefs: Partial<AppPreferences>) => void;
  setPinModalOpen: (open: boolean) => void;
  setPanicModalOpen: (open: boolean) => void;
  setMobileMoreOpen: (open: boolean) => void;
}

export const useUiStore = create<UiState>()((set, get) => ({
  theme: readInitialTheme(),
  sidebarCollapsed: readInitialCollapsed(),
  activePcId: "local",
  searchQuery: "",
  defaultStartPage: "/processes",
  updateSpeed: "normal",
  pinModalOpen: false,
  panicModalOpen: false,
  mobileMoreOpen: false,
  toggleTheme: () => {
    const next: ThemeMode = get().theme === "dark" ? "light" : "dark";
    persistAndApplyTheme(next);
    set({ theme: next });
  },
  setTheme: (theme) => {
    persistAndApplyTheme(theme);
    set({ theme });
  },
  toggleSidebar: () => {
    const next = !get().sidebarCollapsed;
    try {
      localStorage.setItem(SIDEBAR_STORAGE_KEY, String(next));
    } catch {
      // Ignore storage failures
    }
    set({ sidebarCollapsed: next });
  },
  setActivePcId: (activePcId) => set({ activePcId }),
  setSearchQuery: (searchQuery) => set({ searchQuery }),
  setDefaultStartPage: (defaultStartPage) => set({ defaultStartPage }),
  setUpdateSpeed: (updateSpeed) => set({ updateSpeed }),
  hydratePreferences: (prefs) => {
    const partial: Partial<UiState> = {};
    if (prefs.default_start_page !== undefined) {
      partial.defaultStartPage = resolveSafeStartPage(prefs.default_start_page);
    }
    if (prefs.update_speed !== undefined) {
      partial.updateSpeed = resolveSafeUpdateSpeed(prefs.update_speed);
    }
    if (prefs.theme !== undefined) {
      const nextTheme = resolveSafeTheme(prefs.theme);
      if (nextTheme) {
        persistAndApplyTheme(nextTheme);
        partial.theme = nextTheme;
      }
    }
    if (Object.keys(partial).length > 0) {
      set(partial);
    }
  },
  setPinModalOpen: (pinModalOpen) => set({ pinModalOpen }),
  setPanicModalOpen: (panicModalOpen) => set({ panicModalOpen }),
  setMobileMoreOpen: (mobileMoreOpen) => set({ mobileMoreOpen }),
}));

export const useUiShellState = () =>
  useUiStore(
    useShallow((s) => ({
      theme: s.theme,
      sidebarCollapsed: s.sidebarCollapsed,
      activePcId: s.activePcId,
      searchQuery: s.searchQuery,
      defaultStartPage: s.defaultStartPage,
      updateSpeed: s.updateSpeed,
      pinModalOpen: s.pinModalOpen,
      panicModalOpen: s.panicModalOpen,
      mobileMoreOpen: s.mobileMoreOpen,
    })),
  );
