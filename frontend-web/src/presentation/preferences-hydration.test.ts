import { hydrateStartPageAndPreferences } from "@/application/hooks/use-system";
import { queryClient } from "@/application/query-client";
import { resolveSafeStartPage } from "@/domain/entities/pc-profile.entity";
import { apiClient } from "@/infrastructure/http/axios.client";
import { useUiStore } from "@/presentation/stores/ui.store";
import { beforeEach, describe, expect, it, vi } from "vitest";

describe("preferences hydration", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    queryClient.clear();
    localStorage.clear();
    document.documentElement.classList.remove("dark", "light");
    useUiStore.getState().setTheme("dark");
    useUiStore.getState().setDefaultStartPage("/processes");
    useUiStore.getState().setUpdateSpeed("normal");
  });

  it("resolveSafeStartPage accepts valid routes and falls back for invalid values", () => {
    expect(resolveSafeStartPage("/performance")).toBe("/performance");
    expect(resolveSafeStartPage("/settings")).toBe("/settings");
    expect(resolveSafeStartPage("https://evil.test")).toBe("/processes");
    expect(resolveSafeStartPage("/unknown")).toBe("/processes");
    expect(resolveSafeStartPage("")).toBe("/processes");
  });

  it("hydrateStartPageAndPreferences hydrates store, document class, localStorage, and returns start page", async () => {
    vi.spyOn(apiClient, "get").mockResolvedValueOnce({
      data: {
        default_start_page: "/performance",
        update_speed: "low",
        theme: "light",
      },
    });

    const target = await hydrateStartPageAndPreferences();

    expect(target).toBe("/performance");
    expect(useUiStore.getState().defaultStartPage).toBe("/performance");
    expect(useUiStore.getState().updateSpeed).toBe("low");
    expect(useUiStore.getState().theme).toBe("light");
    expect(document.documentElement.classList.contains("light")).toBe(true);
    expect(localStorage.getItem("sentinel.theme")).toBe("light");
  });

  it("hydrateStartPageAndPreferences falls back to /processes when GET /api/v1/settings fails", async () => {
    vi.spyOn(apiClient, "get").mockRejectedValue(new Error("network error"));

    const target = await hydrateStartPageAndPreferences();

    expect(target).toBe("/processes");
    expect(useUiStore.getState().defaultStartPage).toBe("/processes");
  });
});
