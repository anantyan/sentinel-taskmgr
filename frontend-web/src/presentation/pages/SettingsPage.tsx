import { useChangePinMutation } from "@/application/hooks/use-auth";
import {
  useCreatePcProfileMutation,
  useDeletePcProfileMutation,
  usePcProfilesQuery,
  useRotateProfileTokenMutation,
  useSettingsQuery,
  useTestProfileConnectionMutation,
  useUpdatePcProfileMutation,
  useUpdateSettingsMutation,
} from "@/application/hooks/use-system";
import {
  type PcProfile,
  type RotateTokenResponse,
  type TestConnectionResponse,
  resolveSafeStartPage,
} from "@/domain/entities/pc-profile.entity";
import {
  type ChangePinFormValues,
  type PcProfileFormValues,
  changePinSchema,
  pcProfileSchema,
} from "@/domain/schemas/settings.schema";
import { useActionUnlockState, useAuthStore } from "@/presentation/stores/auth.store";
import { type ThemeMode, type UpdateSpeed, useUiStore } from "@/presentation/stores/ui.store";
import { zodResolver } from "@hookform/resolvers/zod";
import {
  ArrowSquareOut,
  CheckCircle,
  Copy,
  Desktop,
  Info,
  Key,
  LockKey,
  LockKeyOpen,
  Moon,
  PencilSimple,
  PlugsConnected,
  Plus,
  SlidersHorizontal,
  Sun,
  TerminalWindow,
  Trash,
  X,
} from "@phosphor-icons/react";
import { useEffect, useState } from "react";
import { useForm } from "react-hook-form";

function sanitizeRustDeskId(raw: string): string {
  return raw.replace(/\s+/g, "");
}

