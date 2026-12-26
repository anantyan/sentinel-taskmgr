import {
  useAddWhitelistMutation,
  useAuditLogsQuery,
  useCreateRuleMutation,
  useDeleteRuleMutation,
  useOffendersQuery,
  useRemoveWhitelistMutation,
  useSpikeEventsQuery,
  useUpdateRuleMutation,
  useWatchdogRulesQuery,
  useWhitelistQuery,
} from "@/application/hooks/use-kill-switch";
import type { WatchdogAction, WatchdogMetric } from "@/domain/entities/watchdog.entity";
import {
  type AddWhitelistValues,
  type CreateRuleValues,
  addWhitelistSchema,
  createRuleSchema,
} from "@/domain/schemas/watchdog.schema";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { zodResolver } from "@hookform/resolvers/zod";
import {
  ClockCounterClockwise,
  Info,
  LockKey,
  Plus,
  ShieldCheck,
  ShieldWarning,
  Trash,
  X,
} from "@phosphor-icons/react";
import { useState } from "react";
import { useForm } from "react-hook-form";

type KillSwitchSubTab = "rules" | "whitelist" | "timeline";

const METRIC_LABELS: Record<WatchdogMetric, string> = {
  process_cpu: "Process CPU %",
  process_ram_mb: "Process RAM (MB)",
  total_cpu: "Total Host CPU %",
  total_ram_pct: "Total Host RAM %",
};

const ACTION_LABELS: Record<WatchdogAction, string> = {
  alert: "Alert Only",
  throttle: "Throttle (EcoQoS)",
  suspend: "Suspend Process",
  kill: "Kill Process",
  kill_tree: "Kill Process Tree",
};

