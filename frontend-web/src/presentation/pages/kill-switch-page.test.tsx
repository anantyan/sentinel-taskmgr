import type {
  AuditLogEntry,
  EmergencyOffendersResponse,
  SpikeEvent,
  WatchdogRule,
  WhitelistResponse,
} from "@/domain/entities/watchdog.entity";
import { PanicReliefModal } from "@/presentation/components/kill-switch/PanicReliefModal";
import { KillSwitchPage } from "@/presentation/pages/KillSwitchPage";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const MOCK_RULES: WatchdogRule[] = [
  {
    id: "rule-1",
    pc_id: "local",
    name: "High CPU Spike Alert",
    enabled: true,
    metric: "total_cpu",
    threshold: 92,
    duration_secs: 15,
    process_pattern: null,
    action: "alert",
    cooldown_secs: 60,
    created_at: "2026-12-01T10:00:00Z",
    updated_at: "2026-12-01T10:00:00Z",
  },
];

const MOCK_WHITELIST: WhitelistResponse = {
  hard_locked: ["system", "csrss.exe", "lsass.exe", "dwm.exe"],
  custom: [
    {
      id: "wl-1",
      pc_id: "local",
      process_name: "Code.exe",
      reason: "VS Code",
      created_at: "2026-12-01T10:00:00Z",
    },
  ],
};

const MOCK_OFFENDERS: EmergencyOffendersResponse = {
  host_cpu_pct: 88.4,
  host_memory_pct: 79.1,
  offenders: [
    {
      pid: 7777,
      name: "blender.exe",
      cpu_pct: 68.5,
      memory_bytes: 3_200_000_000,
      memory_mb: 3051.7,
      category: "app",
      severity_score: 96.4,
      user: "arya",
    },
  ],
};

const MOCK_SPIKES: SpikeEvent[] = [
  {
    id: "sp-1",
    pc_id: "local",
    rule_id: "rule-1",
    metric: "process_cpu",
    observed_value: 91.2,
    process_name: "blender.exe",
    pid: 7777,
    action_taken: "throttled_ecoqos",
    created_at: "2026-12-01T10:05:00Z",
  },
];

const MOCK_AUDITS: AuditLogEntry[] = [
  {
    id: "aud-1",
    pc_id: "local",
    actor: "watchdog",
    action: "watchdog.throttle",
    target: "blender.exe (PID 7777)",
    outcome: "throttled_ecoqos",
    detail_json: null,
    created_at: "2026-12-01T10:05:00Z",
  },
];

vi.mock("@/application/hooks/use-kill-switch", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/application/hooks/use-kill-switch")>();
  return {
    ...actual,
    useWatchdogRulesQuery: () => ({ data: MOCK_RULES, isLoading: false }),
    useWhitelistQuery: () => ({ data: MOCK_WHITELIST, isLoading: false }),
    useOffendersQuery: () => ({ data: MOCK_OFFENDERS, isLoading: false }),
    useSpikeEventsQuery: () => ({ data: MOCK_SPIKES, isLoading: false }),
    useAuditLogsQuery: () => ({ data: MOCK_AUDITS, isLoading: false }),
  };
});

function renderWithQuery(ui: React.ReactElement) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

describe("KillSwitchPage & PanicReliefModal", () => {
  beforeEach(() => {
    useUiStore.getState().setPanicModalOpen(false);
    useAuthStore.getState().setActionUnlock("action-tok", Math.floor(Date.now() / 1000) + 300);
  });

  it("renders Watchdog Rules, Protected Whitelist & Spike/Audit Timeline tabs", () => {
    renderWithQuery(<KillSwitchPage />);

    expect(screen.getByText("High CPU Spike Alert")).toBeInTheDocument();
    expect(screen.getAllByText(/Alert Only/i).length).toBeGreaterThanOrEqual(1);

    fireEvent.click(screen.getByRole("button", { name: /Protected Whitelist/i }));
    expect(screen.getByText("csrss.exe")).toBeInTheDocument();
    expect(screen.getByText("Code.exe")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Spike & Audit Timeline/i }));
    expect(screen.getByText("blender.exe")).toBeInTheDocument();
    expect(screen.getByText("throttled_ecoqos")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Audit Trail/i }));
    expect(screen.getByText("watchdog.throttle")).toBeInTheDocument();
  });

  it("renders Emergency Relief Panic Modal with top offenders and all 4 escalation controls", () => {
    useUiStore.getState().setPanicModalOpen(true);
    renderWithQuery(<PanicReliefModal />);

    expect(screen.getByText(/Emergency Relief \(Kill Switch\)/i)).toBeInTheDocument();
    expect(screen.getByText("blender.exe")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Throttle \(EcoQoS\)/i })).toBeEnabled();
    expect(screen.getByRole("button", { name: /Trim Working Sets/i })).toBeEnabled();
    expect(screen.getByRole("button", { name: /Suspend Selected/i })).toBeEnabled();
    expect(screen.getByRole("button", { name: /Kill Process Tree/i })).toBeEnabled();
  });
});
