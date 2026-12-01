import { useSystemOverviewQuery } from "@/application/hooks/use-system";
import {
  useControlServiceMutation,
  useServicesQuery,
} from "@/application/hooks/use-win32-controls";
import { resolveHostCapabilities } from "@/domain/entities/pc-profile.entity";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import {
  ArrowClockwise,
  Info,
  LockKey,
  Play,
  ShieldCheck,
  ShieldWarning,
  Stop,
  X,
} from "@phosphor-icons/react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useMemo, useRef, useState } from "react";

type ServiceFilter = "all" | "running" | "stopped";

export function ServicesPage() {
  const servicesQuery = useServicesQuery();
  const overviewQuery = useSystemOverviewQuery();
  const caps = resolveHostCapabilities(overviewQuery.data);
  const controlMutation = useControlServiceMutation();
  const searchQuery = useUiStore((s) => s.searchQuery);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);
  const actionToken = useAuthStore((s) => s.actionToken);
  const actionExpiresAt = useAuthStore((s) => s.actionUnlockExpiresAt);

  const [statusFilter, setStatusFilter] = useState<ServiceFilter>("all");
  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{ kind: "ok" | "err"; message: string } | null>(null);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const items = servicesQuery.data ?? [];

  const filtered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return items.filter((svc) => {
      if (statusFilter === "running" && svc.status !== "running") return false;
      if (statusFilter === "stopped" && svc.status !== "stopped") return false;
      if (!q) return true;
      return (
        svc.name.toLowerCase().includes(q) ||
        svc.display_name.toLowerCase().includes(q) ||
        svc.description.toLowerCase().includes(q) ||
        (svc.pid !== null && String(svc.pid).includes(q))
      );
    });
  }, [items, statusFilter, searchQuery]);

  const selectedService = useMemo(
    () => items.find((s) => s.name === selectedName) ?? null,
    [items, selectedName],
  );

  const rowVirtualizer = useVirtualizer({
    count: filtered.length,
    getScrollElement: () => scrollRef.current,
    initialRect: { width: 960, height: 520 },
    estimateSize: () => 42,
    overscan: 8,
  });

  const isActionUnlocked = Boolean(
    actionToken && actionExpiresAt && actionExpiresAt > Math.floor(Date.now() / 1000),
  );

  const handleControl = async (action: "start" | "stop" | "restart") => {
    if (!selectedService) return;
    if (action !== "start" && selectedService.is_protected) {
      setFeedback({
        kind: "err",
        message: `Service inti Windows '${selectedService.name}' dilindungi Anti-BSOD Hard Whitelist.`,
      });
      return;
    }
    if (!isActionUnlocked) {
      setPinModalOpen(true);
      setFeedback({
        kind: "err",
        message: "Buka Action PIN Safety Lock terlebih dahulu untuk mengontrol Windows Services.",
      });
      return;
    }
    try {
      const res = await controlMutation.mutateAsync({ name: selectedService.name, action });
      setFeedback({
        kind: "ok",
        message: `Service ${res.name} (${res.action}) -> status: ${res.status}.`,
      });
    } catch (err) {
      setFeedback({
        kind: "err",
        message:
          err instanceof Error
            ? err.message
            : "Gagal mengeksekusi kontrol SCM (pastikan server berjalan sebagai Administrator).",
      });
    }
  };

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--win-border)] pb-3.5">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-lg font-semibold tracking-tight">Services</h1>
            <span className="font-mono-num rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[11px] text-[var(--win-text-secondary)]">
              {items.length} services
            </span>
          </div>
          <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
            {caps.service_manager === "systemd"
              ? "Linux systemd Unit Manager dengan perlindungan Anti-Crash Core Services."
              : caps.service_manager === "launchd"
                ? "macOS launchd Daemon/Agent Control dengan perlindungan System Services."
                : "Windows Service Control Manager (SCM) dengan perlindungan Anti-BSOD Core Services."}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <div className="inline-flex rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] p-0.5 text-xs">
            {(["all", "running", "stopped"] as ServiceFilter[]).map((f) => (
              <button
                key={f}
                type="button"
                onClick={() => setStatusFilter(f)}
                className={`rounded px-2.5 py-1 font-medium capitalize ${
                  statusFilter === f
                    ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                    : "text-[var(--win-text-secondary)] hover:text-[var(--win-text-primary)]"
                }`}
              >
                {f}
              </button>
            ))}
          </div>

          <button
            type="button"
            disabled={
              !selectedService || selectedService.status === "running" || controlMutation.isPending
            }
            onClick={() => void handleControl("start")}
            className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-success)]/40 bg-[var(--win-success)]/15 px-3 text-xs font-semibold text-[var(--win-success)] disabled:opacity-40"
          >
            {selectedService && !isActionUnlocked && <LockKey size={13} />}
            <Play size={13} weight="fill" />
            <span>Start</span>
          </button>

          <button
            type="button"
            disabled={
              !selectedService ||
              selectedService.is_protected ||
              selectedService.status === "stopped" ||
              controlMutation.isPending
            }
            onClick={() => void handleControl("stop")}
            className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-danger)]/40 bg-[var(--win-danger-bg)] px-3 text-xs font-semibold text-[var(--win-danger)] disabled:opacity-40"
          >
            <Stop size={13} weight="fill" />
            <span>Stop</span>
          </button>

          <button
            type="button"
            disabled={!selectedService || selectedService.is_protected || controlMutation.isPending}
            onClick={() => void handleControl("restart")}
            className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] px-3 text-xs font-medium hover:bg-[var(--win-surface-elevated)] disabled:opacity-40"
          >
            <ArrowClockwise size={14} />
            <span>Restart</span>
          </button>
        </div>
      </div>

      {overviewQuery.data && !overviewQuery.data.is_elevated && (
        <div className="flex items-center gap-2 rounded-md border border-[var(--win-warning)]/35 bg-[var(--win-warning)]/10 px-3 py-2 text-xs text-[var(--win-warning)]">
          <ShieldWarning size={16} className="shrink-0" />
          <span>
            Mode Standard User: pembacaan daftar Services aktif 100%, namun aksi{" "}
            <strong>Start / Stop / Restart</strong> membutuhkan hak{" "}
            {caps.os_family === "windows" ? "backend Administrator" : "sudo / root"}.
          </span>
        </div>
      )}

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
          <button type="button" onClick={() => setFeedback(null)} aria-label="Tutup pesan">
            <X size={14} />
          </button>
        </output>
      )}

      <div className="overflow-hidden rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)]">
        <div className="hidden grid-cols-[minmax(160px,220px)_72px_1fr_96px_90px] items-center border-b border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 py-2 text-[11px] font-semibold text-[var(--win-text-secondary)] md:grid">
          <span>Name</span>
          <span className="text-right">PID</span>
          <span className="pl-3">Description</span>
          <span>Status</span>
          <span>Start Type</span>
        </div>

        {servicesQuery.isLoading ? (
          <div className="p-8 text-center text-xs text-[var(--win-text-secondary)]">
            {caps.service_manager === "systemd"
              ? "Membaca Linux systemd Services..."
              : caps.service_manager === "launchd"
                ? "Membaca macOS launchd Daemons..."
                : "Membaca Windows Services (SCM)..."}
          </div>
        ) : (
          <div
            ref={scrollRef}
            className="h-[calc(100dvh-345px)] min-h-[320px] overflow-y-auto md:h-[calc(100dvh-260px)]"
          >
            <div
              style={{
                height: `${rowVirtualizer.getTotalSize()}px`,
                width: "100%",
                position: "relative",
              }}
            >
              {rowVirtualizer.getVirtualItems().map((vRow) => {
                const svc = filtered[vRow.index];
                if (!svc) return null;
                const isSelected = selectedName === svc.name;

                return (
                  <button
                    key={svc.name}
                    type="button"
                    data-testid="virtual-service-row"
                    onClick={() => setSelectedName(svc.name)}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${vRow.size}px`,
                      transform: `translateY(${vRow.start}px)`,
                    }}
                    className={`grid cursor-pointer grid-cols-[1fr_auto] items-center border-b border-[var(--win-border)]/70 px-3 text-left text-xs md:grid-cols-[minmax(160px,220px)_72px_1fr_96px_90px] ${
                      isSelected
                        ? "bg-[var(--win-accent)]/20"
                        : "hover:bg-[var(--win-surface-elevated)]/60"
                    }`}
                  >
                    <div className="flex min-w-0 items-center gap-1.5 pr-2">
                      {svc.is_protected && (
                        <ShieldCheck
                          size={14}
                          weight="fill"
                          className="shrink-0 text-[var(--win-success)]"
                        />
                      )}
                      <span className="truncate font-medium">{svc.name}</span>
                    </div>

                    <span className="font-mono-num hidden text-right text-[11px] text-[var(--win-text-secondary)] md:inline">
                      {svc.pid ?? "-"}
                    </span>

                    <span className="hidden truncate pl-3 text-[11px] text-[var(--win-text-secondary)] md:inline">
                      {svc.description || svc.display_name}
                    </span>

                    <div>
                      <span
                        className={`rounded px-2 py-0.5 text-[10px] font-semibold capitalize ${
                          svc.status === "running"
                            ? "bg-[var(--win-success)]/15 text-[var(--win-success)]"
                            : "bg-[var(--win-surface-elevated)] text-[var(--win-text-secondary)]"
                        }`}
                      >
                        {svc.status.replace("_", " ")}
                      </span>
                    </div>

                    <span className="hidden text-[11px] capitalize text-[var(--win-text-secondary)] md:inline">
                      {svc.start_type}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
