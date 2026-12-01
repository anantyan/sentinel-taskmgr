import { useSystemOverviewQuery } from "@/application/hooks/use-system";
import {
  useStartupAppsQuery,
  useToggleStartupMutation,
} from "@/application/hooks/use-win32-controls";
import { resolveHostCapabilities } from "@/domain/entities/pc-profile.entity";
import type { StartupAppItem } from "@/domain/entities/win32-control.entity";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { Info, Lightning, LockKey, ShieldWarning, X } from "@phosphor-icons/react";
import { useMemo, useState } from "react";

type StartupFilter = "all" | "enabled" | "disabled" | "hkcu" | "hklm";

export function StartupAppsPage() {
  const startupQuery = useStartupAppsQuery();
  const overviewQuery = useSystemOverviewQuery();
  const caps = resolveHostCapabilities(overviewQuery.data);
  const toggleMutation = useToggleStartupMutation();
  const searchQuery = useUiStore((s) => s.searchQuery);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);
  const actionToken = useAuthStore((s) => s.actionToken);
  const actionExpiresAt = useAuthStore((s) => s.actionUnlockExpiresAt);

  const [filter, setFilter] = useState<StartupFilter>("all");
  const [feedback, setFeedback] = useState<{ kind: "ok" | "err"; message: string } | null>(null);

  const isActionUnlocked = Boolean(
    actionToken && actionExpiresAt && actionExpiresAt > Math.floor(Date.now() / 1000),
  );

  const items = startupQuery.data ?? [];
  const filtered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return items.filter((item) => {
      if (filter === "enabled" && !item.enabled) return false;
      if (filter === "disabled" && item.enabled) return false;
      if (filter === "hkcu" && item.scope !== "hkcu" && item.scope !== "user") return false;
      if (filter === "hklm" && item.scope !== "hklm" && item.scope !== "system") return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.command.toLowerCase().includes(q) ||
        item.registry_path.toLowerCase().includes(q)
      );
    });
  }, [items, filter, searchQuery]);

  const handleToggle = async (item: StartupAppItem) => {
    if (!isActionUnlocked) {
      setPinModalOpen(true);
      setFeedback({
        kind: "err",
        message: "Buka Action PIN Safety Lock terlebih dahulu untuk mengubah Startup apps.",
      });
      return;
    }

    try {
      const updated = await toggleMutation.mutateAsync({
        scope: item.scope,
        name: item.name,
        enabled: !item.enabled,
      });
      setFeedback({
        kind: "ok",
        message: `${updated.name} sekarang berstatus ${updated.enabled ? "Enabled" : "Disabled"}.`,
      });
    } catch (err) {
      setFeedback({
        kind: "err",
        message:
          err instanceof Error
            ? err.message
            : "Gagal mengubah registry StartupApproved (butuh hak Admin untuk HKLM).",
      });
    }
  };

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--win-border)] pb-3.5">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-lg font-semibold tracking-tight">Startup apps</h1>
            <span className="font-mono-num rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[11px] text-[var(--win-text-secondary)]">
              {items.length} entries
            </span>
          </div>
          <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
            {caps.startup_manager === "xdg_systemd"
              ? "Kelola entri autostart Linux XDG (~/.config/autostart & /etc/xdg/autostart)."
              : caps.startup_manager === "launchagents"
                ? "Kelola entri macOS LaunchAgents & LaunchDaemons (.plist)."
                : "Kelola entri autostart Windows Registry HKCU & HKLM (StartupApproved\\Run)."}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-1 rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] p-0.5 text-xs">
          {(
            [
              { id: "all", label: "All" },
              { id: "enabled", label: "Enabled" },
              { id: "disabled", label: "Disabled" },
              { id: "hkcu", label: "Current User" },
              {
                id: "hklm",
                label: caps.os_family === "windows" ? "Machine (HKLM)" : "System (Root)",
              },
            ] as Array<{ id: StartupFilter; label: string }>
          ).map((pill) => (
            <button
              key={pill.id}
              type="button"
              onClick={() => setFilter(pill.id)}
              className={`rounded px-2.5 py-1 font-medium ${
                filter === pill.id
                  ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                  : "text-[var(--win-text-secondary)] hover:text-[var(--win-text-primary)]"
              }`}
            >
              {pill.label}
            </button>
          ))}
        </div>
      </div>

      {overviewQuery.data && !overviewQuery.data.is_elevated && (
        <div className="flex items-center gap-2 rounded-md border border-[var(--win-warning)]/35 bg-[var(--win-warning)]/10 px-3 py-2 text-xs text-[var(--win-warning)]">
          <ShieldWarning size={16} className="shrink-0" />
          <span>
            {caps.os_family === "windows" ? (
              <>
                Mode Standard User: entri <strong>HKCU (Current User)</strong> bisa diubah langsung,
                sedangkan <strong>HKLM (Machine)</strong> memerlukan Administrator.
              </>
            ) : (
              <>
                Mode Standard User: entri <strong>User</strong> bisa diubah langsung, sedangkan
                entri <strong>System</strong> memerlukan hak sudo / root.
              </>
            )}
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
        <div className="hidden grid-cols-[minmax(180px,240px)_110px_1fr_96px_110px] items-center border-b border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-4 py-2 text-[11px] font-semibold text-[var(--win-text-secondary)] md:grid">
          <span>Name</span>
          <span>Scope</span>
          <span>Command</span>
          <span>Status</span>
          <span className="text-right">Action</span>
        </div>

        {startupQuery.isLoading ? (
          <div className="p-8 text-center text-xs text-[var(--win-text-secondary)]">
            {caps.startup_manager === "xdg_systemd"
              ? "Membaca XDG Autostart Entries..."
              : caps.startup_manager === "launchagents"
                ? "Membaca macOS LaunchAgents..."
                : "Membaca Windows Startup Registry..."}
          </div>
        ) : filtered.length === 0 ? (
          <div className="p-8 text-center text-xs text-[var(--win-text-secondary)]">
            Tidak ada startup app yang cocok dengan filter.
          </div>
        ) : (
          <div className="divide-y divide-[var(--win-border)]">
            {filtered.map((item) => (
              <div
                key={item.id}
                className="grid grid-cols-1 items-center gap-2 px-4 py-3 text-xs md:grid-cols-[minmax(180px,240px)_110px_1fr_96px_110px]"
              >
                <div className="flex items-center gap-2 font-medium">
                  <Lightning
                    size={15}
                    className={
                      item.enabled ? "text-[var(--win-accent)]" : "text-[var(--win-text-secondary)]"
                    }
                  />
                  <span className="truncate">{item.name}</span>
                </div>

                <div>
                  <span className="font-mono-num rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[10px] uppercase text-[var(--win-text-secondary)]">
                    {item.scope}
                  </span>
                </div>

                <p
                  className="font-mono-num truncate text-[11px] text-[var(--win-text-secondary)]"
                  title={item.command}
                >
                  {item.command || "-"}
                </p>

                <div>
                  <span
                    className={`rounded px-2 py-0.5 text-[11px] font-semibold ${
                      item.enabled
                        ? "bg-[var(--win-success)]/15 text-[var(--win-success)]"
                        : "bg-[var(--win-surface-elevated)] text-[var(--win-text-secondary)]"
                    }`}
                  >
                    {item.enabled ? "Enabled" : "Disabled"}
                  </span>
                </div>

                <div className="flex justify-end">
                  <button
                    type="button"
                    disabled={toggleMutation.isPending}
                    onClick={() => void handleToggle(item)}
                    className="flex h-8 items-center gap-1.5 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
                  >
                    {!isActionUnlocked && <LockKey size={13} />}
                    <span>{item.enabled ? "Disable" : "Enable"}</span>
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