export function SettingsPage() {
  const profilesQuery = usePcProfilesQuery();
  const settingsQuery = useSettingsQuery();
  const createProfile = useCreatePcProfileMutation();
  const updateProfile = useUpdatePcProfileMutation();
  const deleteProfile = useDeletePcProfileMutation();
  const rotateToken = useRotateProfileTokenMutation();
  const testConnection = useTestProfileConnectionMutation();
  const updateSettings = useUpdateSettingsMutation();
  const changePin = useChangePinMutation();

  const activePcId = useUiStore((s) => s.activePcId);
  const setActivePcId = useUiStore((s) => s.setActivePcId);
  const theme = useUiStore((s) => s.theme);
  const setTheme = useUiStore((s) => s.setTheme);
  const defaultStartPage = useUiStore((s) => s.defaultStartPage);
  const setDefaultStartPage = useUiStore((s) => s.setDefaultStartPage);
  const updateSpeed = useUiStore((s) => s.updateSpeed);
  const setUpdateSpeed = useUiStore((s) => s.setUpdateSpeed);
  const hydratePreferences = useUiStore((s) => s.hydratePreferences);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);

  const { actionToken, expiresAt } = useActionUnlockState();
  const clearActionUnlock = useAuthStore((s) => s.clearActionUnlock);

  const [formOpen, setFormOpen] = useState(false);
  const [editingProfile, setEditingProfile] = useState<PcProfile | null>(null);
  const [tokenDialogData, setTokenDialogData] = useState<RotateTokenResponse | null>(null);
  const [testResults, setTestResults] = useState<Record<string, TestConnectionResponse>>({});
  const [feedback, setFeedback] = useState<{ kind: "ok" | "err"; message: string } | null>(null);

  const profileForm = useForm<PcProfileFormValues>({
    resolver: zodResolver(pcProfileSchema),
    defaultValues: {
      name: "",
      mode: "reverse",
      endpoint_url: "",
      token: "",
      rustdesk_id: "",
    },
  });

  const pinForm = useForm<ChangePinFormValues>({
    resolver: zodResolver(changePinSchema),
    defaultValues: {
      current_pin: "",
      new_pin: "",
      confirm_pin: "",
    },
  });

  useEffect(() => {
    if (settingsQuery.data) {
      hydratePreferences(settingsQuery.data);
    }
  }, [settingsQuery.data, hydratePreferences]);

  const nowSecs = Math.floor(Date.now() / 1000);
  const isActionUnlocked = Boolean(actionToken && expiresAt && expiresAt > nowSecs);

  const requirePinUnlock = (hint: string): boolean => {
    if (isActionUnlocked) return true;
    setPinModalOpen(true);
    setFeedback({ kind: "err", message: hint });
    return false;
  };

  const openCreateModal = () => {
    if (!requirePinUnlock("Buka Action PIN terlebih dahulu untuk menambah Remote PC profile.")) {
      return;
    }
    setEditingProfile(null);
    profileForm.reset({
      name: "",
      mode: "reverse",
      endpoint_url: "",
      token: "",
      rustdesk_id: "",
    });
    setFormOpen(true);
  };

  const openEditModal = (profile: PcProfile) => {
    if (!requirePinUnlock("Buka Action PIN terlebih dahulu untuk mengedit PC profile.")) {
      return;
    }
    setEditingProfile(profile);
    profileForm.reset({
      name: profile.name,
      mode: profile.mode === "direct" ? "direct" : "reverse",
      endpoint_url: profile.endpoint_url ?? "",
      token: "",
      rustdesk_id: profile.rustdesk_id ?? "",
    });
    setFormOpen(true);
  };

  const onSaveProfile = async (values: PcProfileFormValues) => {
    try {
      if (editingProfile) {
        const updated = await updateProfile.mutateAsync({
          id: editingProfile.id,
          body: {
            name: values.name,
            mode: editingProfile.id === "local" ? "direct" : values.mode,
            endpoint_url: values.mode === "direct" ? values.endpoint_url : undefined,
            token: values.token || undefined,
            rustdesk_id: values.rustdesk_id || undefined,
          },
        });
        setFeedback({ kind: "ok", message: `Profile '${updated.name}' diperbarui.` });
        setFormOpen(false);
      } else {
        const res = await createProfile.mutateAsync({
          name: values.name,
          mode: values.mode,
          endpoint_url: values.mode === "direct" ? values.endpoint_url : undefined,
          token: values.token || undefined,
          rustdesk_id: values.rustdesk_id || undefined,
        });
        setFormOpen(false);
        setFeedback({ kind: "ok", message: `Remote PC '${res.profile.name}' ditambahkan.` });
        if (res.enrollment_token && res.reverse_command) {
          setTokenDialogData({
            profile_id: res.profile.id,
            token: res.enrollment_token,
            reverse_command: res.reverse_command,
          });
        }
      }
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal menyimpan profile PC.",
      });
    }
  };

  const handleDeleteProfile = async (profile: PcProfile) => {
    if (!requirePinUnlock("Buka Action PIN terlebih dahulu untuk menghapus Remote PC profile.")) {
      return;
    }
    try {
      await deleteProfile.mutateAsync(profile.id);
      if (activePcId === profile.id) {
        setActivePcId("local");
      }
      setFeedback({ kind: "ok", message: `Profile '${profile.name}' dihapus.` });
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal menghapus profile PC.",
      });
    }
  };

  const handleTestProfile = async (profileId: string) => {
    try {
      const res = await testConnection.mutateAsync(profileId);
      setTestResults((prev) => ({ ...prev, [profileId]: res }));
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal menguji koneksi remote PC.",
      });
    }
  };

  const handleRotateToken = async (profileId: string) => {
    if (!requirePinUnlock("Buka Action PIN untuk generate token Reverse Agent baru.")) {
      return;
    }
    try {
      const res = await rotateToken.mutateAsync(profileId);
      setTokenDialogData(res);
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "Gagal merotasi agent token.",
      });
    }
  };

  const handleSavePreferences = async (
    nextStartPage: string,
    nextSpeed: UpdateSpeed,
    nextTheme?: ThemeMode,
  ) => {
    const safeStartPage = resolveSafeStartPage(nextStartPage);
    setDefaultStartPage(safeStartPage);
    setUpdateSpeed(nextSpeed);
    try {
      await updateSettings.mutateAsync({
        default_start_page: safeStartPage,
        update_speed: nextSpeed,
        theme: nextTheme ?? theme,
      });
      setFeedback({ kind: "ok", message: "Preferensi Task Manager disimpan ke SQLite." });
    } catch {
      setFeedback({ kind: "err", message: "Gagal menyimpan preferensi ke server." });
    }
  };

  const onChangePin = async (values: ChangePinFormValues) => {
    try {
      await changePin.mutateAsync({
        current_pin: values.current_pin,
        new_pin: values.new_pin,
      });
      pinForm.reset();
      clearActionUnlock();
      setFeedback({
        kind: "ok",
        message: "Action PIN berhasil diubah. Gunakan PIN baru untuk membuka Safety Lock.",
      });
    } catch (err) {
      setFeedback({
        kind: "err",
        message: err instanceof Error ? err.message : "PIN saat ini salah atau ditolak server.",
      });
    }
  };

  const copyText = async (text: string, label: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setFeedback({ kind: "ok", message: `${label} disalin ke clipboard.` });
    } catch {
      setFeedback({ kind: "err", message: "Clipboard diblokir browser; salin secara manual." });
    }
  };

  const profiles = profilesQuery.data ?? [];
  const watchedMode = profileForm.watch("mode");

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-5">
      {/* Unified Page Header */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--win-border)] pb-3.5">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-lg font-semibold tracking-tight">Settings &amp; Remote PC</h1>
            <span className="font-mono-num rounded bg-[var(--win-surface-elevated)] px-2 py-0.5 text-[11px] text-[var(--win-text-secondary)]">
              {profiles.length} nodes
            </span>
          </div>
          <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
            Kelola target remote Windows via Tailscale / LAN (Direct Pull atau Reverse WebSocket
            Agent), RustDesk deep-link, tampilan Fluent, &amp; Action PIN.
          </p>
        </div>

        <button
          type="button"
          onClick={openCreateModal}
          className="flex min-h-[40px] items-center gap-2 rounded-md bg-[var(--win-accent)] px-3.5 text-xs font-semibold text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)]"
        >
          <Plus size={16} weight="bold" />
          <span>Add Remote PC</span>
        </button>
      </div>

      {feedback && (
        <output
          className={`flex items-center justify-between gap-2 rounded-md border px-3.5 py-2.5 text-xs ${
            feedback.kind === "ok"
              ? "border-[var(--win-success)]/40 bg-[var(--win-success)]/10 text-[var(--win-success)]"
              : "border-[var(--win-danger)]/40 bg-[var(--win-danger-bg)] text-[var(--win-danger)]"
          }`}
        >
          <span className="flex items-center gap-2">
            <Info size={15} className="shrink-0" />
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

      {/* Section 1: Multi-PC Profiles */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <Desktop size={17} className="text-[var(--win-accent)]" weight="duotone" />
            <span>Multi-PC Target Profiles</span>
          </h2>
          <span className="text-[11px] text-[var(--win-text-secondary)]">
            Active:{" "}
            <strong className="text-[var(--win-text-primary)]">
              {profiles.find((p) => p.id === activePcId)?.name ?? activePcId}
            </strong>
          </span>
        </div>

        <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
          {profiles.map((profile) => {
            const isActive = activePcId === profile.id;
            const online = profile.is_online;
            const testInfo = testResults[profile.id];

            return (
              <article
                key={profile.id}
                data-testid={`pc-profile-card-${profile.id}`}
                className={`flex flex-col justify-between gap-3.5 rounded-xl border p-4 md:p-5 ${
                  isActive
                    ? "border-[var(--win-accent)] bg-[var(--win-surface-elevated)]"
                    : "border-[var(--win-border)] bg-[var(--win-surface)]"
                }`}
              >
                <div className="space-y-2">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <h3 className="truncate text-sm font-bold">{profile.name}</h3>
                        <span className="rounded bg-[var(--win-surface-subtle)] border border-[var(--win-border)] px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-[var(--win-text-secondary)]">
                          {profile.mode}
                        </span>
                        {isActive && (
                          <span className="inline-flex items-center gap-1 rounded bg-[var(--win-accent)]/15 px-2 py-0.5 text-[10px] font-semibold text-[var(--win-accent)]">
                            <CheckCircle size={12} weight="fill" />
                            Active Target
                          </span>
                        )}
                      </div>
                      <p className="mt-1 truncate text-xs text-[var(--win-text-secondary)]">
                        {profile.os_label ?? "Windows Host"}
                        {profile.cpu_label ? ` · ${profile.cpu_label}` : ""}
                      </p>
                    </div>

                    <span
                      className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-semibold ${
                        online
                          ? "bg-[var(--win-success)]/15 text-[var(--win-success)]"
                          : "bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)]"
                      }`}
                    >
                      <span
                        className={`h-1.5 w-1.5 rounded-full ${
                          online ? "bg-[var(--win-success)]" : "bg-[var(--win-text-secondary)]"
                        }`}
                      />
                      {online ? "Online" : "Offline"}
                    </span>
                  </div>

                  {profile.endpoint_url && (
                    <p className="font-mono-num truncate rounded bg-[var(--win-surface-subtle)] px-2.5 py-1.5 text-[11px] text-[var(--win-text-secondary)]">
                      {profile.endpoint_url}
                    </p>
                  )}

                  {testInfo && (
                    <p
                      className={`rounded border px-2.5 py-1.5 text-[11px] ${
                        testInfo.ok
                          ? "border-[var(--win-success)]/35 bg-[var(--win-success)]/10 text-[var(--win-success)]"
                          : "border-[var(--win-danger)]/35 bg-[var(--win-danger-bg)] text-[var(--win-danger)]"
                      }`}
                    >
                      {testInfo.message}
                      {testInfo.latency_ms > 0 ? ` (${testInfo.latency_ms} ms)` : ""}
                    </p>
                  )}
                </div>

                {/* Action Row */}
                <div className="flex flex-wrap items-center gap-2 border-t border-[var(--win-border)] pt-3">
                  <button
                    type="button"
                    disabled={isActive}
                    onClick={() => {
                      setActivePcId(profile.id);
                      setFeedback({
                        kind: "ok",
                        message: `Target aktif berpindah ke '${profile.name}'.`,
                      });
                    }}
                    className={`flex h-9 items-center gap-1.5 rounded-md px-3 text-xs font-semibold ${
                      isActive
                        ? "bg-[var(--win-accent)]/20 text-[var(--win-accent)] opacity-80"
                        : "bg-[var(--win-accent)] text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)]"
                    }`}
                  >
                    <Desktop size={14} />
                    <span>{isActive ? "Selected" : "Switch PC"}</span>
                  </button>

                  <button
                    type="button"
                    disabled={testConnection.isPending}
                    onClick={() => void handleTestProfile(profile.id)}
                    className="flex h-9 items-center gap-1.5 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
                  >
                    <PlugsConnected size={14} />
                    <span>Test</span>
                  </button>

                  {profile.rustdesk_id && (
                    <a
                      href={`rustdesk://${sanitizeRustDeskId(profile.rustdesk_id)}`}
                      className="flex h-9 items-center gap-1.5 rounded-md border border-[var(--win-accent)]/40 bg-[var(--win-accent)]/10 px-3 text-xs font-semibold text-[var(--win-accent)] hover:bg-[var(--win-accent)]/20"
                    >
                      <ArrowSquareOut size={14} />
                      <span>RustDesk</span>
                    </a>
                  )}

                  {profile.mode !== "local" && (
                    <button
                      type="button"
                      onClick={() => void handleRotateToken(profile.id)}
                      className="flex h-9 items-center gap-1.5 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
                    >
                      <TerminalWindow size={14} />
                      <span>Agent Token</span>
                    </button>
                  )}

                  <div className="ml-auto flex items-center gap-1.5">
                    <button
                      type="button"
                      aria-label={`Edit ${profile.name}`}
                      onClick={() => openEditModal(profile)}
                      className="flex h-9 w-9 items-center justify-center rounded-md border border-[var(--win-border)] text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)] hover:text-[var(--win-text-primary)]"
                    >
                      <PencilSimple size={15} />
                    </button>

                    {profile.id !== "local" && (
                      <button
                        type="button"
                        aria-label={`Delete ${profile.name}`}
                        onClick={() => void handleDeleteProfile(profile)}
                        className="flex h-9 w-9 items-center justify-center rounded-md border border-[var(--win-border)] text-[var(--win-text-secondary)] hover:bg-[var(--win-danger-bg)] hover:text-[var(--win-danger)]"
                      >
                        <Trash size={15} />
                      </button>
                    )}
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      </section>

      {/* Section 2 & 3: Preferences + Security PIN */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        {/* Preferences & Appearance */}
        <section className="rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-4 md:p-5 space-y-4">
          <div className="flex items-center gap-2 border-b border-[var(--win-border)] pb-3">
            <SlidersHorizontal size={17} className="text-[var(--win-accent)]" />
            <h2 className="text-sm font-semibold">Appearance &amp; Task Manager Preferences</h2>
          </div>

          <div className="space-y-3">
            <p className="text-xs font-medium text-[var(--win-text-secondary)]">
              Windows 11 Fluent Theme
            </p>
            <div className="grid grid-cols-2 gap-2.5">
              {(
                [
                  { id: "dark", label: "Mica Dark", icon: Moon },
                  { id: "light", label: "Mica Light", icon: Sun },
                ] as Array<{ id: ThemeMode; label: string; icon: typeof Moon }>
              ).map((item) => {
                const Icon = item.icon;
                const active = theme === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => {
                      setTheme(item.id);
                      void handleSavePreferences(defaultStartPage, updateSpeed, item.id);
                    }}
                    className={`flex min-h-[44px] items-center justify-center gap-2 rounded-lg border px-3 text-xs font-semibold ${
                      active
                        ? "border-[var(--win-accent)] bg-[var(--win-accent)]/15 text-[var(--win-accent)]"
                        : "border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)] hover:text-[var(--win-text-primary)]"
                    }`}
                  >
                    <Icon size={16} weight={active ? "fill" : "regular"} />
                    <span>{item.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label htmlFor="pref-start-page" className="mb-1.5 block text-xs font-medium">
                Default Start Page
              </label>
              <select
                id="pref-start-page"
                value={defaultStartPage}
                onChange={(e) => void handleSavePreferences(e.target.value, updateSpeed)}
                className="h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
              >
                <option value="/processes">Processes</option>
                <option value="/performance">Performance</option>
                <option value="/startup">Startup apps</option>
                <option value="/users">Users</option>
                <option value="/details">Details</option>
                <option value="/services">Services</option>
                <option value="/kill-switch">Kill Switch</option>
              </select>
            </div>

            <div>
              <label htmlFor="pref-update-speed" className="mb-1.5 block text-xs font-medium">
                Real-Time Update Speed
              </label>
              <select
                id="pref-update-speed"
                value={updateSpeed}
                onChange={(e) =>
                  void handleSavePreferences(defaultStartPage, e.target.value as UpdateSpeed)
                }
                className="h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
              >
                <option value="high">High (0.5s)</option>
                <option value="normal">Normal (1s)</option>
                <option value="low">Low (2s)</option>
                <option value="paused">Paused</option>
              </select>
            </div>
          </div>
        </section>

        {/* Action PIN Management */}
        <section className="rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-4 md:p-5 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--win-border)] pb-3">
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <Key size={17} className="text-[var(--win-accent)]" />
              <span>Safety Lock &amp; Action PIN</span>
            </h2>
            <button
              type="button"
              onClick={() => (isActionUnlocked ? clearActionUnlock() : setPinModalOpen(true))}
              className={`flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs font-semibold ${
                isActionUnlocked
                  ? "border-[var(--win-success)]/45 bg-[var(--win-success)]/15 text-[var(--win-success)]"
                  : "border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)]"
              }`}
            >
              {isActionUnlocked ? <LockKeyOpen size={14} /> : <LockKey size={14} />}
              <span>{isActionUnlocked ? "Lock Now" : "Unlock 5m"}</span>
            </button>
          </div>

          <form onSubmit={pinForm.handleSubmit(onChangePin)} className="space-y-3">
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <div>
                <label htmlFor="pin-current" className="mb-1 block text-xs font-medium">
                  PIN Saat Ini
                </label>
                <input
                  id="pin-current"
                  type="password"
                  inputMode="numeric"
                  maxLength={6}
                  placeholder="••••"
                  {...pinForm.register("current_pin")}
                  className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
                />
                {pinForm.formState.errors.current_pin && (
                  <p className="mt-1 text-[11px] text-[var(--win-danger)]">
                    {pinForm.formState.errors.current_pin.message}
                  </p>
                )}
              </div>

              <div>
                <label htmlFor="pin-new" className="mb-1 block text-xs font-medium">
                  PIN Baru (4–6 digit)
                </label>
                <input
                  id="pin-new"
                  type="password"
                  inputMode="numeric"
                  maxLength={6}
                  placeholder="••••"
                  {...pinForm.register("new_pin")}
                  className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
                />
                {pinForm.formState.errors.new_pin && (
                  <p className="mt-1 text-[11px] text-[var(--win-danger)]">
                    {pinForm.formState.errors.new_pin.message}
                  </p>
                )}
              </div>

              <div>
                <label htmlFor="pin-confirm" className="mb-1 block text-xs font-medium">
                  Konfirmasi PIN
                </label>
                <input
                  id="pin-confirm"
                  type="password"
                  inputMode="numeric"
                  maxLength={6}
                  placeholder="••••"
                  {...pinForm.register("confirm_pin")}
                  className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
                />
                {pinForm.formState.errors.confirm_pin && (
                  <p className="mt-1 text-[11px] text-[var(--win-danger)]">
                    {pinForm.formState.errors.confirm_pin.message}
                  </p>
                )}
              </div>
            </div>

            <div className="flex justify-end">
              <button
                type="submit"
                disabled={changePin.isPending}
                className="h-9 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-4 text-xs font-semibold hover:bg-[var(--win-surface-elevated)]"
              >
                {changePin.isPending ? "Menyimpan..." : "Perbarui Action PIN"}
              </button>
            </div>
          </form>
        </section>
      </div>

      {/* Add / Edit Remote PC Dialog */}
      {formOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-[2px]">
          <dialog
            open
            aria-labelledby="pc-modal-title"
            className="static m-0 max-h-[90dvh] w-full max-w-md overflow-y-auto rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-5 sm:p-6 text-[var(--win-text-primary)] shadow-2xl"
          >
            <div className="flex items-start justify-between gap-3">
              <div>
                <h2 id="pc-modal-title" className="text-sm font-bold">
                  {editingProfile
                    ? `Edit PC Profile — ${editingProfile.name}`
                    : "Tambah Remote PC Target"}
                </h2>
                <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
                  Token dienkripsi AES-256-GCM + AAD di SQLite sebelum disimpan.
                </p>
              </div>
              <button
                type="button"
                onClick={() => setFormOpen(false)}
                aria-label="Tutup form profile"
                className="flex h-8 w-8 items-center justify-center rounded-md text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)]"
              >
                <X size={16} />
              </button>
            </div>

            <form onSubmit={profileForm.handleSubmit(onSaveProfile)} className="mt-4 space-y-3.5">
              <div>
                <label htmlFor="pc-name" className="mb-1 block text-xs font-medium">
                  Nama PC Target
                </label>
                <input
                  id="pc-name"
                  type="text"
                  placeholder="Contoh: PC Studio / Laptop Kantor"
                  {...profileForm.register("name")}
                  className="h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-xs outline-none focus:border-[var(--win-accent)]"
                />
                {profileForm.formState.errors.name && (
                  <p className="mt-1 text-[11px] text-[var(--win-danger)]">
                    {profileForm.formState.errors.name.message}
                  </p>
                )}
              </div>

              {editingProfile?.id !== "local" && (
                <div>
                  <label htmlFor="pc-mode" className="mb-1 block text-xs font-medium">
                    Mode Koneksi
                  </label>
                  <select
                    id="pc-mode"
                    {...profileForm.register("mode")}
                    className="h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2.5 text-xs"
                  >
                    <option value="reverse">Reverse WebSocket Agent (NAT-safe outbound)</option>
                    <option value="direct">Direct Pull Proxy (LAN / Tailscale HTTP/HTTPS)</option>
                  </select>
                </div>
              )}

              {watchedMode === "direct" && editingProfile?.id !== "local" && (
                <div>
                  <label htmlFor="pc-endpoint" className="mb-1 block text-xs font-medium">
                    Endpoint URL
                  </label>
                  <input
                    id="pc-endpoint"
                    type="url"
                    placeholder="http://100.x.y.z:9470"
                    {...profileForm.register("endpoint_url")}
                    className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-xs outline-none focus:border-[var(--win-accent)]"
                  />
                  {profileForm.formState.errors.endpoint_url && (
                    <p className="mt-1 text-[11px] text-[var(--win-danger)]">
                      {profileForm.formState.errors.endpoint_url.message}
                    </p>
                  )}
                </div>
              )}

              {editingProfile?.id !== "local" && (
                <div>
                  <label htmlFor="pc-token" className="mb-1 block text-xs font-medium">
                    {watchedMode === "reverse"
                      ? "Agent Token (opsional — kosongkan untuk auto-generate CSPRNG)"
                      : "Remote Bearer / Agent Token"}
                  </label>
                  <input
                    id="pc-token"
                    type="password"
                    placeholder={
                      editingProfile?.has_token ? "Biarkan kosong untuk pertahankan token lama" : ""
                    }
                    {...profileForm.register("token")}
                    className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-xs outline-none focus:border-[var(--win-accent)]"
                  />
                </div>
              )}

              <div>
                <label htmlFor="pc-rustdesk" className="mb-1 block text-xs font-medium">
                  RustDesk ID (opsional — untuk Remote Desktop GUI)
                </label>
                <input
                  id="pc-rustdesk"
                  type="text"
                  placeholder="Contoh: 123 456 789"
                  {...profileForm.register("rustdesk_id")}
                  className="font-mono-num h-9 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-xs outline-none focus:border-[var(--win-accent)]"
                />
              </div>

              <div className="flex items-center justify-end gap-2 pt-2">
                <button
                  type="button"
                  onClick={() => setFormOpen(false)}
                  className="h-9 rounded-md border border-[var(--win-border)] px-3.5 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
                >
                  Batal
                </button>
                <button
                  type="submit"
                  disabled={createProfile.isPending || updateProfile.isPending}
                  className="h-9 rounded-md bg-[var(--win-accent)] px-4 text-xs font-semibold text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)] disabled:opacity-60"
                >
                  {createProfile.isPending || updateProfile.isPending
                    ? "Menyimpan..."
                    : editingProfile
                      ? "Simpan Perubahan"
                      : "Simpan Profile"}
                </button>
              </div>
            </form>
          </dialog>
        </div>
      )}

      {/* Enrollment Token & Agent CLI Modal */}
      {tokenDialogData && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-[2px]">
          <dialog
            open
            aria-labelledby="agent-cli-modal-title"
            className="static m-0 max-h-[90dvh] w-full max-w-lg overflow-y-auto rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-5 sm:p-6 text-[var(--win-text-primary)] shadow-2xl"
          >
            <div className="flex items-start justify-between gap-3">
              <div>
                <h2 id="agent-cli-modal-title" className="text-sm font-bold">
                  Reverse WebSocket Agent Enrollment
                </h2>
                <p className="mt-0.5 text-xs text-[var(--win-text-secondary)]">
                  Jalankan perintah berikut di PC Windows target (ganti IP hub dengan IP Tailscale /
                  LAN PC ini).
                </p>
              </div>
              <button
                type="button"
                onClick={() => setTokenDialogData(null)}
                aria-label="Tutup dialog enrollment token"
                className="flex h-8 w-8 items-center justify-center rounded-md text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)]"
              >
                <X size={16} />
              </button>
            </div>

            <div className="mt-4 space-y-3 text-xs">
              <div>
                <span className="mb-1 block font-medium text-[var(--win-text-secondary)]">
                  Agent Token (tampil 1x)
                </span>
                <div className="flex items-center gap-2 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-2.5">
                  <code className="font-mono-num flex-1 break-all text-[11px]">
                    {tokenDialogData.token}
                  </code>
                  <button
                    type="button"
                    onClick={() => void copyText(tokenDialogData.token, "Agent Token")}
                    className="flex h-7 shrink-0 items-center gap-1 rounded border border-[var(--win-border)] px-2 text-[11px] hover:bg-[var(--win-surface-elevated)]"
                  >
                    <Copy size={13} />
                    <span>Copy</span>
                  </button>
                </div>
              </div>

              <div>
                <span className="mb-1 block font-medium text-[var(--win-text-secondary)]">
                  Perintah CLI Windows Agent
                </span>
                <div className="flex items-start gap-2 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-2.5">
                  <code className="font-mono-num flex-1 break-all text-[11px]">
                    {tokenDialogData.reverse_command}
                  </code>
                  <button
                    type="button"
                    onClick={() => void copyText(tokenDialogData.reverse_command, "Perintah CLI")}
                    className="flex h-7 shrink-0 items-center gap-1 rounded border border-[var(--win-border)] px-2 text-[11px] hover:bg-[var(--win-surface-elevated)]"
                  >
                    <Copy size={13} />
                    <span>Copy</span>
                  </button>
                </div>
              </div>
            </div>

            <div className="mt-5 flex justify-end">
              <button
                type="button"
                onClick={() => setTokenDialogData(null)}
                className="h-9 rounded-md bg-[var(--win-accent)] px-4 text-xs font-semibold text-[var(--win-accent-fg)]"
              >
                Selesai
              </button>
            </div>
          </dialog>
        </div>
      )}
    </div>
  );
}
