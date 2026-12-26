import { useLogoutMutation } from "@/application/hooks/use-auth";
import {
  usePcProfilesQuery,
  useSettingsQuery,
  useSystemOverviewQuery,
  useUpdateSettingsMutation,
} from "@/application/hooks/use-system";
import { useTelemetryStream } from "@/application/hooks/use-telemetry-stream";
import { resolveHostCapabilities } from "@/domain/entities/pc-profile.entity";
import { PinUnlockDialog } from "@/presentation/components/auth/PinUnlockDialog";
import { PanicReliefModal } from "@/presentation/components/kill-switch/PanicReliefModal";
import { useActionUnlockState, useAuthUser } from "@/presentation/stores/auth.store";
import {
  useRecentSpikeAlerts,
  useTelemetryStatus,
  useTelemetryStore,
} from "@/presentation/stores/telemetry.store";
import { useUiShellState, useUiStore } from "@/presentation/stores/ui.store";
import {
  AppWindow,
  ArrowSquareOut,
  Cpu,
  Desktop,
  DotsThreeOutline,
  GearSix,
  Lightning,
  List,
  LockKey,
  LockKeyOpen,
  MagnifyingGlass,
  Moon,
  Pulse,
  PuzzlePiece,
  ShieldWarning,
  SignOut,
  SquaresFour,
  Sun,
  Users,
  X,
} from "@phosphor-icons/react";
import { Link, useRouterState } from "@tanstack/react-router";
import { type ReactNode, useEffect, useState } from "react";

export interface NavTabItem {
  id: string;
  label: string;
  to:
    | "/processes"
    | "/performance"
    | "/startup"
    | "/users"
    | "/details"
    | "/services"
    | "/kill-switch"
    | "/settings";
  icon: typeof AppWindow;
  mobilePrimary?: boolean;
}

export const TASK_MANAGER_NAV_ITEMS: NavTabItem[] = [
  { id: "processes", label: "Processes", to: "/processes", icon: AppWindow, mobilePrimary: true },
  { id: "performance", label: "Performance", to: "/performance", icon: Pulse, mobilePrimary: true },
  { id: "startup", label: "Startup apps", to: "/startup", icon: Lightning },
  { id: "users", label: "Users", to: "/users", icon: Users },
  { id: "details", label: "Details", to: "/details", icon: SquaresFour },
  { id: "services", label: "Services", to: "/services", icon: PuzzlePiece },
  {
    id: "kill-switch",
    label: "Kill Switch",
    to: "/kill-switch",
    icon: ShieldWarning,
    mobilePrimary: true,
  },
];

export const SETTINGS_NAV_ITEM: NavTabItem = {
  id: "settings",
  label: "Settings",
  to: "/settings",
  icon: GearSix,
};

function formatCountdown(expiresAt: number | null, nowSecs: number): string | null {
  if (!expiresAt || expiresAt <= nowSecs) return null;
  const remaining = expiresAt - nowSecs;
  const mins = Math.floor(remaining / 60);
  const secs = remaining % 60;
  return `${mins}:${String(secs).padStart(2, "0")}`;
}

