import { useSystemOverviewQuery } from "@/application/hooks/use-system";
import { useTerminateProcessMutation } from "@/application/hooks/use-telemetry-stream";
import { resolveHostCapabilities } from "@/domain/entities/pc-profile.entity";
import type { ProcessItem } from "@/domain/entities/telemetry.entity";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useLatestTelemetry, useTelemetryStatus } from "@/presentation/stores/telemetry.store";
import { type UpdateSpeed, useUiStore } from "@/presentation/stores/ui.store";
import {
  type ProcessSortDir,
  type ProcessSortKey,
  type ProcessViewMode,
  buildProcessRows,
} from "@/presentation/utils/process-tree";
import {
  formatMemoryMb,
  formatNetworkBitsPerSec,
  formatRateBps,
  getWin11HeatmapClass,
} from "@/presentation/utils/telemetry-format";
import {
  CaretDown,
  CaretRight,
  Info,
  LockKey,
  ShieldCheck,
  ShieldWarning,
  TreeStructure,
  X,
} from "@phosphor-icons/react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useMemo, useRef, useState } from "react";

interface PendingKillTarget {
  process: ProcessItem;
  tree: boolean;
  signal?: "term" | "kill";
}

export function ProcessesPage() {
  const { snapshot } = useLatestTelemetry();
  const streamStatus = useTelemetryStatus();
  const overviewQuery = useSystemOverviewQuery();
  const caps = resolveHostCapabilities(overviewQuery.data);
  const searchQuery = useUiStore((s) => s.searchQuery);
  const updateSpeed = useUiStore((s) => s.updateSpeed);
  const setUpdateSpeed = useUiStore((s) => s.setUpdateSpeed);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);
  const actionToken = useAuthStore((s) => s.actionToken);
  const actionExpiresAt = useAuthStore((s) => s.actionUnlockExpiresAt);

  const [viewMode, setViewMode] = useState<ProcessViewMode>("grouped");
  const [sortKey, setSortKey] = useState<ProcessSortKey>("cpu");
  const [sortDir, setSortDir] = useState<ProcessSortDir>("desc");
  const [collapsedSections, setCollapsedSections] = useState<Record<string, boolean>>({});
  const [expandedGroups, setExpandedGroups] = useState<Record<string, boolean>>({});
  const [selectedPid, setSelectedPid] = useState<number | null>(null);
  const [pendingKill, setPendingKill] = useState<PendingKillTarget | null>(null);
  const [feedback, setFeedback] = useState<{ kind: "ok" | "err"; message: string } | null>(null);

  const terminateMutation = useTerminateProcessMutation();
  const scrollParentRef = useRef<HTMLDivElement | null>(null);

  const processes = snapshot?.processes ?? [];

  const rows = useMemo(
    () =>
      buildProcessRows({
        processes,
        searchQuery,
        viewMode,
        sortKey,
        sortDir,
        collapsedSections,
        expandedGroups,
      }),
    [processes, searchQuery, viewMode, sortKey, sortDir, collapsedSections, expandedGroups],
  );

  const selectedProcess = useMemo(
    () => processes.find((p) => p.pid === selectedPid) ?? null,
    [processes, selectedPid],
  );

  const rowVirtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollParentRef.current,
    initialRect: { width: 960, height: 540 },
    estimateSize: (index) => {
      const row = rows[index];
      if (!row) return 38;
      if (row.kind === "section") return 32;
      return 38;
    },
    overscan: 8,
  });

  const handleSort = (key: ProcessSortKey) => {
    if (sortKey === key) {
      setSortDir((d) => (d === "desc" ? "asc" : "desc"));
    } else {
      setSortKey(key);
      setSortDir(key === "name" ? "asc" : "desc");
    }
  };

  const toggleSection = (category: string) => {
    setCollapsedSections((prev) => ({ ...prev, [category]: !prev[category] }));
  };

  const toggleGroup = (groupId: string) => {
    setExpandedGroups((prev) => ({ ...prev, [groupId]: !prev[groupId] }));
  };

  const isActionUnlocked = Boolean(
    actionToken && actionExpiresAt && actionExpiresAt > Math.floor(Date.now() / 1000),
  );

  const requestKill = (target: ProcessItem, tree: boolean, signal?: "term" | "kill") => {
    if (target.is_protected) {
      setFeedback({
        kind: "err",
        message: `${target.name} (PID ${target.pid}) dilindungi Anti-BSOD / Core OS Hard Whitelist.`,
      });
      return;
    }
    if (!isActionUnlocked) {
      setPinModalOpen(true);
      setFeedback({
        kind: "err",
        message: "Buka Action PIN Safety Lock terlebih dahulu sebelum menjalankan End Task.",
      });
      return;
    }
    setPendingKill({ process: target, tree, signal });
  };

  const confirmKill = async () => {
    if (!pendingKill) return;
    try {
      const result = await terminateMutation.mutateAsync({
        pid: pendingKill.process.pid,
        tree: pendingKill.tree,
        signal: pendingKill.signal,
      });
      setFeedback({
        kind: "ok",
        message: `${result.process_name} dihentikan (${result.terminated_pids.length} PID: ${result.terminated_pids.join(", ")}).`,
      });
      setPendingKill(null);
      setSelectedPid(null);
    } catch (err) {
      const msg =
        err instanceof Error
          ? err.message
          : caps.os_family === "windows"
            ? "Gagal menghentikan proses (periksa hak Administrator)."
            : "Gagal menghentikan proses (periksa hak root / sudo).";
      setFeedback({ kind: "err", message: msg });
      setPendingKill(null);
    }
  };

  const totalNetRx = snapshot?.networks.reduce((a, n) => a + n.rx_bytes_per_sec, 0) ?? 0;
  const totalNetTx = snapshot?.networks.reduce((a, n) => a + n.tx_bytes_per_sec, 0) ?? 0;
  const maxDiskPct = snapshot?.disks.reduce((m, d) => Math.max(m, d.active_time_pct), 0) ?? 0;

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-4">
      {/* Top 1:1 Task Manager Command & Summary Header */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--win-border)] pb-3.5">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-lg font-semibold tracking-tight">Processes</h1>
            <span className="font-mono-num rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[11px] text-[var(--win-text-secondary)]">
              {processes.length} processes
            </span>
            <span className="hidden text-[11px] text-[var(--win-text-secondary)] sm:inline">
              · Stream: {streamStatus}
            </span>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {/* Grouped vs Flat Toggle */}
          <div className="inline-flex rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] p-0.5 text-xs">
            <button
              type="button"
              onClick={() => setViewMode("grouped")}
              className={`rounded px-2.5 py-1 font-medium ${
                viewMode === "grouped"
                  ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                  : "text-[var(--win-text-secondary)] hover:text-[var(--win-text-primary)]"
              }`}
            >
              Grouped
            </button>
            <button
              type="button"
              onClick={() => setViewMode("flat")}
              className={`rounded px-2.5 py-1 font-medium ${
                viewMode === "flat"
                  ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                  : "text-[var(--win-text-secondary)] hover:text-[var(--win-text-primary)]"
              }`}
            >
              Flat
            </button>
          </div>

          {/* Update Speed */}
          <select
            aria-label="Update speed"
            value={updateSpeed}
            onChange={(e) => setUpdateSpeed(e.target.value as UpdateSpeed)}
            className="h-8 rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] px-2 text-xs text-[var(--win-text-primary)] focus:border-[var(--win-accent)] focus:outline-none"
          >
            <option value="high">Speed: High (0.5s)</option>
            <option value="normal">Speed: Normal (1s)</option>
            <option value="low">Speed: Low (2s)</option>
            <option value="paused">Speed: Paused</option>
          </select>

          {/* End / Stop Process */}
          {caps.supports_graceful_stop ? (
            <>
              <button
                type="button"
                disabled={!selectedProcess || selectedProcess.is_protected}
                onClick={() => selectedProcess && requestKill(selectedProcess, false, "term")}
                title={
                  selectedProcess?.is_protected
                    ? "Protected system process cannot be stopped"
                    : "Kirim SIGTERM (Stop graceful)"
                }
                className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-warning)]/45 bg-[var(--win-warning)]/12 px-3 text-xs font-semibold text-[var(--win-warning)] disabled:cursor-not-allowed disabled:opacity-40"
              >
                {selectedProcess && !isActionUnlocked && !selectedProcess.is_protected && (
                  <LockKey size={13} />
                )}
                <span>Stop (SIGTERM)</span>
              </button>

              <button
                type="button"
                disabled={!selectedProcess || selectedProcess.is_protected}
                onClick={() => selectedProcess && requestKill(selectedProcess, false, "kill")}
                title={
                  selectedProcess?.is_protected
                    ? "Protected system process cannot be terminated"
                    : "Kirim SIGKILL (Force Kill)"
                }
                className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-danger)]/40 bg-[var(--win-danger-bg)] px-3 text-xs font-semibold text-[var(--win-danger)] disabled:cursor-not-allowed disabled:opacity-40"
              >
                <span>Force Kill (SIGKILL)</span>
              </button>
            </>
          ) : (
            <button
              type="button"
              disabled={!selectedProcess || selectedProcess.is_protected}
              onClick={() => selectedProcess && requestKill(selectedProcess, false)}
              title={
                selectedProcess?.is_protected
                  ? "Protected system process cannot be terminated"
                  : "End selected process"
              }
              className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-danger)]/40 bg-[var(--win-danger-bg)] px-3 text-xs font-semibold text-[var(--win-danger)] disabled:cursor-not-allowed disabled:opacity-40"
            >
              {selectedProcess && !isActionUnlocked && !selectedProcess.is_protected && (
                <LockKey size={13} />
              )}
              <span>End task</span>
            </button>
          )}

          {/* End Process Tree */}
          <button
            type="button"
            disabled={!selectedProcess || selectedProcess.is_protected}
            onClick={() =>
              selectedProcess &&
              requestKill(selectedProcess, true, caps.supports_graceful_stop ? "kill" : undefined)
            }
            className="hidden h-8 items-center gap-1.5 rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] px-3 text-xs font-medium hover:bg-[var(--win-surface-elevated)] disabled:cursor-not-allowed disabled:opacity-40 sm:flex"
          >
            <TreeStructure size={14} />
            <span>End tree</span>
          </button>
        </div>
      </div>

      {/* Resource Column Summary Strip */}
      <div className="grid grid-cols-2 gap-2 rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-2.5 text-center sm:grid-cols-5">
        <div className="rounded-lg bg-[var(--win-surface-subtle)] px-2.5 py-2">
          <p className="font-mono-num text-sm font-bold text-[var(--win-accent)]">
            {snapshot ? `${snapshot.cpu.total_usage_pct.toFixed(0)}%` : "--"}
          </p>
          <p className="mt-0.5 text-[10px] font-medium text-[var(--win-text-secondary)]">CPU</p>
        </div>
        <div className="rounded-lg bg-[var(--win-surface-subtle)] px-2.5 py-2">
          <p className="font-mono-num text-sm font-bold text-[#B47CFF]">
            {snapshot ? `${snapshot.memory.usage_pct.toFixed(0)}%` : "--"}
          </p>
          <p className="mt-0.5 text-[10px] font-medium text-[var(--win-text-secondary)]">Memory</p>
        </div>
        <div className="rounded-lg bg-[var(--win-surface-subtle)] px-2.5 py-2">
          <p className="font-mono-num text-sm font-bold text-[var(--win-success)]">
            {snapshot ? `${maxDiskPct.toFixed(0)}%` : "--"}
          </p>
          <p className="mt-0.5 text-[10px] font-medium text-[var(--win-text-secondary)]">Disk</p>
        </div>
        <div className="rounded-lg bg-[var(--win-surface-subtle)] px-2.5 py-2">
          <p className="font-mono-num truncate text-sm font-bold text-[#D9822B]">
            {snapshot ? formatNetworkBitsPerSec(totalNetRx + totalNetTx) : "--"}
          </p>
          <p className="mt-0.5 text-[10px] font-medium text-[var(--win-text-secondary)]">Network</p>
        </div>
        <div className="col-span-2 rounded-lg bg-[var(--win-surface-subtle)] px-2.5 py-2 sm:col-span-1">
          <p className="font-mono-num text-sm font-bold text-[var(--win-accent)]">
            {snapshot ? `${snapshot.gpu.utilization_pct.toFixed(0)}%` : "--"}
          </p>
          <p className="mt-0.5 text-[10px] font-medium text-[var(--win-text-secondary)]">GPU</p>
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

      {/* Virtualized 1:1 Process Table */}
      <div className="overflow-hidden rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)]">
        {/* Table Column Headers */}
        <div className="hidden grid-cols-[minmax(200px,1fr)_90px_86px_108px_100px_76px] items-center border-b border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-4 py-2.5 text-[11px] font-semibold text-[var(--win-text-secondary)] md:grid">
          <button
            type="button"
            onClick={() => handleSort("name")}
            className="flex items-center gap-1 text-left hover:text-[var(--win-text-primary)]"
          >
            <span>Name</span>
            {sortKey === "name" && <span>{sortDir === "asc" ? "↑" : "↓"}</span>}
          </button>
          <span>Status</span>
          <button
            type="button"
            onClick={() => handleSort("cpu")}
            className="text-right hover:text-[var(--win-text-primary)]"
          >
            CPU {sortKey === "cpu" ? (sortDir === "asc" ? "↑" : "↓") : ""}
          </button>
          <button
            type="button"
            onClick={() => handleSort("memory")}
            className="text-right hover:text-[var(--win-text-primary)]"
          >
            Memory {sortKey === "memory" ? (sortDir === "asc" ? "↑" : "↓") : ""}
          </button>
          <button
            type="button"
            onClick={() => handleSort("disk")}
            className="text-right hover:text-[var(--win-text-primary)]"
          >
            Disk {sortKey === "disk" ? (sortDir === "asc" ? "↑" : "↓") : ""}
          </button>
          <span className="text-right">PID</span>
        </div>

        {/* Mobile Sort Pills */}
        <div className="flex items-center gap-1.5 border-b border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3.5 py-2.5 text-[11px] md:hidden">
          <span className="text-[var(--win-text-secondary)]">Sort:</span>
          {(["cpu", "memory", "disk", "name"] as ProcessSortKey[]).map((key) => (
            <button
              key={key}
              type="button"
              onClick={() => handleSort(key)}
              className={`rounded px-2 py-0.5 font-medium capitalize ${
                sortKey === key
                  ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                  : "bg-[var(--win-surface-elevated)] text-[var(--win-text-secondary)]"
              }`}
            >
              {key}
            </button>
          ))}
        </div>

        {!snapshot ? (
          <div className="p-8 text-center text-xs text-[var(--win-text-secondary)]">
            Menunggu aliran telemetri Windows dari node aktif...
          </div>
        ) : rows.length === 0 ? (
          <div className="p-8 text-center text-xs text-[var(--win-text-secondary)]">
            Tidak ada proses yang cocok dengan pencarian &ldquo;{searchQuery}&rdquo;.
          </div>
        ) : (
          <div
            ref={scrollParentRef}
            className="h-[calc(100dvh-355px)] min-h-[320px] overflow-y-auto md:h-[calc(100dvh-265px)]"
          >
            <div
              style={{
                height: `${rowVirtualizer.getTotalSize()}px`,
                width: "100%",
                position: "relative",
              }}
            >
              {rowVirtualizer.getVirtualItems().map((virtualRow) => {
                const row = rows[virtualRow.index];
                if (!row) return null;

                if (row.kind === "section") {
                  const collapsed = Boolean(collapsedSections[row.category]);
                  return (
                    <button
                      key={row.id}
                      type="button"
                      data-testid="virtual-process-section"
                      onClick={() => toggleSection(row.category)}
                      style={{
                        position: "absolute",
                        top: 0,
                        left: 0,
                        width: "100%",
                        height: `${virtualRow.size}px`,
                        transform: `translateY(${virtualRow.start}px)`,
                      }}
                      className="flex items-center gap-2 border-b border-[var(--win-border)] bg-[var(--win-surface-subtle)]/80 px-3 text-left text-xs font-semibold text-[var(--win-text-primary)] hover:bg-[var(--win-surface-elevated)]"
                    >
                      {collapsed ? <CaretRight size={13} /> : <CaretDown size={13} />}
                      <span>
                        {row.title} ({row.count})
                      </span>
                    </button>
                  );
                }

                if (row.kind === "group") {
                  const isSelected = selectedPid === row.primary.pid;
                  return (
                    <div
                      key={row.id}
                      data-testid="virtual-process-row"
                      style={{
                        position: "absolute",
                        top: 0,
                        left: 0,
                        width: "100%",
                        height: `${virtualRow.size}px`,
                        transform: `translateY(${virtualRow.start}px)`,
                      }}
                      className={`grid grid-cols-[1fr_auto_auto] items-center border-b border-[var(--win-border)]/70 px-3 text-xs md:grid-cols-[minmax(200px,1fr)_90px_86px_108px_100px_76px] ${
                        isSelected
                          ? "bg-[var(--win-accent)]/20"
                          : "hover:bg-[var(--win-surface-elevated)]/60"
                      }`}
                    >
                      <button
                        type="button"
                        aria-label={`Select process group ${row.name}`}
                        onClick={() => setSelectedPid(row.primary.pid)}
                        onDoubleClick={() => toggleGroup(row.id)}
                        className="absolute inset-0 z-0 cursor-pointer"
                      />

                      <div className="relative z-10 flex min-w-0 items-center gap-1.5 pr-2">
                        <button
                          type="button"
                          aria-label={`Expand ${row.name}`}
                          onClick={() => toggleGroup(row.id)}
                          className="flex h-5 w-5 shrink-0 items-center justify-center rounded hover:bg-[var(--win-surface-elevated)]"
                        >
                          {row.expanded ? <CaretDown size={12} /> : <CaretRight size={12} />}
                        </button>
                        <button
                          type="button"
                          onClick={() => setSelectedPid(row.primary.pid)}
                          onDoubleClick={() => toggleGroup(row.id)}
                          className="truncate text-left font-medium hover:underline"
                        >
                          {row.name}
                        </button>
                        <span className="font-mono-num shrink-0 rounded bg-[var(--win-surface-elevated)] px-1.5 py-0.5 text-[10px] text-[var(--win-text-secondary)]">
                          {row.count}
                        </span>
                      </div>

                      <span className="pointer-events-none relative z-10 hidden text-[11px] text-[var(--win-text-secondary)] md:inline">
                        Grouped
                      </span>

                      <div
                        className={`font-mono-num pointer-events-none relative z-10 ml-1 rounded px-2 py-1 text-right text-[11px] font-medium ${getWin11HeatmapClass(
                          row.cpu_pct,
                        )}`}
                      >
                        {row.cpu_pct.toFixed(1)}%
                      </div>

                      <div
                        className={`font-mono-num pointer-events-none relative z-10 ml-1 rounded px-2 py-1 text-right text-[11px] font-medium ${getWin11HeatmapClass(
                          snapshot.memory.total_bytes > 0
                            ? (row.memory_bytes / snapshot.memory.total_bytes) * 100 * 3
                            : 0,
                        )}`}
                      >
                        {formatMemoryMb(row.memory_bytes)}
                      </div>

                      <div className="font-mono-num pointer-events-none relative z-10 hidden px-2 py-1 text-right text-[11px] text-[var(--win-text-secondary)] md:block">
                        {formatRateBps(row.disk_bps)}
                      </div>

                      <span className="font-mono-num pointer-events-none relative z-10 hidden text-right text-[11px] text-[var(--win-text-secondary)] md:inline">
                        {row.primary.pid}
                      </span>
                    </div>
                  );
                }

                const proc = row.process;
                const isSelected = selectedPid === proc.pid;
                const memHeat =
                  snapshot.memory.total_bytes > 0
                    ? (proc.memory_bytes / snapshot.memory.total_bytes) * 100 * 3
                    : 0;
                const diskBps = proc.disk_read_bps + proc.disk_write_bps;

                return (
                  <button
                    key={row.id}
                    type="button"
                    data-testid="virtual-process-row"
                    onClick={() => setSelectedPid(proc.pid)}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${virtualRow.size}px`,
                      transform: `translateY(${virtualRow.start}px)`,
                    }}
                    className={`grid cursor-pointer grid-cols-[1fr_auto_auto] items-center border-b border-[var(--win-border)]/70 px-3 text-left text-xs md:grid-cols-[minmax(200px,1fr)_90px_86px_108px_100px_76px] ${
                      isSelected
                        ? "bg-[var(--win-accent)]/20"
                        : "hover:bg-[var(--win-surface-elevated)]/60"
                    }`}
                  >
                    <div
                      className={`flex min-w-0 items-center gap-1.5 pr-2 ${
                        row.indented ? "pl-6" : "pl-1"
                      }`}
                    >
                      {proc.is_protected && (
                        <ShieldCheck
                          size={14}
                          weight="fill"
                          className="shrink-0 text-[var(--win-success)]"
                          aria-label="Protected system process"
                        />
                      )}
                      <span className="truncate font-medium">{proc.name}</span>
                      <span className="font-mono-num text-[10px] text-[var(--win-text-secondary)] md:hidden">
                        #{proc.pid}
                      </span>
                    </div>

                    <span className="hidden text-[11px] capitalize text-[var(--win-text-secondary)] md:inline">
                      {proc.status}
                    </span>

                    <div
                      className={`font-mono-num ml-1 rounded px-2 py-1 text-right text-[11px] font-medium ${getWin11HeatmapClass(
                        proc.cpu_pct,
                      )}`}
                    >
                      {proc.cpu_pct.toFixed(1)}%
                    </div>

                    <div
                      className={`font-mono-num ml-1 rounded px-2 py-1 text-right text-[11px] font-medium ${getWin11HeatmapClass(
                        memHeat,
                      )}`}
                    >
                      {formatMemoryMb(proc.memory_bytes)}
                    </div>

                    <div className="font-mono-num hidden px-2 py-1 text-right text-[11px] text-[var(--win-text-secondary)] md:block">
                      {formatRateBps(diskBps)}
                    </div>

                    <span className="font-mono-num hidden text-right text-[11px] text-[var(--win-text-secondary)] md:inline">
                      {proc.pid}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>

      {/* Confirmation Dialog for End Task / End Tree */}
      {pendingKill && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-[2px]">
          <dialog
            open
            aria-labelledby="kill-confirm-title"
            className="static m-0 max-h-[90dvh] w-full max-w-sm overflow-y-auto rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-5 sm:p-6 text-[var(--win-text-primary)] shadow-2xl"
          >
            <div className="flex items-start gap-3">
              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md bg-[var(--win-danger-bg)] text-[var(--win-danger)]">
                <ShieldWarning size={20} weight="fill" />
              </div>
              <div>
                <h2 id="kill-confirm-title" className="text-sm font-semibold">
                  {pendingKill.tree
                    ? "Akhiri Process Tree?"
                    : pendingKill.signal === "term"
                      ? "Hentikan Proses (SIGTERM)?"
                      : pendingKill.signal === "kill"
                        ? "Paksa Hentikan Proses (SIGKILL)?"
                        : "Akhiri Proses?"}
                </h2>
                <p className="mt-1 text-xs text-[var(--win-text-secondary)]">
                  Target: <strong>{pendingKill.process.name}</strong> (PID{" "}
                  <span className="font-mono-num">{pendingKill.process.pid}</span>) · CPU{" "}
                  {pendingKill.process.cpu_pct.toFixed(1)}% · RAM{" "}
                  {formatMemoryMb(pendingKill.process.memory_bytes)}
                </p>
              </div>
            </div>

            <div className="mt-5 flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setPendingKill(null)}
                className="h-9 rounded-md border border-[var(--win-border)] px-3.5 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
              >
                Batal
              </button>
              <button
                type="button"
                disabled={terminateMutation.isPending}
                onClick={confirmKill}
                className="h-9 rounded-md bg-[#c42b1c] px-3.5 text-xs font-semibold text-white hover:bg-[#a92417] disabled:opacity-60"
              >
                {terminateMutation.isPending
                  ? "Menghentikan..."
                  : pendingKill.tree
                    ? "End Process Tree"
                    : pendingKill.signal === "term"
                      ? "Stop (SIGTERM)"
                      : pendingKill.signal === "kill"
                        ? "Force Kill (SIGKILL)"
                        : "End Task"}
              </button>
            </div>
          </dialog>
        </div>
      )}
    </div>
  );
}
