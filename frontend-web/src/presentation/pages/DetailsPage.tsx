import { useSystemOverviewQuery } from "@/application/hooks/use-system";
import { useTerminateProcessMutation } from "@/application/hooks/use-telemetry-stream";
import {
  useProcessDetailsQuery,
  useSetAffinityMutation,
  useSetEfficiencyMutation,
  useSetPriorityMutation,
  useSuspendResumeMutation,
} from "@/application/hooks/use-win32-controls";
import { resolveHostCapabilities } from "@/domain/entities/pc-profile.entity";
import type { ProcessDetailItem, ProcessPriority } from "@/domain/entities/win32-control.entity";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { formatMemoryMb } from "@/presentation/utils/telemetry-format";
import {
  Cpu,
  Info,
  Leaf,
  LockKey,
  Pause,
  Play,
  ShieldCheck,
  Skull,
  TreeStructure,
  X,
} from "@phosphor-icons/react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useMemo, useRef, useState } from "react";

type DetailSortKey = "name" | "pid" | "cpu" | "memory" | "priority";
type SortDir = "asc" | "desc";

const PRIORITY_RANK: Record<ProcessPriority, number> = {
  idle: 1,
  below_normal: 2,
  normal: 3,
  above_normal: 4,
  high: 5,
  realtime: 6,
  unknown: 0,
};

const PRIORITY_LABELS: Record<ProcessPriority, string> = {
  idle: "Idle",
  below_normal: "Below normal",
  normal: "Normal",
  above_normal: "Above normal",
  high: "High",
  realtime: "Realtime",
  unknown: "Unknown",
};

function countActiveCores(mask: number): number {
  let count = 0;
  let m = mask >>> 0;
  while (m > 0) {
    count += m & 1;
    m >>>= 1;
  }
  return count;
}

function getCoreBitCount(systemMask: number): number {
  let highest = 0;
  let temp = systemMask;
  while (temp > 0 && highest < 31) {
    highest += 1;
    temp = Math.floor(temp / 2);
  }
  return Math.max(1, highest);
}

