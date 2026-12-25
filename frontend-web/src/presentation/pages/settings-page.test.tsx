import type { AppPreferences, PcProfile } from "@/domain/entities/pc-profile.entity";
import { SettingsPage } from "@/presentation/pages/SettingsPage";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const MOCK_PROFILES: PcProfile[] = [
  {
    id: "local",
    name: "MAIN-PC",
    mode: "local",
    endpoint_url: null,
    has_token: false,
    rustdesk_id: null,
    os_label: "Windows 11 Home 26300",
    cpu_label: "AMD Ryzen 5 6600H",
    is_default: true,
    is_online: true,
    created_at: "2026-12-01T10:00:00Z",
    updated_at: "2026-12-01T10:00:00Z",
  },
  {
    id: "remote-1",
    name: "RenderRig-LAN",
    mode: "reverse",
    endpoint_url: null,
    has_token: true,
    rustdesk_id: "445 889 112",
    os_label: "Windows 11 Pro",
    cpu_label: "Ryzen 9 7950X",
    is_default: false,
    is_online: true,
    created_at: "2026-12-01T10:05:00Z",
    updated_at: "2026-12-01T10:05:00Z",
  },
];

const MOCK_PREFS: AppPreferences = {
  default_start_page: "/processes",
  update_speed: "normal",
  theme: "dark",
};

const mockUpdateSettingsMutateAsync = vi.fn().mockResolvedValue(MOCK_PREFS);

vi.mock("@/application/hooks/use-system", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/application/hooks/use-system")>();
  return {
    ...actual,
    usePcProfilesQuery: () => ({ data: MOCK_PROFILES, isLoading: false }),
    useSettingsQuery: () => ({ data: MOCK_PREFS, isLoading: false }),
    useUpdateSettingsMutation: () => ({ mutateAsync: mockUpdateSettingsMutateAsync }),
  };
});

function renderWithQuery(ui: React.ReactElement) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

describe("SettingsPage", () => {
  beforeEach(() => {
    mockUpdateSettingsMutateAsync.mockClear();
    act(() => {
      useUiStore.getState().setActivePcId("local");
      useUiStore.getState().setTheme("dark");
      useUiStore.getState().setDefaultStartPage("/processes");
      useUiStore.getState().setUpdateSpeed("normal");
      useAuthStore.getState().setActionUnlock("action-tok", Math.floor(Date.now() / 1000) + 300);
    });
  });

  it("renders Multi-PC profiles, RustDesk deep-link, non-deletable local guard, and switches active PC", () => {
    renderWithQuery(<SettingsPage />);

    expect(screen.getByRole("heading", { name: "MAIN-PC" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "RenderRig-LAN" })).toBeInTheDocument();

    // Local profile has no Delete button
    expect(screen.queryByRole("button", { name: "Delete MAIN-PC" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delete RenderRig-LAN" })).toBeInTheDocument();

    // RustDesk link strips whitespace properly
    const rustdeskLink = screen.getByRole("link", { name: /RustDesk/i });
    expect(rustdeskLink).toHaveAttribute("href", "rustdesk://445889112");

    // Switch PC updates activePcId in Zustand store
    fireEvent.click(screen.getByRole("button", { name: /Switch PC/i }));
    expect(useUiStore.getState().activePcId).toBe("remote-1");
  });

  it("switches Dark / Light theme, persists theme to settings API, and opens Add Remote PC modal", async () => {
    renderWithQuery(<SettingsPage />);

    fireEvent.click(screen.getByRole("button", { name: /Mica Light/i }));
    expect(useUiStore.getState().theme).toBe("light");
    expect(mockUpdateSettingsMutateAsync).toHaveBeenCalledWith({
      default_start_page: "/processes",
      update_speed: "normal",
      theme: "light",
    });
    expect(
      await screen.findByText(/Preferensi Task Manager disimpan ke SQLite/i),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Add Remote PC/i }));
    expect(screen.getByText(/Tambah Remote PC Target/i)).toBeInTheDocument();
  });
});
