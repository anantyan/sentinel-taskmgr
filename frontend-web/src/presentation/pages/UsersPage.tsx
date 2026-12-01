import { useUsersSessionsQuery } from "@/application/hooks/use-win32-controls";
import { useUiStore } from "@/presentation/stores/ui.store";
import { formatMemoryMb, formatRateBps } from "@/presentation/utils/telemetry-format";
import { CaretDown, CaretRight, ShieldCheck, UserCircle } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";
import { useMemo, useState } from "react";

export function UsersPage() {
  const usersQuery = useUsersSessionsQuery();
  const searchQuery = useUiStore((s) => s.searchQuery);
  const [expandedUsers, setExpandedUsers] = useState<Record<string, boolean>>({});

  const sessions = usersQuery.data ?? [];
  const filtered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return sessions;
    return sessions.filter(
      (u) =>
        u.username.toLowerCase().includes(q) ||
        u.top_processes.some((p) => p.name.toLowerCase().includes(q)),
    );
  }, [sessions, searchQuery]);

  const toggleUser = (username: string) => {
    setExpandedUsers((prev) => ({ ...prev, [username]: !prev[username] }));
  };

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--win-border)] pb-3.5">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-lg font-semibold tracking-tight">Users</h1>
            <span className="font-mono-num rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[11px] text-[var(--win-text-secondary)]">
              {sessions.length} accounts
            </span>
          </div>
          <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
            Sesi Windows WTS aktif dan akumulasi konsumsi CPU, RAM, serta Disk per akun.
          </p>
        </div>

        <Link
          to="/details"
          className="flex h-8 items-center rounded-md border border-[var(--win-border)] bg-[var(--win-surface)] px-3 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
        >
          Kelola PID di Details →
        </Link>
      </div>

      {usersQuery.isLoading ? (
        <div className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-8 text-center text-xs text-[var(--win-text-secondary)]">
          Mengumpulkan sesi pengguna Windows...
        </div>
      ) : filtered.length === 0 ? (
        <div className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-8 text-center text-xs text-[var(--win-text-secondary)]">
          Tidak ada sesi pengguna yang cocok.
        </div>
      ) : (
        <div className="space-y-2.5">
          {filtered.map((user) => {
            const expanded = Boolean(expandedUsers[user.username]);
            return (
              <section
                key={user.username}
                className="overflow-hidden rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)]"
              >
                <button
                  type="button"
                  onClick={() => toggleUser(user.username)}
                  className="grid w-full cursor-pointer grid-cols-[1fr_auto_auto] items-center gap-3 px-4 py-3 text-left text-xs hover:bg-[var(--win-surface-elevated)]/60 md:grid-cols-[1fr_110px_100px_90px_110px_100px]"
                >
                  <div className="flex items-center gap-2.5">
                    {expanded ? <CaretDown size={14} /> : <CaretRight size={14} />}
                    <UserCircle size={20} weight="duotone" className="text-[var(--win-accent)]" />
                    <div>
                      <span className="block font-semibold">{user.username}</span>
                      <span className="text-[11px] text-[var(--win-text-secondary)]">
                        {user.process_count} processes ·{" "}
                        {user.session_id !== null
                          ? `Session ${user.session_id}`
                          : "Service context"}
                      </span>
                    </div>
                  </div>

                  <span className="hidden md:inline">
                    <span className="rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[11px]">
                      {user.session_state}
                    </span>
                  </span>

                  <span className="font-mono-num text-right font-semibold text-[var(--win-accent)]">
                    {user.cpu_pct.toFixed(1)}% CPU
                  </span>

                  <span className="font-mono-num hidden text-right text-[var(--win-text-secondary)] md:inline">
                    {user.process_count} PIDs
                  </span>

                  <span className="font-mono-num text-right font-medium">
                    {formatMemoryMb(user.memory_bytes)}
                  </span>

                  <span className="font-mono-num hidden text-right text-[var(--win-text-secondary)] md:inline">
                    {formatRateBps(user.disk_bps)}
                  </span>
                </button>

                {expanded && (
                  <div className="border-t border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-4 py-2.5">
                    <p className="mb-2 text-[11px] font-semibold text-[var(--win-text-secondary)]">
                      Top Processes ({user.top_processes.length})
                    </p>
                    <div className="divide-y divide-[var(--win-border)]/70">
                      {user.top_processes.map((proc) => (
                        <div
                          key={`${user.username}-${proc.pid}`}
                          className="flex items-center justify-between py-1.5 text-xs"
                        >
                          <div className="flex items-center gap-1.5">
                            {proc.is_protected && (
                              <ShieldCheck
                                size={13}
                                weight="fill"
                                className="text-[var(--win-success)]"
                              />
                            )}
                            <span className="font-medium">{proc.name}</span>
                            <span className="font-mono-num text-[11px] text-[var(--win-text-secondary)]">
                              PID {proc.pid}
                            </span>
                          </div>
                          <div className="font-mono-num flex items-center gap-4 text-[11px]">
                            <span>{proc.cpu_pct.toFixed(1)}%</span>
                            <span>{formatMemoryMb(proc.memory_bytes)}</span>
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </section>
            );
          })}
        </div>
      )}
    </div>
  );
}