export function DetailsPage() {
  const detailsQuery = useProcessDetailsQuery();
  const overviewQuery = useSystemOverviewQuery();
  const caps = resolveHostCapabilities(overviewQuery.data);
  const searchQuery = useUiStore((s) => s.searchQuery);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);
  const actionToken = useAuthStore((s) => s.actionToken);
  const actionExpiresAt = useAuthStore((s) => s.actionUnlockExpiresAt);

  const [sortKey, setSortKey] = useState<DetailSortKey>("cpu");
  const [sortDir, setSortDir] = useState<SortDir>("desc");
  const [selectedPid, setSelectedPid] = useState<number | null>(null);
  const [affinityDraftMask, setAffinityDraftMask] = useState<number | null>(null);
  const [affinityTarget, setAffinityTarget] = useState<ProcessDetailItem | null>(null);
  const [feedback, setFeedback] = useState<{ kind: "ok" | "err"; message: string } | null>(null);

  const priorityMutation = useSetPriorityMutation();
  const affinityMutation = useSetAffinityMutation();
  const efficiencyMutation = useSetEfficiencyMutation();
  const suspendMutation = useSuspendResumeMutation();
  const terminateMutation = useTerminateProcessMutation();

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const items = detailsQuery.data ?? [];

  const filteredSorted = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const filtered = q
      ? items.filter(
          (p) =>
            p.name.toLowerCase().includes(q) ||
            String(p.pid).includes(q) ||
            (p.user?.toLowerCase().includes(q) ?? false),
        )
      : items;

    return [...filtered].sort((a, b) => {
      let cmp = 0;
      switch (sortKey) {
        case "name":
          cmp = a.name.localeCompare(b.name);
          break;
        case "pid":
          cmp = a.pid - b.pid;
          break;
        case "memory":
          cmp = a.memory_bytes - b.memory_bytes;
          break;
        case "priority":
          cmp = PRIORITY_RANK[a.priority] - PRIORITY_RANK[b.priority];
          break;
        case "cpu":
          cmp = a.cpu_pct - b.cpu_pct;
          break;
      }
      return sortDir === "asc" ? cmp : -cmp;
    });
  }, [items, searchQuery, sortKey, sortDir]);

  const selected = useMemo(
    () => items.find((p) => p.pid === selectedPid) ?? null,
    [items, selectedPid],
  );

  const rowVirtualizer = useVirtualizer({
    count: filteredSorted.length,
    getScrollElement: () => scrollRef.current,
    initialRect: { width: 960, height: 520 },
    estimateSize: () => 40,
    overscan: 8,
  });

  const isActionUnlocked = Boolean(
    actionToken && actionExpiresAt && actionExpiresAt > Math.floor(Date.now() / 1000),
  );

  const ensureUnlockedOrWarn = (target: ProcessDetailItem): boolean => {
    if (target.is_protected) {
      setFeedback({
        kind: "err",
        message: `${target.name} (PID ${target.pid}) dilindungi Anti-BSOD Hard Whitelist.`,
      });
      return false;
    }
    if (!isActionUnlocked) {
      setPinModalOpen(true);
      setFeedback({
        kind: "err",
        message: "Buka Action PIN Safety Lock terlebih dahulu untuk mengubah kontrol PID.",
      });
      return false;
    }
    return true;
  };

  const handleSort = (key: DetailSortKey) => {
    if (sortKey === key) {
      setSortDir((d) => (d === "desc" ? "asc" : "desc"));
    } else {
      setSortKey(key);
      setSortDir(key === "name" || key === "pid" ? "asc" : "desc");
    }
  };

  const handlePriorityChange = async (priority: string) => {
    if (!selected || !ensureUnlockedOrWarn(selected)) return;
    try {
      const res = await priorityMutation.mutateAsync({ pid: selected.pid, priority });
      setFeedback({
        kind: "ok",
        message: `Priority ${res.process_name} (PID ${res.pid}) diubah ke ${res.detail}.`,
      });
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal mengubah priority proses.",
      });
    }
  };

  const openAffinityModal = () => {
    if (!selected || !ensureUnlockedOrWarn(selected)) return;
    setAffinityTarget(selected);
    setAffinityDraftMask(selected.affinity_mask);
  };

  const saveAffinityMask = async () => {
    if (!affinityTarget || affinityDraftMask === null || affinityDraftMask === 0) return;
    try {
      const res = await affinityMutation.mutateAsync({
        pid: affinityTarget.pid,
        affinity_mask: affinityDraftMask,
      });
      setFeedback({
        kind: "ok",
        message: `CPU Affinity ${res.process_name} (PID ${res.pid}) diset ke ${res.detail}.`,
      });
      setAffinityTarget(null);
      setAffinityDraftMask(null);
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal mengubah CPU affinity.",
      });
    }
  };

  const handleToggleEfficiency = async () => {
    if (!selected || !ensureUnlockedOrWarn(selected)) return;
    const nextEnabled = !selected.efficiency_mode;
    try {
      const res = await efficiencyMutation.mutateAsync({
        pid: selected.pid,
        enabled: nextEnabled,
      });
      setFeedback({
        kind: "ok",
        message: `Efficiency mode (EcoQoS) ${res.process_name}: ${res.detail}.`,
      });
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal mengubah Efficiency mode.",
      });
    }
  };

  const handleToggleSuspend = async () => {
    if (!selected || !ensureUnlockedOrWarn(selected)) return;
    const suspend = !selected.suspended;
    try {
      const res = await suspendMutation.mutateAsync({ pid: selected.pid, suspend });
      setFeedback({
        kind: "ok",
        message: `${res.process_name} (PID ${res.pid}) -> ${res.detail}.`,
      });
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal mengubah status suspend proses.",
      });
    }
  };

  const handleTerminate = async (tree: boolean) => {
    if (!selected || !ensureUnlockedOrWarn(selected)) return;
    try {
      const res = await terminateMutation.mutateAsync({ pid: selected.pid, tree });
      setFeedback({
        kind: "ok",
        message: `${res.process_name} dihentikan (${res.terminated_pids.length} PID).`,
      });
      setSelectedPid(null);
      void detailsQuery.refetch();
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal menghentikan proses.",
      });
    }
  };

  const coreCount = affinityTarget ? getCoreBitCount(affinityTarget.system_affinity_mask) : 0;
  const coreToggleItems = Array.from({ length: coreCount }, (_, index) => ({
    key: `aff-core-${index}`,
    index,
    bitMask: 1 << index,
  }));

  const controlsDisabled = !selected || selected.is_protected;

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--win-border)] pb-3.5">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-lg font-semibold tracking-tight">Details</h1>
            <span className="font-mono-num rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[11px] text-[var(--win-text-secondary)]">
              {items.length} PIDs
            </span>
            {!caps.supports_affinity && (
              <span
                data-testid="affinity-unsupported-badge"
                className="rounded border border-[var(--win-warning)]/40 bg-[var(--win-warning)]/10 px-2 py-0.5 text-[11px] font-medium text-[var(--win-warning)]"
              >
                Affinity tidak didukung di macOS
              </span>
            )}
          </div>
          <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
            {caps.os_variant} · Kontrol Priority, {caps.supports_affinity ? "CPU Affinity, " : ""}
            {caps.throttle_label}, Suspend &amp; Terminate.
          </p>
        </div>

        {/* Selected PID Action Toolbar */}
        <div className="flex flex-wrap items-center gap-1.5">
          <select
            aria-label="Set process priority"
            disabled={controlsDisabled || !caps.supports_priority || priorityMutation.isPending}
            value={selected?.priority ?? "normal"}
            onChange={(e) => void handlePriorityChange(e.target.value)}
            className="h-8 rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] px-2 text-xs text-[var(--win-text-primary)] disabled:opacity-40"
          >
            <option value="idle">Priority: Idle</option>
            <option value="below_normal">Priority: Below normal</option>
            <option value="normal">Priority: Normal</option>
            <option value="above_normal">Priority: Above normal</option>
            <option value="high">Priority: High</option>
          </select>

          <button
            type="button"
            disabled={controlsDisabled || !caps.supports_affinity}
            title={
              !caps.supports_affinity
                ? "CPU Affinity tidak didukung kernel XNU macOS"
                : "Atur CPU core affinity mask"
            }
            onClick={openAffinityModal}
            className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] px-2.5 text-xs font-medium hover:bg-[var(--win-surface-elevated)] disabled:cursor-not-allowed disabled:opacity-40"
          >
            <Cpu size={14} className="text-[var(--win-accent)]" />
            <span>Set affinity</span>
          </button>

          <button
            type="button"
            disabled={controlsDisabled || !caps.supports_efficiency || efficiencyMutation.isPending}
            onClick={() => void handleToggleEfficiency()}
            className={`flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium disabled:opacity-40 ${
              selected?.efficiency_mode
                ? "border-[var(--win-success)]/50 bg-[var(--win-success)]/15 text-[var(--win-success)]"
                : "border-[var(--win-border)] bg-[var(--win-surface)] hover:bg-[var(--win-surface-elevated)]"
            }`}
          >
            <Leaf size={14} weight={selected?.efficiency_mode ? "fill" : "regular"} />
            <span>{caps.throttle_label}</span>
          </button>

          <button
            type="button"
            disabled={controlsDisabled || suspendMutation.isPending}
            onClick={() => void handleToggleSuspend()}
            className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] px-2.5 text-xs font-medium hover:bg-[var(--win-surface-elevated)] disabled:opacity-40"
          >
            {selected?.suspended ? <Play size={14} /> : <Pause size={14} />}
            <span>{selected?.suspended ? "Resume" : "Suspend"}</span>
          </button>

          <button
            type="button"
            disabled={controlsDisabled || terminateMutation.isPending}
            onClick={() => void handleTerminate(false)}
            className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-danger)]/40 bg-[var(--win-danger-bg)] px-2.5 text-xs font-semibold text-[var(--win-danger)] disabled:opacity-40"
          >
            {selected && !isActionUnlocked && !selected.is_protected ? (
              <LockKey size={13} />
            ) : (
              <Skull size={14} />
            )}
            <span>End task</span>
          </button>

          <button
            type="button"
            disabled={controlsDisabled || terminateMutation.isPending}
            onClick={() => void handleTerminate(true)}
            className="hidden h-8 items-center gap-1.5 rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] px-2.5 text-xs font-medium hover:bg-[var(--win-surface-elevated)] disabled:opacity-40 sm:flex"
          >
            <TreeStructure size={14} />
            <span>End tree</span>
          </button>
        </div>
      </div>

      {feedback && (
        <output
          className={`flex items-center justify-between gap-2 rounded-md border px-3 py-2 text-xs ${
            feedback.kind === "ok"
              ? "border-[var(--win-success)]/40 bg-[var(--win-success)]/10 text-[var(--win-success)]"
              : "border-[var(--win-danger)]/40 bg-[var(--win-danger-bg)] text-[var(--win-danger)]"
          }`}
        >
          <span className="flex items-center gap-2">
            <Info size={15} />
            {feedback.message}
          </span>
          <button
            type="button"
            onClick={() => setFeedback(null)}
            aria-label="Tutup pesan"
            className="opacity-70 hover:opacity-100"
          >
            <X size={14} />
          </button>
        </output>
      )}

      {/* Virtualized Details PID Table */}
      <div className="overflow-hidden rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)]">
        <div className="hidden grid-cols-[minmax(180px,1fr)_70px_96px_110px_70px_96px_110px_78px] items-center border-b border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 py-2 text-[11px] font-semibold text-[var(--win-text-secondary)] md:grid">
          <button type="button" onClick={() => handleSort("name")} className="text-left">
            Name {sortKey === "name" ? (sortDir === "asc" ? "↑" : "↓") : ""}
          </button>
          <button type="button" onClick={() => handleSort("pid")} className="text-right">
            PID {sortKey === "pid" ? (sortDir === "asc" ? "↑" : "↓") : ""}
          </button>
          <span className="pl-2">Status</span>
          <span>User</span>
          <button type="button" onClick={() => handleSort("cpu")} className="text-right">
            CPU {sortKey === "cpu" ? (sortDir === "asc" ? "↑" : "↓") : ""}
          </button>
          <button type="button" onClick={() => handleSort("memory")} className="text-right">
            Memory {sortKey === "memory" ? (sortDir === "asc" ? "↑" : "↓") : ""}
          </button>
          <button type="button" onClick={() => handleSort("priority")} className="pl-2 text-left">
            Priority {sortKey === "priority" ? (sortDir === "asc" ? "↑" : "↓") : ""}
          </button>
          <span className="text-right">Affinity</span>
        </div>

        {detailsQuery.isLoading ? (
          <div className="p-8 text-center text-xs text-[var(--win-text-secondary)]">
            Membaca metadata Win32 Details (Priority &amp; Affinity)...
          </div>
        ) : (
          <div
            ref={scrollRef}
            className="h-[calc(100dvh-340px)] min-h-[320px] overflow-y-auto md:h-[calc(100dvh-250px)]"
          >
            <div
              style={{
                height: `${rowVirtualizer.getTotalSize()}px`,
                width: "100%",
                position: "relative",
              }}
            >
              {rowVirtualizer.getVirtualItems().map((vRow) => {
                const item = filteredSorted[vRow.index];
                if (!item) return null;
                const isSelected = selectedPid === item.pid;

                return (
                  <button
                    key={item.pid}
                    type="button"
                    data-testid="virtual-detail-row"
                    onClick={() => setSelectedPid(item.pid)}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${vRow.size}px`,
                      transform: `translateY(${vRow.start}px)`,
                    }}
                    className={`grid cursor-pointer grid-cols-[1fr_auto_auto] items-center border-b border-[var(--win-border)]/70 px-3 text-left text-xs md:grid-cols-[minmax(180px,1fr)_70px_96px_110px_70px_96px_110px_78px] ${
                      isSelected
                        ? "bg-[var(--win-accent)]/20"
                        : "hover:bg-[var(--win-surface-elevated)]/60"
                    }`}
                  >
                    <div className="flex min-w-0 items-center gap-1.5 pr-2">
                      {item.is_protected && (
                        <ShieldCheck
                          size={14}
                          weight="fill"
                          className="shrink-0 text-[var(--win-success)]"
                        />
                      )}
                      {item.efficiency_mode && (
                        <Leaf
                          size={13}
                          weight="fill"
                          className="shrink-0 text-[var(--win-success)]"
                        />
                      )}
                      <span className="truncate font-medium">{item.name}</span>
                    </div>

                    <span className="font-mono-num text-right text-[11px] text-[var(--win-text-secondary)]">
                      {item.pid}
                    </span>

                    <span className="hidden truncate pl-2 text-[11px] capitalize text-[var(--win-text-secondary)] md:inline">
                      {item.status}
                    </span>

                    <span className="hidden truncate text-[11px] text-[var(--win-text-secondary)] md:inline">
                      {item.user ?? "-"}
                    </span>

                    <span className="font-mono-num hidden text-right text-[11px] md:inline">
                      {item.cpu_pct.toFixed(1)}%
                    </span>

                    <span className="font-mono-num ml-2 text-right text-[11px]">
                      {formatMemoryMb(item.memory_bytes)}
                    </span>

                    <span className="hidden truncate pl-2 text-[11px] text-[var(--win-text-secondary)] md:inline">
                      {PRIORITY_LABELS[item.priority]}
                    </span>

                    <span className="font-mono-num hidden text-right text-[11px] text-[var(--win-text-secondary)] md:inline">
                      {countActiveCores(item.affinity_mask)} cores
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>

      {/* Processor Affinity Bitmask Modal */}
      {affinityTarget && affinityDraftMask !== null && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-[2px]">
          <dialog
            open
            aria-labelledby="affinity-modal-title"
            className="static m-0 max-h-[90dvh] w-full max-w-md overflow-y-auto rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-5 sm:p-6 text-[var(--win-text-primary)] shadow-2xl"
          >
            <div className="flex items-start justify-between gap-2">
              <div>
                <h2 id="affinity-modal-title" className="text-sm font-semibold">
                  Processor affinity — {affinityTarget.name}
                </h2>
                <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
                  Pilih logical processor yang boleh menjalankan PID {affinityTarget.pid}.
                </p>
              </div>
              <button
                type="button"
                onClick={() => {
                  setAffinityTarget(null);
                  setAffinityDraftMask(null);
                }}
                aria-label="Tutup dialog affinity"
                className="flex h-8 w-8 items-center justify-center rounded-md text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)]"
              >
                <X size={16} />
              </button>
            </div>

            <div className="mt-4 space-y-3">
              <label className="flex cursor-pointer items-center gap-2 border-b border-[var(--win-border)] pb-2 text-xs font-medium">
                <input
                  type="checkbox"
                  checked={affinityDraftMask === affinityTarget.system_affinity_mask}
                  onChange={(e) => {
                    if (e.target.checked) {
                      setAffinityDraftMask(affinityTarget.system_affinity_mask);
                    } else {
                      setAffinityDraftMask(1);
                    }
                  }}
                />
                <span>&lt;All Processors&gt; ({coreCount} logical processors)</span>
              </label>

              <div className="grid grid-cols-3 gap-2">
                {coreToggleItems.map((core) => {
                  const checked = (affinityDraftMask & core.bitMask) !== 0;
                  return (
                    <label
                      key={core.key}
                      className="flex cursor-pointer items-center gap-2 rounded border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 py-1.5 text-xs"
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={(e) => {
                          if (e.target.checked) {
                            setAffinityDraftMask(affinityDraftMask | core.bitMask);
                          } else {
                            const next = affinityDraftMask & ~core.bitMask;
                            if (next !== 0) {
                              setAffinityDraftMask(next);
                            }
                          }
                        }}
                      />
                      <span className="font-mono-num">CPU {core.index}</span>
                    </label>
                  );
                })}
              </div>
            </div>

            <div className="mt-5 flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => {
                  setAffinityTarget(null);
                  setAffinityDraftMask(null);
                }}
                className="h-9 rounded-md border border-[var(--win-border)] px-3.5 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
              >
                Batal
              </button>
              <button
                type="button"
                disabled={affinityMutation.isPending || affinityDraftMask === 0}
                onClick={() => void saveAffinityMask()}
                className="h-9 rounded-md bg-[var(--win-accent)] px-4 text-xs font-semibold text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)] disabled:opacity-60"
              >
                {affinityMutation.isPending ? "Menyimpan..." : "Terapkan Affinity"}
              </button>
            </div>
          </dialog>
        </div>
      )}
    </div>
  );
}
