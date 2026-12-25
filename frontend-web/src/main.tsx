import { hydrateStartPageAndPreferences } from "@/application/hooks/use-system";
import { queryClient } from "@/application/query-client";
import { router } from "@/presentation/router";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { applyDocumentTheme, useUiStore } from "@/presentation/stores/ui.store";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode, useEffect } from "react";
import { createRoot } from "react-dom/client";
import "@/presentation/styles/index.css";

applyDocumentTheme(useUiStore.getState().theme);

function AppRoot() {
  const accessToken = useAuthStore((s) => s.accessToken);
  const bootstrapped = useAuthStore((s) => s.bootstrapped);

  useEffect(() => {
    if (!bootstrapped) return;
    let cancelled = false;
    const currentPath = router.state.location.pathname;
    if (!accessToken && currentPath !== "/auth") {
      void router.navigate({ to: "/auth" });
    } else if (accessToken && currentPath === "/auth") {
      void hydrateStartPageAndPreferences().then((target) => {
        if (!cancelled && router.state.location.pathname === "/auth") {
          void router.navigate({ to: target });
        }
      });
    }
    return () => {
      cancelled = true;
    };
  }, [accessToken, bootstrapped]);

  return <RouterProvider router={router} />;
}

const rootElement = document.getElementById("root");
if (rootElement) {
  createRoot(rootElement).render(
    <StrictMode>
      <QueryClientProvider client={queryClient}>
        <AppRoot />
      </QueryClientProvider>
    </StrictMode>,
  );
}