export function TaskManagerShell({ children }: { children: ReactNode }) {
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const user = useAuthUser();
  const { actionToken, expiresAt } = useActionUnlockState();
  const {
    theme,
    sidebarCollapsed,
    activePcId,
    searchQuery,
    defaultStartPage,
    updateSpeed,
    mobileMoreOpen,
  } = useUiShellState();

  const setTheme = useUiStore((s) => s.setTheme);
  const hydratePreferences = useUiStore((s) => s.hydratePreferences);
  const toggleSidebar = useUiStore((s) => s.toggleSidebar);
  const setActivePcId = useUiStore((s) => s.setActivePcId);
  const setSearchQuery = useUiStore((s) => s.setSearchQuery);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);
  const setPanicModalOpen = useUiStore((s) => s.setPanicModalOpen);
  const setMobileMoreOpen = useUiStore((s) => s.setMobileMoreOpen);

  const overviewQuery = useSystemOverviewQuery();
  const profilesQuery = usePcProfilesQuery();
  const settingsQuery = useSettingsQuery();
  const updateSettings = useUpdateSettingsMutation();
  const logoutMutation = useLogoutMutation();
  const telemetryStatus = useTelemetryStatus();
  const recentAlerts = useRecentSpikeAlerts();
  const dismissAlert = useTelemetryStore((s) => s.dismissAlert);
  useTelemetryStream();

  useEffect(() => {
    if (settingsQuery.data) {
      hydratePreferences(settingsQuery.data);
    }
  }, [settingsQuery.data, hydratePreferences]);

  const handleToggleTheme = () => {
    const next = theme === "dark" ? "light" : "dark";
    setTheme(next);
    updateSettings.mutate(
      {
        default_start_page: defaultStartPage,
        update_speed: updateSpeed,
        theme: next,
      },
      { onError: () => {} },
    );
  };

  const [mobileSearchOpen, setMobileSearchOpen] = useState(false);
  const [nowSecs, setNowSecs] = useState(() => Math.floor(Date.now() / 1000));

  useEffect(() => {
    if (!actionToken || !expiresAt) return;
    const timer = window.setInterval(() => {
      setNowSecs(Math.floor(Date.now() / 1000));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [actionToken, expiresAt]);

  const countdown = actionToken ? formatCountdown(expiresAt, nowSecs) : null;
  const isUnlocked = Boolean(countdown);

  const profiles = profilesQuery.data ?? [];
  const activeProfile = profiles.find((p) => p.id === activePcId) ??
    profiles[0] ?? {
      id: "local",
      name: overviewQuery.data?.hostname ?? "Local PC",
      mode: "local" as const,
    };

  const isElevated = overviewQuery.data?.is_elevated ?? false;
  const hostCaps = resolveHostCapabilities(overviewQuery.data);
  const elevatedLabel = isElevated
    ? hostCaps.os_family === "windows"
      ? "Admin"
      : "Root"
    : "Standard";

  const isRouteActive = (to: string) =>
    pathname === to || (pathname === "/" && to === "/processes");

  return (
    <div className="flex min-h-[100dvh] flex-col bg-[var(--win-bg)] text-[var(--win-text-primary)]">
      <a
        href="#main-content"
        className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-[100] focus:rounded-md focus:bg-[var(--win-accent)] focus:px-3 focus:py-2 focus:text-xs focus:font-semibold focus:text-[var(--win-accent-fg)]"
      >
        Skip to main content
      </a>
      {/* Top Windows 11 Title & Command Bar */}
      <header className="sticky top-0 z-30 flex h-14 items-center justify-between gap-2 border-b border-[var(--win-border)] bg-[var(--win-surface)] px-3.5 md:gap-3 md:px-5">
        {/* Left: Hamburger + App Brand */}
        <div className="flex items-center gap-2.5">
          <button
            type="button"
            onClick={toggleSidebar}
            aria-label="Toggle navigation sidebar"
            className="hidden h-8 w-8 items-center justify-center rounded-md text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)] hover:text-[var(--win-text-primary)] md:flex"
          >
            <List size={18} />
          </button>
          <div className="flex items-center gap-2">
            <div className="flex h-7 w-7 items-center justify-center rounded-md bg-[var(--win-accent)]/15 text-[var(--win-accent)]">
              <Cpu size={17} weight="duotone" />
            </div>
            <div className="leading-tight">
              <span className="block text-[13px] font-semibold tracking-tight">Task Manager</span>
              <span className="hidden items-center gap-1.5 text-[10px] text-[var(--win-text-secondary)] sm:flex">
                <span
                  className={`inline-block h-1.5 w-1.5 rounded-full ${
                    telemetryStatus === "live"
                      ? "bg-[var(--win-success)]"
                      : telemetryStatus === "paused"
                        ? "bg-[var(--win-warning)]"
                        : "bg-[var(--win-text-secondary)]"
                  }`}
                />
                Sentinel Remote · {telemetryStatus}
              </span>
            </div>
          </div>
        </div>

        {/* Center: Windows 11 Search Box (Desktop) */}
        <div className="hidden max-w-md flex-1 md:block">
          <label className="relative flex items-center">
            <MagnifyingGlass
              size={15}
              className="pointer-events-none absolute left-3 text-[var(--win-text-secondary)]"
            />
            <input
              type="search"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Type a name, publisher, or PID to search"
              aria-label="Search processes, services, or details"
              className="h-8 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] pr-3 pl-9 text-xs text-[var(--win-text-primary)] placeholder:text-[var(--win-text-secondary)] focus:border-[var(--win-accent)]"
            />
          </label>
        </div>

        {/* Right: Active PC Switcher + Elevation + Safety Lock + Theme + Panic */}
        <div className="flex items-center gap-1.5 md:gap-2">
          <button
            type="button"
            onClick={() => setMobileSearchOpen((v) => !v)}
            aria-label="Toggle search bar"
            className="flex h-9 w-9 items-center justify-center rounded-md text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)] md:hidden"
          >
            <MagnifyingGlass size={17} />
          </button>

          {/* PC Profile Switcher */}
          <div className="relative flex items-center">
            <Desktop
              size={14}
              className="pointer-events-none absolute left-2.5 text-[var(--win-success)]"
              weight="duotone"
            />
            <select
              aria-label="Active remote PC profile"
              value={activeProfile.id}
              onChange={(e) => setActivePcId(e.target.value)}
              className="h-8 max-w-[125px] cursor-pointer truncate rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] pr-6 pl-7 text-xs font-medium text-[var(--win-text-primary)] focus:border-[var(--win-accent)] sm:max-w-[200px]"
            >
              {profiles.length > 0 ? (
                profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.mode})
                  </option>
                ))
              ) : (
                <option value="local">{activeProfile.name} (local)</option>
              )}
            </select>
          </div>

          {activeProfile && "rustdesk_id" in activeProfile && activeProfile.rustdesk_id && (
            <a
              href={`rustdesk://${activeProfile.rustdesk_id.replace(/\s+/g, "")}`}
              title={`Open ${activeProfile.name} in RustDesk`}
              aria-label={`Open ${activeProfile.name} in RustDesk`}
              className="hidden h-8 items-center gap-1 rounded-md border border-[var(--win-accent)]/40 bg-[var(--win-accent)]/10 px-2.5 text-xs font-medium text-[var(--win-accent)] hover:bg-[var(--win-accent)]/20 sm:flex"
            >
              <ArrowSquareOut size={14} />
              <span className="hidden lg:inline">RustDesk</span>
            </a>
          )}

          {/* OS Variant Pill */}
          <span
            data-testid="os-variant-badge"
            title={`${hostCaps.os_variant} (${hostCaps.service_manager})`}
            className="hidden items-center rounded border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2 py-1 text-[11px] font-medium text-[var(--win-text-secondary)] xl:inline-flex"
          >
            {hostCaps.os_variant}
          </span>

          {/* Elevation Badge */}
          <span
            data-testid="elevation-badge"
            title={
              isElevated
                ? `Backend berjalan sebagai ${elevatedLabel}`
                : "Backend berjalan sebagai Standard User"
            }
            className={`hidden items-center rounded border px-2 py-1 text-[11px] font-medium lg:inline-flex ${
              isElevated
                ? "border-[var(--win-success)]/40 bg-[var(--win-success)]/10 text-[var(--win-success)]"
                : "border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)]"
            }`}
          >
            {elevatedLabel}
          </span>

          {/* Safety Lock / PIN */}
          <button
            type="button"
            onClick={() => setPinModalOpen(true)}
            aria-label={isUnlocked ? "Safety Lock Terbuka" : "Safety Lock Terkunci"}
            className={`flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium transition-colors ${
              isUnlocked
                ? "border-[var(--win-success)]/45 bg-[var(--win-success)]/15 text-[var(--win-success)]"
                : "border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)] hover:text-[var(--win-text-primary)]"
            }`}
          >
            {isUnlocked ? <LockKeyOpen size={15} weight="duotone" /> : <LockKey size={15} />}
            <span className="font-mono-num hidden sm:inline">
              {isUnlocked ? countdown : "Locked"}
            </span>
          </button>

          {/* Kill Switch Panic Shortcut */}
          <button
            type="button"
            onClick={() => setPanicModalOpen(true)}
            className="flex h-8 items-center gap-1 rounded-md border border-[var(--win-danger)]/35 bg-[var(--win-danger-bg)] px-2.5 text-xs font-semibold text-[var(--win-danger)] hover:opacity-90"
            title="Buka Emergency Relief (Kill Switch)"
          >
            <ShieldWarning size={15} weight="fill" />
            <span className="hidden xl:inline">Panic</span>
          </button>

          {/* Theme Toggle */}
          <button
            type="button"
            onClick={handleToggleTheme}
            aria-label={`Ganti tema ke ${theme === "dark" ? "light" : "dark"} mode`}
            className="hidden h-8 w-8 items-center justify-center rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)] hover:text-[var(--win-text-primary)] md:flex"
          >
            {theme === "dark" ? <Sun size={16} /> : <Moon size={16} />}
          </button>

          {/* Logout */}
          <button
            type="button"
            onClick={() => logoutMutation.mutate()}
            title={user ? `Sign out (${user.username})` : "Sign out"}
            aria-label="Sign out"
            className="hidden h-8 w-8 items-center justify-center rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)] hover:text-[var(--win-danger)] md:flex"
          >
            <SignOut size={16} />
          </button>
        </div>
      </header>

      {/* Mobile Collapsible Search Strip */}
      {mobileSearchOpen && (
        <div className="border-b border-[var(--win-border)] bg-[var(--win-surface)] px-3 py-2 md:hidden">
          <div className="relative flex items-center">
            <MagnifyingGlass
              size={15}
              className="pointer-events-none absolute left-3 text-[var(--win-text-secondary)]"
            />
            <input
              type="search"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Cari nama proses, PID, atau service..."
              aria-label="Search processes, services, or details"
              className="h-10 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] pr-9 pl-9 text-xs text-[var(--win-text-primary)] focus:border-[var(--win-accent)]"
            />
            <button
              type="button"
              onClick={() => setMobileSearchOpen(false)}
              aria-label="Tutup pencarian"
              className="absolute right-2 flex h-7 w-7 items-center justify-center text-[var(--win-text-secondary)]"
            >
              <X size={14} />
            </button>
          </div>
        </div>
      )}

      {/* Main Workspace: Desktop Left Navigation Rail + Content */}
      <div className="flex flex-1">
        <aside
          aria-label="Task Manager primary navigation"
          className={`hidden shrink-0 flex-col justify-between border-r border-[var(--win-border)] bg-[var(--win-surface)] py-3 transition-[width] duration-150 md:sticky md:top-14 md:flex md:h-[calc(100dvh-3.5rem)] ${
            sidebarCollapsed ? "w-[58px]" : "w-[224px]"
          }`}
        >
          <nav className="space-y-1 px-2">
            {TASK_MANAGER_NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const active = isRouteActive(item.to);
              return (
                <Link
                  key={item.id}
                  to={item.to}
                  title={item.label}
                  className={`relative flex h-9 items-center gap-3 rounded-md px-2.5 text-[13px] font-medium ${
                    active
                      ? "bg-[var(--win-surface-elevated)] text-[var(--win-text-primary)]"
                      : "text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)]/60 hover:text-[var(--win-text-primary)]"
                  }`}
                >
                  {active && (
                    <span
                      aria-hidden="true"
                      className="absolute top-1.5 bottom-1.5 left-0 w-[3px] rounded-full bg-[var(--win-accent)]"
                    />
                  )}
                  <Icon
                    size={18}
                    weight={active ? "fill" : "regular"}
                    className={active ? "text-[var(--win-accent)]" : undefined}
                  />
                  {!sidebarCollapsed && <span className="truncate">{item.label}</span>}
                </Link>
              );
            })}
          </nav>

          <div className="border-t border-[var(--win-border)] px-2 pt-2.5">
            {(() => {
              const SettingsIcon = SETTINGS_NAV_ITEM.icon;
              const active = isRouteActive(SETTINGS_NAV_ITEM.to);
              return (
                <Link
                  to={SETTINGS_NAV_ITEM.to}
                  title={SETTINGS_NAV_ITEM.label}
                  className={`relative flex h-9 items-center gap-3 rounded-md px-2.5 text-[13px] font-medium ${
                    active
                      ? "bg-[var(--win-surface-elevated)] text-[var(--win-text-primary)]"
                      : "text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)]/60 hover:text-[var(--win-text-primary)]"
                  }`}
                >
                  {active && (
                    <span
                      aria-hidden="true"
                      className="absolute top-1.5 bottom-1.5 left-0 w-[3px] rounded-full bg-[var(--win-accent)]"
                    />
                  )}
                  <SettingsIcon
                    size={18}
                    weight={active ? "fill" : "regular"}
                    className={active ? "text-[var(--win-accent)]" : undefined}
                  />
                  {!sidebarCollapsed && <span>{SETTINGS_NAV_ITEM.label}</span>}
                </Link>
              );
            })()}
          </div>
        </aside>

        <main
          id="main-content"
          tabIndex={-1}
          className="min-w-0 flex-1 overflow-x-clip px-3.5 py-4 pb-24 md:px-6 md:py-5 md:pb-6"
        >
          {recentAlerts.length > 0 && (
            <div className="mb-3 space-y-1.5">
              {recentAlerts.slice(0, 2).map((alert) => (
                <output
                  key={alert.id}
                  className="flex items-center justify-between gap-2 rounded-md border border-[var(--win-danger)]/40 bg-[var(--win-danger-bg)] px-3 py-2 text-xs text-[var(--win-danger)]"
                >
                  <span className="flex items-center gap-2">
                    <ShieldWarning size={15} weight="fill" />
                    <span>
                      <strong>Watchdog:</strong> {alert.process_name ?? "Host"} ({alert.metric} ={" "}
                      {alert.observed_value.toFixed(1)}) → {alert.action_taken}
                    </span>
                  </span>
                  <button
                    type="button"
                    onClick={() => dismissAlert(alert.id)}
                    aria-label="Tutup notifikasi watchdog"
                  >
                    <X size={13} />
                  </button>
                </output>
              ))}
            </div>
          )}
          {children}
        </main>
      </div>

      {/* Mobile Bottom Navigation Bar (< 768px) */}
      <nav
        aria-label="Mobile quick navigation"
        className="fixed right-0 bottom-0 left-0 z-30 flex h-16 items-center justify-around border-t border-[var(--win-border)] bg-[var(--win-surface)] px-1 md:hidden"
      >
        {TASK_MANAGER_NAV_ITEMS.filter((i) => i.mobilePrimary).map((item) => {
          const Icon = item.icon;
          const active = isRouteActive(item.to);
          return (
            <Link
              key={item.id}
              to={item.to}
              onClick={() => setMobileMoreOpen(false)}
              className={`flex min-h-[44px] min-w-[64px] flex-col items-center justify-center gap-0.5 rounded-md px-2 text-[11px] font-medium ${
                active ? "text-[var(--win-accent)]" : "text-[var(--win-text-secondary)]"
              }`}
            >
              <Icon size={20} weight={active ? "fill" : "regular"} />
              <span>{item.label}</span>
            </Link>
          );
        })}

        <button
          type="button"
          onClick={() => setMobileMoreOpen(!mobileMoreOpen)}
          className={`flex min-h-[44px] min-w-[64px] flex-col items-center justify-center gap-0.5 rounded-md px-2 text-[11px] font-medium ${
            mobileMoreOpen ? "text-[var(--win-accent)]" : "text-[var(--win-text-secondary)]"
          }`}
        >
          <DotsThreeOutline size={20} weight={mobileMoreOpen ? "fill" : "regular"} />
          <span>More</span>
        </button>
      </nav>

      {/* Mobile "More" Drawer Sheet */}
      {mobileMoreOpen && (
        <div className="fixed inset-0 z-40 flex flex-col justify-end bg-black/55 md:hidden">
          <button
            type="button"
            aria-label="Close menu drawer"
            onClick={() => setMobileMoreOpen(false)}
            className="flex-1"
          />
          <div className="rounded-t-2xl border-t border-[var(--win-border)] bg-[var(--win-surface)] p-4 pb-20 shadow-2xl">
            <div className="mb-3 flex items-center justify-between">
              <span className="text-xs font-semibold uppercase tracking-wider text-[var(--win-text-secondary)]">
                Semua Modul Task Manager
              </span>
              <button
                type="button"
                onClick={() => setMobileMoreOpen(false)}
                aria-label="Tutup menu modul"
                className="flex h-9 w-9 items-center justify-center rounded-md text-[var(--win-text-secondary)]"
              >
                <X size={18} />
              </button>
            </div>
            <div className="grid grid-cols-2 gap-2">
              {[...TASK_MANAGER_NAV_ITEMS.filter((i) => !i.mobilePrimary), SETTINGS_NAV_ITEM].map(
                (item) => {
                  const Icon = item.icon;
                  const active = isRouteActive(item.to);
                  return (
                    <Link
                      key={item.id}
                      to={item.to}
                      onClick={() => setMobileMoreOpen(false)}
                      className={`flex min-h-[44px] items-center gap-2.5 rounded-md border px-3 text-xs font-medium ${
                        active
                          ? "border-[var(--win-accent)] bg-[var(--win-surface-elevated)] text-[var(--win-text-primary)]"
                          : "border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-[var(--win-text-secondary)]"
                      }`}
                    >
                      <Icon size={18} weight={active ? "fill" : "regular"} />
                      <span>{item.label}</span>
                    </Link>
                  );
                },
              )}
            </div>
            <div className="mt-3 flex items-center justify-between gap-2 border-t border-[var(--win-border)] pt-3">
              <button
                type="button"
                onClick={handleToggleTheme}
                className="flex min-h-[44px] flex-1 items-center justify-center gap-2 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] text-xs font-medium"
              >
                {theme === "dark" ? <Sun size={16} /> : <Moon size={16} />}
                <span>{theme === "dark" ? "Light Mode" : "Dark Mode"}</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setMobileMoreOpen(false);
                  logoutMutation.mutate();
                }}
                className="flex min-h-[44px] flex-1 items-center justify-center gap-2 rounded-md bg-[var(--win-danger-bg)] text-xs font-semibold text-[var(--win-danger)]"
              >
                <SignOut size={16} />
                <span>Sign Out</span>
              </button>
            </div>
          </div>
        </div>
      )}

      <PinUnlockDialog />
      <PanicReliefModal />
    </div>
  );
}
