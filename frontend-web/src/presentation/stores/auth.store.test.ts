import { useAuthStore } from "@/presentation/stores/auth.store";
import { beforeEach, describe, expect, it } from "vitest";

describe("useAuthStore (Ultra-Low RAM In-Memory Token Store)", () => {
  beforeEach(() => {
    localStorage.clear();
    useAuthStore.getState().clearSession();
  });

  it("stores accessToken and actionToken strictly in memory with zero localStorage leakage", () => {
    useAuthStore.getState().setSession("eddsa-access-token", {
      id: "user-1",
      username: "arya",
    });
    useAuthStore.getState().setActionUnlock("eddsa-action-token", 9999999999);

    expect(useAuthStore.getState().accessToken).toBe("eddsa-access-token");
    expect(useAuthStore.getState().actionToken).toBe("eddsa-action-token");
    expect(localStorage.length).toBe(0);
  });

  it("clears both session and action unlock state cleanly", () => {
    useAuthStore.getState().setSession("tok", { id: "u1", username: "arya" });
    useAuthStore.getState().setActionUnlock("act", 9999999999);

    useAuthStore.getState().clearActionUnlock();
    expect(useAuthStore.getState().actionToken).toBeNull();
    expect(useAuthStore.getState().accessToken).toBe("tok");

    useAuthStore.getState().clearSession();
    expect(useAuthStore.getState().accessToken).toBeNull();
    expect(useAuthStore.getState().user).toBeNull();
  });
});
