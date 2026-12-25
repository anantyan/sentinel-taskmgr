import { bootstrapAuthSession } from "@/application/hooks/use-auth";
import { hydrateStartPageAndPreferences } from "@/application/hooks/use-system";
import { TaskManagerShell } from "@/presentation/components/layout/TaskManagerShell";
import { AuthPage } from "@/presentation/pages/AuthPage";
import { DetailsPage } from "@/presentation/pages/DetailsPage";
import { KillSwitchPage } from "@/presentation/pages/KillSwitchPage";
import { PerformancePage } from "@/presentation/pages/PerformancePage";
import { ProcessesPage } from "@/presentation/pages/ProcessesPage";
import { ServicesPage } from "@/presentation/pages/ServicesPage";
import { SettingsPage } from "@/presentation/pages/SettingsPage";
import { StartupAppsPage } from "@/presentation/pages/StartupAppsPage";
import { UsersPage } from "@/presentation/pages/UsersPage";
import { useAuthStore } from "@/presentation/stores/auth.store";
import {
  Outlet,
  createRootRoute,
  createRoute,
  createRouter,
  redirect,
} from "@tanstack/react-router";

const rootRoute = createRootRoute({
  component: () => <Outlet />,
});

const authRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/auth",
  beforeLoad: async () => {
    const ok = await bootstrapAuthSession();
    if (ok && useAuthStore.getState().accessToken) {
      const target = await hydrateStartPageAndPreferences();
      throw redirect({ to: target });
    }
  },
  component: AuthPage,
});

const protectedLayoutRoute = createRoute({
  getParentRoute: () => rootRoute,
  id: "protected-shell",
  beforeLoad: async () => {
    const ok = await bootstrapAuthSession();
    if (!ok || !useAuthStore.getState().accessToken) {
      throw redirect({ to: "/auth" });
    }
  },
  component: () => (
    <TaskManagerShell>
      <Outlet />
    </TaskManagerShell>
  ),
});

const indexRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/",
  beforeLoad: async () => {
    const target = await hydrateStartPageAndPreferences();
    throw redirect({ to: target });
  },
});

const processesRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/processes",
  component: ProcessesPage,
});

const performanceRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/performance",
  component: PerformancePage,
});

const startupRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/startup",
  component: StartupAppsPage,
});

const usersRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/users",
  component: UsersPage,
});

const detailsRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/details",
  component: DetailsPage,
});

const servicesRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/services",
  component: ServicesPage,
});

const killSwitchRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/kill-switch",
  component: KillSwitchPage,
});

const settingsRoute = createRoute({
  getParentRoute: () => protectedLayoutRoute,
  path: "/settings",
  component: SettingsPage,
});

const routeTree = rootRoute.addChildren([
  authRoute,
  protectedLayoutRoute.addChildren([
    indexRoute,
    processesRoute,
    performanceRoute,
    startupRoute,
    usersRoute,
    detailsRoute,
    servicesRoute,
    killSwitchRoute,
    settingsRoute,
  ]),
]);

export const router = createRouter({
  routeTree,
  defaultPreload: "intent",
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
