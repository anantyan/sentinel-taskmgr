import type { ProcessDetailItem } from "@/domain/entities/win32-control.entity";
import { DetailsPage } from "@/presentation/pages/DetailsPage";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const MOCK_DETAILS: ProcessDetailItem[] = [
  {
    pid: 4120,
    parent_pid: 100,
    name: "node.exe",
    status: "running",
    user: "arya",
    cpu_pct: 14.5,
    memory_bytes: 340 * 1024 * 1024,
    priority: "normal",
    affinity_mask: 0xfff,
    system_affinity_mask: 0xfff,
    efficiency_mode: false,
    suspended: false,
    exe_path: "C:\\Program Files\\Volta\\node.exe",
    is_protected: false,
  },
  {
    pid: 4,
    parent_pid: 0,
    name: "System",
    status: "running",
    user: "SYSTEM",
    cpu_pct: 0.8,
    memory_bytes: 64 * 1024 * 1024,
    priority: "high",
    affinity_mask: 0xfff,
    system_affinity_mask: 0xfff,
    efficiency_mode: false,
    suspended: false,
    exe_path: null,
    is_protected: true,
  },
];

vi.mock("@/application/hooks/use-win32-controls", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/application/hooks/use-win32-controls")>();
  return {
    ...actual,
    useProcessDetailsQuery: () => ({
      data: MOCK_DETAILS,
      isLoading: false,
      refetch: vi.fn(),
    }),
  };
});

function renderDetails() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <DetailsPage />
    </QueryClientProvider>,
  );
}

describe("DetailsPage (1:1 Windows 11 Details Controls)", () => {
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

  it("blocks controls on protected System PID 4 and opens 12-core Processor Affinity modal for user process", () => {
    renderDetails();

    const prioritySelect = screen.getByLabelText(/Set process priority/i);
    const affinityBtn = screen.getByRole("button", { name: /Set affinity/i });

    // Select protected System row -> controls remain disabled
    fireEvent.click(screen.getByText("System"));
    expect(prioritySelect).toBeDisabled();
    expect(affinityBtn).toBeDisabled();

    // Select node.exe -> controls enable & open 12-core Affinity dialog
    fireEvent.click(screen.getByText("node.exe"));
    expect(prioritySelect).toBeEnabled();
    expect(affinityBtn).toBeEnabled();

    fireEvent.click(affinityBtn);
    expect(screen.getByText(/Processor affinity — node\.exe/i)).toBeInTheDocument();
    expect(screen.getByText(/CPU 0/i)).toBeInTheDocument();
    expect(screen.getByText(/CPU 11/i)).toBeInTheDocument();

    const cpu0Checkbox = screen.getByLabelText(/CPU 0/i);
    expect(cpu0Checkbox).toBeChecked();
    fireEvent.click(cpu0Checkbox);
    expect(cpu0Checkbox).not.toBeChecked();
  });
});