export function KillSwitchPage() {
  const [subTab, setSubTab] = useState<KillSwitchSubTab>("rules");
  const [timelineMode, setTimelineMode] = useState<"spikes" | "audit">("spikes");
  const [feedback, setFeedback] = useState<{ kind: "ok" | "err"; message: string } | null>(null);

  const setPanicModalOpen = useUiStore((s) => s.setPanicModalOpen);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);
  const actionToken = useAuthStore((s) => s.actionToken);
  const actionExpiresAt = useAuthStore((s) => s.actionUnlockExpiresAt);

  const rulesQuery = useWatchdogRulesQuery();
  const whitelistQuery = useWhitelistQuery();
  const offendersQuery = useOffendersQuery(true);
  const spikesQuery = useSpikeEventsQuery();
  const auditQuery = useAuditLogsQuery();

  const createRuleMutation = useCreateRuleMutation();
  const updateRuleMutation = useUpdateRuleMutation();
  const deleteRuleMutation = useDeleteRuleMutation();
  const addWhitelistMutation = useAddWhitelistMutation();
  const removeWhitelistMutation = useRemoveWhitelistMutation();

  const ruleForm = useForm<CreateRuleValues>({
    resolver: zodResolver(createRuleSchema),
    defaultValues: {
      name: "",
      metric: "process_cpu",
      threshold: 85,
      duration_secs: 15,
      process_pattern: "",
      action: "throttle",
      cooldown_secs: 60,
    },
  });

  const wlForm = useForm<AddWhitelistValues>({
    resolver: zodResolver(addWhitelistSchema),
    defaultValues: { process_name: "", reason: "" },
  });

  const isActionUnlocked = Boolean(
    actionToken && actionExpiresAt && actionExpiresAt > Math.floor(Date.now() / 1000),
  );

  const requirePinOrRun = (fn: () => Promise<void>) => {
    if (!isActionUnlocked) {
      setPinModalOpen(true);
      setFeedback({
        kind: "err",
        message: "Buka Action PIN Safety Lock terlebih dahulu untuk mengubah aturan Watchdog.",
      });
      return;
    }
    void fn();
  };

  const handleCreateRule = async (values: CreateRuleValues) => {
    requirePinOrRun(async () => {
      try {
        await createRuleMutation.mutateAsync({
          name: values.name,
          metric: values.metric,
          threshold: values.threshold,
          duration_secs: values.duration_secs,
          process_pattern: values.process_pattern,
          action: values.action,
          cooldown_secs: values.cooldown_secs,
          enabled: true,
        });
        ruleForm.reset();
        setFeedback({ kind: "ok", message: `Watchdog rule '${values.name}' ditambahkan.` });
      } catch (err) {
        setFeedback({
          kind: "err",
          message: err instanceof Error ? err.message : "Gagal membuat Watchdog rule.",
        });
      }
    });
  };

  const handleAddWhitelist = async (values: AddWhitelistValues) => {
    requirePinOrRun(async () => {
      try {
        await addWhitelistMutation.mutateAsync(values);
        wlForm.reset();
        setFeedback({
          kind: "ok",
          message: `'${values.process_name}' ditambahkan ke Custom Whitelist.`,
        });
      } catch (err) {
        setFeedback({
          kind: "err",
          message: err instanceof Error ? err.message : "Gagal menambah ke Custom Whitelist.",
        });
      }
    });
  };

  const rules = rulesQuery.data ?? [];
  const enabledRulesCount = rules.filter((r) => r.enabled).length;
  const hardLocked = whitelistQuery.data?.hard_locked ?? [];
  const customWhitelist = whitelistQuery.data?.custom ?? [];
  const spikes = spikesQuery.data ?? [];
  const audits = auditQuery.data ?? [];

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-4">
      {/* Header & Global Emergency Relief Trigger */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--win-border)] pb-3.5">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-lg font-semibold tracking-tight">Kill Switch &amp; Watchdog</h1>
            <span
              className={`rounded px-2 py-0.5 text-[11px] font-semibold ${
                enabledRulesCount > 0
                  ? "bg-[var(--win-success)]/15 text-[var(--win-success)]"
                  : "bg-[var(--win-surface-elevated)] text-[var(--win-text-secondary)]"
              }`}
            >
              {enabledRulesCount > 0 ? "24/7 Active" : "Idle"}
            </span>
          </div>
          <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
            Graduated Relief Watchdog (Alert → EcoQoS Throttle → Suspend → Kill Tree) &amp;
            Anti-BSOD Whitelist.
          </p>
        </div>

        <button
          type="button"
          onClick={() => setPanicModalOpen(true)}
          className="flex min-h-[44px] items-center gap-2 rounded-md bg-[#c42b1c] px-4 text-xs font-bold text-white shadow hover:bg-[#a92417]"
        >
          <ShieldWarning size={18} weight="fill" />
          <span>Emergency Relief (Panic)</span>
        </button>
      </div>

      {/* KPI Row */}
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <div className="rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-3.5">
          <p className="text-[11px] text-[var(--win-text-secondary)]">Active Rules</p>
          <p className="font-mono-num mt-1 text-lg font-bold">
            {enabledRulesCount} / {rules.length}
          </p>
        </div>
        <div className="rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-3.5">
          <p className="text-[11px] text-[var(--win-text-secondary)]">Protected Whitelist</p>
          <p className="font-mono-num mt-1 text-lg font-bold">
            {hardLocked.length} + {customWhitelist.length}
          </p>
        </div>
        <div className="rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-3.5">
          <p className="text-[11px] text-[var(--win-text-secondary)]">Spike Incidents</p>
          <p className="font-mono-num mt-1 text-lg font-bold">{spikes.length}</p>
        </div>
        <div className="rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-3.5">
          <p className="text-[11px] text-[var(--win-text-secondary)]">Live Host Load</p>
          <p className="font-mono-num mt-1 text-sm font-bold text-[var(--win-accent)]">
            {offendersQuery.data
              ? `CPU ${offendersQuery.data.host_cpu_pct.toFixed(0)}% · RAM ${offendersQuery.data.host_memory_pct.toFixed(0)}%`
              : "--"}
          </p>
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
          <button type="button" onClick={() => setFeedback(null)} aria-label="Tutup pesan">
            <X size={14} />
          </button>
        </output>
      )}

      {/* Sub-Tabs */}
      <div className="flex flex-wrap gap-1.5 border-b border-[var(--win-border)] pb-2">
        {(
          [
            { id: "rules", label: "Watchdog Rules" },
            { id: "whitelist", label: "Protected Whitelist" },
            { id: "timeline", label: "Spike & Audit Timeline" },
          ] as Array<{ id: KillSwitchSubTab; label: string }>
        ).map((tab) => (
          <button
            key={tab.id}
            type="button"
            onClick={() => setSubTab(tab.id)}
            className={`rounded-md px-3 py-1.5 text-xs font-semibold ${
              subTab === tab.id
                ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                : "border border-[var(--win-border)] bg-[var(--win-surface)] text-[var(--win-text-secondary)] hover:text-[var(--win-text-primary)]"
            }`}
          >
            {tab.label}
          </button>
        ))}
      </div>

      {/* Sub-tab 1: Watchdog Rules */}
      {subTab === "rules" && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-[1fr_360px]">
          <div className="space-y-2.5">
            {rules.map((rule) => (
              <article
                key={rule.id}
                className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-4"
              >
                <div className="min-w-0 space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="text-sm font-semibold">{rule.name}</h2>
                    <span className="rounded bg-[var(--win-accent)]/15 px-2 py-0.5 text-[10px] font-semibold text-[var(--win-accent)]">
                      {ACTION_LABELS[rule.action]}
                    </span>
                  </div>
                  <p className="font-mono-num text-xs text-[var(--win-text-secondary)]">
                    {METRIC_LABELS[rule.metric]} ≥ {rule.threshold} · sustained {rule.duration_secs}
                    s · cooldown {rule.cooldown_secs}s
                    {rule.process_pattern ? ` · pattern "${rule.process_pattern}"` : ""}
                  </p>
                </div>

                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() =>
                      requirePinOrRun(async () => {
                        await updateRuleMutation.mutateAsync({
                          id: rule.id,
                          enabled: !rule.enabled,
                        });
                      })
                    }
                    className={`h-8 rounded-md border px-3 text-xs font-semibold ${
                      rule.enabled
                        ? "border-[var(--win-success)]/45 bg-[var(--win-success)]/15 text-[var(--win-success)]"
                        : "border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)]"
                    }`}
                  >
                    {rule.enabled ? "Enabled" : "Disabled"}
                  </button>

                  <button
                    type="button"
                    aria-label={`Delete rule ${rule.name}`}
                    onClick={() =>
                      requirePinOrRun(async () => {
                        await deleteRuleMutation.mutateAsync(rule.id);
                        setFeedback({ kind: "ok", message: `Rule '${rule.name}' dihapus.` });
                      })
                    }
                    className="flex h-8 w-8 items-center justify-center rounded-md border border-[var(--win-border)] text-[var(--win-text-secondary)] hover:text-[var(--win-danger)]"
                  >
                    <Trash size={14} />
                  </button>
                </div>
              </article>
            ))}
          </div>

          <section className="h-fit rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-4">
            <h2 className="flex items-center gap-1.5 text-sm font-semibold">
              <Plus size={15} className="text-[var(--win-accent)]" />
              Tambah Watchdog Rule
            </h2>
            <form onSubmit={ruleForm.handleSubmit(handleCreateRule)} className="mt-3 space-y-3">
              <div>
                <label htmlFor="rule-name" className="mb-1 block text-xs font-medium">
                  Nama Rule
                </label>
                <input
                  id="rule-name"
                  type="text"
                  placeholder="Contoh: Blender CPU Guard"
                  {...ruleForm.register("name")}
                  className="h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs focus:border-[var(--win-accent)]"
                />
                {ruleForm.formState.errors.name && (
                  <p className="mt-1 text-[11px] text-[var(--win-danger)]">
                    {ruleForm.formState.errors.name.message}
                  </p>
                )}
              </div>

              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label htmlFor="rule-metric" className="mb-1 block text-xs font-medium">
                    Metric
                  </label>
                  <select
                    id="rule-metric"
                    {...ruleForm.register("metric")}
                    className="h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2 text-xs"
                  >
                    <option value="process_cpu">Process CPU %</option>
                    <option value="process_ram_mb">Process RAM MB</option>
                    <option value="total_cpu">Total CPU %</option>
                    <option value="total_ram_pct">Total RAM %</option>
                  </select>
                </div>

                <div>
                  <label htmlFor="rule-threshold" className="mb-1 block text-xs font-medium">
                    Threshold
                  </label>
                  <input
                    id="rule-threshold"
                    type="number"
                    step="any"
                    {...ruleForm.register("threshold", { valueAsNumber: true })}
                    className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label htmlFor="rule-duration" className="mb-1 block text-xs font-medium">
                    Sustained (detik)
                  </label>
                  <input
                    id="rule-duration"
                    type="number"
                    {...ruleForm.register("duration_secs", { valueAsNumber: true })}
                    className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
                  />
                </div>

                <div>
                  <label htmlFor="rule-cooldown" className="mb-1 block text-xs font-medium">
                    Cooldown (detik)
                  </label>
                  <input
                    id="rule-cooldown"
                    type="number"
                    {...ruleForm.register("cooldown_secs", { valueAsNumber: true })}
                    className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
                  />
                </div>
              </div>

              <div>
                <label htmlFor="rule-pattern" className="mb-1 block text-xs font-medium">
                  Filter Nama Proses (opsional)
                </label>
                <input
                  id="rule-pattern"
                  type="text"
                  placeholder="chrome / * / kosong = semua non-whitelist"
                  {...ruleForm.register("process_pattern")}
                  className="h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
                />
              </div>

              <div>
                <label htmlFor="rule-action" className="mb-1 block text-xs font-medium">
                  Tindakan Eskalasi
                </label>
                <select
                  id="rule-action"
                  {...ruleForm.register("action")}
                  className="h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2 text-xs"
                >
                  <option value="alert">Alert Only</option>
                  <option value="throttle">Throttle (EcoQoS)</option>
                  <option value="suspend">Suspend Process</option>
                  <option value="kill">Kill Process</option>
                  <option value="kill_tree">Kill Process Tree</option>
                </select>
              </div>

              <button
                type="submit"
                disabled={createRuleMutation.isPending}
                className="flex h-9 w-full items-center justify-center gap-1.5 rounded-md bg-[var(--win-accent)] text-xs font-semibold text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)]"
              >
                {!isActionUnlocked && <LockKey size={13} />}
                <span>Simpan Rule</span>
              </button>
            </form>
          </section>
        </div>
      )}

      {/* Sub-tab 2: Protected Whitelist */}
      {subTab === "whitelist" && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <section className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-4">
            <div className="flex items-center gap-2">
              <ShieldCheck size={18} weight="fill" className="text-[var(--win-success)]" />
              <h2 className="text-sm font-semibold">Hard-Locked System Processes (Anti-BSOD)</h2>
            </div>
            <p className="mt-1 text-xs text-[var(--win-text-secondary)]">
              Dikunci permanen oleh domain policy agar Windows tidak pernah BSOD.
            </p>
            <div className="mt-3 flex flex-wrap gap-1.5">
              {hardLocked.map((name) => (
                <span
                  key={name}
                  className="font-mono-num rounded border border-[var(--win-success)]/35 bg-[var(--win-success)]/10 px-2 py-1 text-[11px] text-[var(--win-success)]"
                >
                  {name}
                </span>
              ))}
            </div>
          </section>

          <section className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-4">
            <h2 className="text-sm font-semibold">Custom Protected Processes</h2>
            <form
              onSubmit={wlForm.handleSubmit(handleAddWhitelist)}
              className="mt-3 flex flex-wrap gap-2"
            >
              <input
                type="text"
                aria-label="Nama proses untuk whitelist"
                placeholder="Nama proses (cth: Code.exe)"
                {...wlForm.register("process_name")}
                className="h-9 min-w-[160px] flex-1 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
              />
              <input
                type="text"
                aria-label="Alasan whitelist"
                placeholder="Alasan (opsional)"
                {...wlForm.register("reason")}
                className="h-9 min-w-[120px] flex-1 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
              />
              <button
                type="submit"
                disabled={addWhitelistMutation.isPending}
                className="h-9 rounded-md bg-[var(--win-accent)] px-3.5 text-xs font-semibold text-[var(--win-accent-fg)]"
              >
                Tambah
              </button>
            </form>

            <div className="mt-3 space-y-1.5">
              {customWhitelist.length === 0 ? (
                <p className="text-xs text-[var(--win-text-secondary)]">
                  Belum ada proses di Custom Whitelist.
                </p>
              ) : (
                customWhitelist.map((entry) => (
                  <div
                    key={entry.id}
                    className="flex items-center justify-between rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 py-2 text-xs"
                  >
                    <div>
                      <span className="font-mono-num font-semibold">{entry.process_name}</span>
                      {entry.reason && (
                        <span className="ml-2 text-[11px] text-[var(--win-text-secondary)]">
                          — {entry.reason}
                        </span>
                      )}
                    </div>
                    <button
                      type="button"
                      aria-label={`Remove ${entry.process_name}`}
                      onClick={() =>
                        requirePinOrRun(async () => {
                          await removeWhitelistMutation.mutateAsync(entry.id);
                        })
                      }
                      className="text-[var(--win-text-secondary)] hover:text-[var(--win-danger)]"
                    >
                      <Trash size={14} />
                    </button>
                  </div>
                ))
              )}
            </div>
          </section>
        </div>
      )}

      {/* Sub-tab 3: Spike & Audit Timeline */}
      {subTab === "timeline" && (
        <section className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-4">
          <div className="mb-3 flex items-center justify-between gap-2">
            <h2 className="flex items-center gap-1.5 text-sm font-semibold">
              <ClockCounterClockwise size={16} className="text-[var(--win-accent)]" />
              SQLite Persistent Timeline
            </h2>
            <div className="inline-flex rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-0.5 text-xs">
              <button
                type="button"
                onClick={() => setTimelineMode("spikes")}
                className={`rounded px-2.5 py-1 font-medium ${
                  timelineMode === "spikes"
                    ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                    : "text-[var(--win-text-secondary)]"
                }`}
              >
                Spike Incidents ({spikes.length})
              </button>
              <button
                type="button"
                onClick={() => setTimelineMode("audit")}
                className={`rounded px-2.5 py-1 font-medium ${
                  timelineMode === "audit"
                    ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                    : "text-[var(--win-text-secondary)]"
                }`}
              >
                Audit Trail ({audits.length})
              </button>
            </div>
          </div>

          {timelineMode === "spikes" ? (
            spikes.length === 0 ? (
              <p className="py-6 text-center text-xs text-[var(--win-text-secondary)]">
                Belum ada insiden lonjakan CPU/RAM tercatat.
              </p>
            ) : (
              <div className="divide-y divide-[var(--win-border)] text-xs">
                {spikes.map((ev) => (
                  <div
                    key={ev.id}
                    className="flex flex-wrap items-center justify-between gap-2 py-2"
                  >
                    <div>
                      <span className="font-semibold">{ev.process_name ?? "Host"}</span>
                      {ev.pid && (
                        <span className="font-mono-num ml-1.5 text-[11px] text-[var(--win-text-secondary)]">
                          #{ev.pid}
                        </span>
                      )}
                      <span className="ml-2 text-[11px] text-[var(--win-text-secondary)]">
                        {ev.metric} = {ev.observed_value.toFixed(1)}
                      </span>
                    </div>
                    <div className="flex items-center gap-2">
                      <span className="rounded bg-[var(--win-warning)]/15 px-2 py-0.5 text-[10px] font-semibold text-[var(--win-warning)]">
                        {ev.action_taken}
                      </span>
                      <span className="font-mono-num text-[11px] text-[var(--win-text-secondary)]">
                        {new Date(ev.created_at).toLocaleString()}
                      </span>
                    </div>
                  </div>
                ))}
              </div>
            )
          ) : (
            <div className="divide-y divide-[var(--win-border)] text-xs">
              {audits.map((log) => (
                <div
                  key={log.id}
                  className="flex flex-wrap items-center justify-between gap-2 py-2"
                >
                  <div>
                    <span className="font-mono-num font-semibold text-[var(--win-accent)]">
                      {log.action}
                    </span>
                    <span className="ml-2">{log.target}</span>
                    <span className="ml-2 text-[11px] text-[var(--win-text-secondary)]">
                      oleh {log.actor}
                    </span>
                  </div>
                  <div className="flex items-center gap-2">
                    <span className="rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[10px]">
                      {log.outcome}
                    </span>
                    <span className="font-mono-num text-[11px] text-[var(--win-text-secondary)]">
                      {new Date(log.created_at).toLocaleString()}
                    </span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>
      )}
    </div>
  );
}
