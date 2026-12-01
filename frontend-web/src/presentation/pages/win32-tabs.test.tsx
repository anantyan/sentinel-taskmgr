import type {
  StartupAppItem,
  WindowsServiceItem,
  WindowsUserSession,
} from "@/domain/entities/win32-control.entity";
import { ServicesPage } from "@/presentation/pages/ServicesPage";
import { StartupAppsPage } from "@/presentation/pages/StartupAppsPage";
import { UsersPage } from "@/presentation/pages/UsersPage";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  Outlet,
  RouterProvider,
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
} from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const MOCK_STARTUP: StartupAppItem[] = [
  {
    id: "hkcu:OneDrive",
    name: "OneDrive",
    command: '"C:\\Users\\arya\\AppData\\Local\\Microsoft\\OneDrive\\OneDrive.exe" /background',
    scope: "hkcu",
    enabled: true,
    registry_path: "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
    requires_elevation: false,
  },
  {
    id: "hklm:RtkAudUService",
    name: "RtkAudUService",
    command: "C:\\Windows\\System32\\RtkAudUService64.exe",
    scope: "hklm",
    enabled: false,
    registry_path: "HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
    requires_elevation: true,
  },
];

const MOCK_USERS: WindowsUserSession[] = [
  {
    username: "arya",
    session_id: 1,
    session_state: "Active",
    process_count: 42,
    cpu_pct: 21.4,
    memory_bytes: 4200 * 1024 * 1024,
    disk_bps: 1024 * 512,
    top_processes: [
      {
        pid: 1010,
        name: "chrome.exe",
        cpu_pct: 12.1,
        memory_bytes: 950 * 1024 * 1024,
        is_protected: false,
      },
    ],
  },
];

const MOCK_SERVICES: WindowsServiceItem[] = [
  {
    name: "RpcSs",
    display_name: "Remote Procedure Call (RPC)",
    description: "Core Windows RPC endpoint mapper",
    pid: 880,
    status: "running",
    start_type: "auto",
    is_protected: true,
  },
  {
    name: "Spooler",
    display_name: "Print Spooler",
    description: "Manages print jobs in the queue",
    pid: null,
    status: "stopped",
    start_type: "manual",
    is_protected: false,
  },
];

vi.mock("@/application/hooks/use-system", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/application/hooks/use-system")>();
  return {
    ...actual,
    useSystemOverviewQuery: () => ({
      data: { is_elevated: false },
    }),
  };
});

vi.mock("@/application/hooks/use-win32-controls", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/application/hooks/use-win32-controls")>();
  return {
    ...actual,
    useStartupAppsQuery: () => ({ data: MOCK_STARTUP, isLoading: false }),
    useUsersSessionsQuery: () => ({ data: MOCK_USERS, isLoading: false }),
    useServicesQuery: () => ({ data: MOCK_SERVICES, isLoading: false }),
  };
});

function renderWithQuery(ui: React.ReactElement) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

async function renderUsersInRouter() {
  const rootRoute = createRootRoute({ component: () => <Outlet /> });
  const usersRoute = createRoute({
    getParentRoute: () => rootRoute,
    path: "/users",
    component: UsersPage,
  });
  const detailsRoute = createRoute({
    getParentRoute: () => rootRoute,
    path: "/details",
    component: () => <div>Details</div>,
  });
  const router = createRouter({
    routeTree: rootRoute.addChildren([usersRoute, detailsRoute]),
    history: createMemoryHistory({ initialEntries: ["/users"] }),
  });
  await router.load();
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

describe("Phase 3 Win32 Tabs (Startup, Users, Services)", () => {
  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(960);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(520);
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      width: 960,
      height: 520,
      top: 0,
      left: 0,
      bottom: 520,
      right: 960,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    } as DOMRect);
    useUiStore.getState().setSearchQuery("");
    useAuthStore.getState().setActionUnlock("action-tok", Math.floor(Date.now() / 1000) + 300);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders StartupAppsPage with scope filtering and Enabled/Disabled status", () => {
    renderWithQuery(<StartupAppsPage />);

    expect(screen.getByText("OneDrive")).toBeInTheDocument();
    expect(screen.getByText("RtkAudUService")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Current User/i }));
    expect(screen.getByText("OneDrive")).toBeInTheDocument();
    expect(screen.queryByText("RtkAudUService")).not.toBeInTheDocument();
  });

  it("renders UsersPage and expands session to display top processes", async () => {
    await renderUsersInRouter();

    await waitFor(() => {
      expect(screen.getByText("arya")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByText("arya"));
    expect(screen.getByText("chrome.exe")).toBeInTheDocument();
    expect(screen.getByText(/PID 1010/i)).toBeInTheDocument();
  });

  it("renders ServicesPage with status filter and disables Stop/Restart on protected RpcSs", () => {
    renderWithQuery(<ServicesPage />);

    expect(screen.getByText("RpcSs")).toBeInTheDocument();
    expect(screen.getByText("Spooler")).toBeInTheDocument();

    const stopBtn = screen.getByRole("button", { name: /^Stop$/i });
    const startBtn = screen.getByRole("button", { name: /^Start$/i });

    // Protected running RpcSs -> Stop disabled
    fireEvent.click(screen.getByText("RpcSs"));
    expect(stopBtn).toBeDisabled();

    // Stopped Spooler -> Start enabled
    fireEvent.click(screen.getByText("Spooler"));
    expect(startBtn).toBeEnabled();

    // Filter Running -> Spooler hidden
    fireEvent.click(screen.getByRole("button", { name: /^running$/i }));
    expect(screen.getByText("RpcSs")).toBeInTheDocument();
    expect(screen.queryByText("Spooler")).not.toBeInTheDocument();
  });
});
