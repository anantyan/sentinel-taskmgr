import { useOffendersQuery, usePanicReliefMutation } from "@/application/hooks/use-kill-switch";
import type { PanicReliefMode, PanicReliefResult } from "@/domain/entities/watchdog.entity";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { formatBytes } from "@/presentation/utils/telemetry-format";
import { Broom, Leaf, LockKey, Pause, ShieldWarning, Skull, X } from "@phosphor-icons/react";
import { useEffect, useState } from "react";

export function PanicReliefModal() {
  const open = useUiStore((s) => s.panicModalOpen);
  const setOpen = useUiStore((s) => s.setPanicModalOpen);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);
  const actionToken = useAuthStore((s) => s.actionToken);
  const actionExpiresAt = useAuthStore((s) => s.actionUnlockExpiresAt);

  const offendersQuery = useOffendersQuery(open);
  const {
    mutateAsync: panicMutateAsync,
    isPending: isPanicPending,
    reset: resetPanicMutation,
  } = usePanicReliefMutation();

  const [selectedPids, setSelectedPids] = useState<number[]>([]);
  const [seededForOpen, setSeededForOpen] = useState(false);
  const [result, setResult] = useState<PanicReliefResult | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!open) {
      setSelectedPids([]);
      setSeededForOpen(false);
      setResult(null);
      setErrorMsg(null);
      resetPanicMutation();
      return;
    }

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, resetPanicMutation, setOpen]);

  const offenders = offendersQuery.data?.offenders ?? [];

  useEffect(() => {
    if (open && !seededForOpen && offenders.length > 0) {
      setSelectedPids(offenders.slice(0, 3).map((o) => o.pid));
      setSeededForOpen(true);
    }
  }, [open, offenders, seededForOpen]);

  if (!open) return null;

  const isActionUnlocked = Boolean(
    actionToken && actionExpiresAt && actionExpiresAt > Math.floor(Date.now() / 1000),
  );

  const togglePid = (pid: number) => {
    setSelectedPids((prev) =>
      prev.includes(pid) ? prev.filter((id) => id !== pid) : [...prev, pid],
    );
  };

  const runPanicAction = async (mode: PanicReliefMode) => {
    if (!isActionUnlocked) {
      setPinModalOpen(true);
      setErrorMsg("Buka Action PIN Safety Lock terlebih dahulu sebelum mengeksekusi Panic Relief.");
      return;
    }
    setErrorMsg(null);
    try {
      const res = await panicMutateAsync({
        mode,
        target_pids: mode === "trim_ram" ? undefined : selectedPids,
        top_n: 3,
      });
      setResult(res);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : "Gagal mengeksekusi Emergency Relief.");
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-end justify-center bg-black/65 p-0 backdrop-blur-[2px] sm:items-center sm:p-4">
      <dialog
        open
        aria-labelledby="panic-modal-title"
        className="static m-0 max-h-[90dvh] w-full max-w-lg overflow-y-auto rounded-t-2xl border border-[var(--win-border)] bg-[var(--win-surface)] p-5 sm:p-6 text-[var(--win-text-primary)] shadow-2xl sm:rounded-xl"
      >
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-[var(--win-danger-bg)] text-[var(--win-danger)]">
              <ShieldWarning size={22} weight="fill" />
            </div>
            <div>
              <h2 id="panic-modal-title" className="text-sm font-bold">
                Emergency Relief (Kill Switch)
              </h2>
              <p className="text-xs text-[var(--win-text-secondary)]">
                Eskalasi cepat non-system · CPU{" "}
                <span className="font-mono-num font-semibold text-[var(--win-text-primary)]">
                  {offendersQuery.data ? `${offendersQuery.data.host_cpu_pct.toFixed(0)}%` : "--"}
                </span>{" "}
                · RAM{" "}
                <span className="font-mono-num font-semibold text-[var(--win-text-primary)]">
                  {offendersQuery.data
                    ? `${offendersQuery.data.host_memory_pct.toFixed(0)}%`
                    : "--"}
                </span>
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={() => setOpen(false)}
            aria-label="Tutup Emergency Relief"
            className="flex h-9 w-9 items-center justify-center rounded-md text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)]"
          >
            <X size={17} />
          </button>
        </div>

        {/* Selectable Top Offenders */}
        <div className="mt-4">
          <p className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-[var(--win-text-secondary)]">
            Top Non-Protected Offenders ({selectedPids.length} dipilih)
          </p>
          <div className="max-h-52 space-y-1.5 overflow-y-auto pr-1">
            {offendersQuery.isLoading ? (
              <div className="rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-4 text-center text-xs text-[var(--win-text-secondary)]">
                Memindai proses pemakan CPU/RAM tertinggi...
              </div>
            ) : (
              offenders.slice(0, 8).map((cand) => {
                const checked = selectedPids.includes(cand.pid);
                return (
                  <label
                    key={cand.pid}
                    className={`flex min-h-[44px] cursor-pointer items-center justify-between gap-2 rounded-md border px-3 py-2 text-xs ${
                      checked
                        ? "border-[var(--win-accent)] bg-[var(--win-accent)]/10"
                        : "border-[var(--win-border)] bg-[var(--win-surface-subtle)]"
                    }`}
                  >
                    <span className="flex min-w-0 items-center gap-2.5">
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => togglePid(cand.pid)}
                      />
                      <span className="truncate font-medium">{cand.name}</span>
                      <span className="font-mono-num text-[10px] text-[var(--win-text-secondary)]">
                        #{cand.pid}
                      </span>
                    </span>
                    <span className="font-mono-num shrink-0 text-[11px] text-[var(--win-text-secondary)]">
                      {cand.cpu_pct.toFixed(1)}% · {cand.memory_mb.toFixed(0)} MB
                    </span>
                  </label>
                );
              })
            )}
          </div>
        </div>

        {/* Graduated Escalation Actions (>= 44px touch targets) */}
        <div className="mt-4 grid grid-cols-2 gap-2">
          <button
            type="button"
            disabled={isPanicPending || selectedPids.length === 0}
            onClick={() => void runPanicAction("throttle_top")}
            className="flex min-h-[44px] items-center justify-center gap-2 rounded-md border border-[var(--win-accent)]/45 bg-[var(--win-accent)]/15 px-3 text-xs font-semibold text-[var(--win-accent)] disabled:opacity-45"
          >
            <Leaf size={16} weight="fill" />
            <span>Throttle (EcoQoS)</span>
          </button>

          <button
            type="button"
            disabled={isPanicPending}
            onClick={() => void runPanicAction("trim_ram")}
            className="flex min-h-[44px] items-center justify-center gap-2 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-xs font-semibold hover:bg-[var(--win-surface-elevated)] disabled:opacity-45"
          >
            <Broom size={16} />
            <span>Trim Working Sets</span>
          </button>

          <button
            type="button"
            disabled={isPanicPending || selectedPids.length === 0}
            onClick={() => void runPanicAction("suspend_top")}
            className="flex min-h-[44px] items-center justify-center gap-2 rounded-md border border-[var(--win-warning)]/45 bg-[var(--win-warning)]/15 px-3 text-xs font-semibold text-[var(--win-warning)] disabled:opacity-45"
          >
            <Pause size={16} />
            <span>Suspend Selected</span>
          </button>

          <button
            type="button"
            disabled={isPanicPending || selectedPids.length === 0}
            onClick={() => void runPanicAction("kill_tree_top")}
            className="flex min-h-[44px] items-center justify-center gap-2 rounded-md bg-[#c42b1c] px-3 text-xs font-semibold text-white hover:bg-[#a92417] disabled:opacity-45"
          >
            {!isActionUnlocked ? <LockKey size={15} /> : <Skull size={16} weight="fill" />}
            <span>Kill Process Tree</span>
          </button>
        </div>

        {errorMsg && (
          <output className="mt-3 block rounded-md bg-[var(--win-danger-bg)] p-2.5 text-xs text-[var(--win-danger)]">
            {errorMsg}
          </output>
        )}

        {result && (
          <output className="mt-3 block rounded-md border border-[var(--win-success)]/40 bg-[var(--win-success)]/10 p-3 text-xs">
            <p className="font-semibold text-[var(--win-success)]">
              Eksekusi selesai ({result.mode.replace("_", " ")})
            </p>
            {result.trimmed_processes > 0 && (
              <p className="mt-1">
                Trim RAM: {result.trimmed_processes} proses · dibebaskan{" "}
                {formatBytes(result.reclaimed_bytes)}
              </p>
            )}
            {result.affected.length > 0 && (
              <p className="mt-1 text-[var(--win-text-secondary)]">
                Target: {result.affected.map((a) => `${a.name} (${a.outcome})`).join(", ")}
              </p>
            )}
          </output>
        )}
      </dialog>
    </div>
  );
}
