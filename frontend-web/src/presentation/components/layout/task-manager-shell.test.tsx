import { TaskManagerShell } from "@/presentation/components/layout/TaskManagerShell";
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
import { beforeEach, describe, expect, it } from "vitest";

async function renderShellAt(initialPath = "/processes") {
  const rootRoute = createRootRoute({
    component: () => (
      <TaskManagerShell>
        <Outlet />
      </TaskManagerShell>
    ),
  });

  const paths = [
    "/processes",
    "/performance",
    "/startup",
    "/users",
    "/details",
    "/services",
    "/kill-switch",
    "/settings",
  ] as const;

  const childRoutes = paths.map((p) =>
    createRoute({
      getParentRoute: () => rootRoute,
      path: p,
      component: () => <div data-testid="active-view">{p}</div>,
    }),
  );

  const testRouter = createRouter({
    routeTree: rootRoute.addChildren(childRoutes),
    history: createMemoryHistory({ initialEntries: [initialPath] }),
  });

  await testRouter.load();

  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={testRouter} />
    </QueryClientProvider>,
  );
}

describe("TaskManagerShell", () => {
  beforeEach(() => {
    localStorage.clear();
    useUiStore.getState().setTheme("dark");
    useAuthStore.getState().clearSession();
  });

  it("renders all 8 Windows 11 Task Manager navigation tabs, PC switcher, Safety Lock & theme toggle", async () => {
    await renderShellAt("/processes");

    await waitFor(() => {
      expect(screen.getByTestId("active-view")).toHaveTextContent("/processes");
    });

    const expectedLabels = [
      "Processes",
      "Performance",
      "Startup apps",
      "Users",
      "Details",
      "Services",
      "Kill Switch",
      "Settings",
    ];

    for (const label of expectedLabels) {
      expect(screen.getAllByText(label).length).toBeGreaterThanOrEqual(1);
    }

    expect(screen.getByLabelText("Active remote PC profile")).toBeInTheDocument();
    expect(screen.getByLabelText("Safety Lock Terkunci")).toBeInTheDocument();

    const themeBtn = screen.getByLabelText(/Ganti tema ke light mode/i);
    fireEvent.click(themeBtn);
    expect(useUiStore.getState().theme).toBe("light");
    expect(document.documentElement.classList.contains("light")).toBe(true);
  });
});
