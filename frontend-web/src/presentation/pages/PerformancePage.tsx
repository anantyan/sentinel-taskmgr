import { useSystemOverviewQuery } from "@/application/hooks/use-system";
import { useTrimMemoryMutation } from "@/application/hooks/use-telemetry-stream";
import { resolveHostCapabilities } from "@/domain/entities/pc-profile.entity";
import type { NetworkTelemetry, PerfHistoryPoint } from "@/domain/entities/telemetry.entity";
import { LiveCanvasChart } from "@/presentation/components/charts/LiveCanvasChart";
import { useAuthStore } from "@/presentation/stores/auth.store";
import { useLatestTelemetry, usePerfHistory } from "@/presentation/stores/telemetry.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import {
  formatBytes,
  formatGhz,
  formatLinkSpeedBitsPerSec,
  formatNetworkBitsPerSec,
  formatRateBps,
  formatUptimeClock,
} from "@/presentation/utils/telemetry-format";
import {
  Bluetooth,
  Broom,
  Cpu,
  Globe,
  GraphicsCard,
  HardDrive,
  LockKey,
  Memory,
  PlugsConnected,
  ShieldCheck,
  WifiHigh,
} from "@phosphor-icons/react";
import { useState } from "react";

type PerfResourceTab = "cpu" | "memory" | "disk" | "network" | "gpu";

export function getNetworkAdapterSeries(
  history: PerfHistoryPoint[],
  adapterName: string,
  totalAdapterCount: number,
): { rxSeries: number[]; txSeries: number[]; maxScale: number } {
  const rxSeries: number[] = [];
  const txSeries: number[] = [];
  for (const h of history) {
    const sample = h.per_network?.[adapterName];
    if (sample) {
      rxSeries.push(sample.rx_bps);
      txSeries.push(sample.tx_bps);
    } else if (!h.per_network && totalAdapterCount <= 1) {
      rxSeries.push(h.net_rx_bps);
      txSeries.push(h.net_tx_bps);
    } else {
      rxSeries.push(0);
      txSeries.push(0);
    }
  }
  const maxScale = Math.max(1024 * 16, ...rxSeries, ...txSeries);
  return { rxSeries, txSeries, maxScale };
}

function getAdapterVisual(net: NetworkTelemetry) {
  const lower = `${net.name} ${net.description ?? ""}`.toLowerCase();
  const kind =
    net.adapter_kind ??
    (net.is_tailscale || lower.includes("tailscale")
      ? "vpn"
      : lower.includes("bluetooth")
        ? "bluetooth"
        : lower.includes("wi-fi") || lower.includes("wifi") || lower.includes("wireless")
          ? "wifi"
          : lower.includes("ethernet")
            ? "ethernet"
            : "other");

  switch (kind) {
    case "bluetooth":
      return {
        kind,
        Icon: Bluetooth,
        color: "#3B82F6",
        secondaryColor: "#93C5FD",
        badge: "BT",
        badgeClass: "bg-[#3B82F6]/20 text-[#60A5FA]",
        subtitle: "Bluetooth Personal Area Network",
      };
    case "vpn":
      return {
        kind,
        Icon: ShieldCheck,
        color: "#D9822B",
        secondaryColor: "#60CDFF",
        badge: "VPN",
        badgeClass: "bg-[#D9822B]/20 text-[#F5A65B]",
        subtitle: net.is_tailscale ? "Tailscale Mesh VPN Interface" : "Virtual Private Network",
      };
    case "ethernet":
      return {
        kind,
        Icon: PlugsConnected,
        color: "#10B981",
        secondaryColor: "#60CDFF",
        badge: "LAN",
        badgeClass: "bg-[#10B981]/20 text-[#34D399]",
        subtitle: "Wired Ethernet Adapter",
      };
    case "wifi":
      return {
        kind,
        Icon: WifiHigh,
        color: "#D9822B",
        secondaryColor: "#60CDFF",
        badge: null,
        badgeClass: "",
        subtitle: "Wi-Fi Wireless Adapter",
      };
    default:
      return {
        kind,
        Icon: Globe,
        color: "#D9822B",
        secondaryColor: "#60CDFF",
        badge: null,
        badgeClass: "",
        subtitle: "Network Adapter",
      };
  }
}

export function PerformancePage() {
  const { snapshot } = useLatestTelemetry();
  const history = usePerfHistory();
  const overviewQuery = useSystemOverviewQuery();
  const caps = resolveHostCapabilities(overviewQuery.data);
  const actionToken = useAuthStore((s) => s.actionToken);
  const actionExpiresAt = useAuthStore((s) => s.actionUnlockExpiresAt);
  const setPinModalOpen = useUiStore((s) => s.setPinModalOpen);

  const [selectedTab, setSelectedTab] = useState<PerfResourceTab>("cpu");
  const [selectedDiskIdx, setSelectedDiskIdx] = useState(0);
  const [selectedNetName, setSelectedNetName] = useState<string | null>(null);
  const [cpuGridMode, setCpuGridMode] = useState<"overall" | "logical">("logical");
  const [trimResultMsg, setTrimResultMsg] = useState<string | null>(null);

  const trimMutation = useTrimMemoryMutation();

  if (!snapshot) {
    return (
      <div className="mx-auto max-w-6xl rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-8 text-center text-xs text-[var(--win-text-secondary)]">
        Menginisialisasi grafik telemetri Performance 60fps...
      </div>
    );
  }

  const cpuSeries = history.map((h) => h.cpu_total);
  const memSeries = history.map((h) => h.memory_pct);
  const diskSeries = history.map((h) => h.disk_active_pct);
  const gpuSeries = history.map((h) => h.gpu_pct);

  const primaryDisk = snapshot.disks[selectedDiskIdx] ?? snapshot.disks[0];
  const primaryNet =
    snapshot.networks.find((n) => n.name === selectedNetName) ?? snapshot.networks[0];
  const primaryNetSeries = primaryNet
    ? getNetworkAdapterSeries(history, primaryNet.name, snapshot.networks.length)
    : null;
  const primaryNetVisual = primaryNet ? getAdapterVisual(primaryNet) : null;

  const isActionUnlocked = Boolean(
    actionToken && actionExpiresAt && actionExpiresAt > Math.floor(Date.now() / 1000),
  );

  const logicalCores = snapshot.cpu.per_core_usage_pct.map((usage, coreIndex) => ({
    key: `cpu-core-${coreIndex}`,
    coreIndex,
    usage,
  }));

  const handleTrimMemory = async () => {
    if (!isActionUnlocked) {
      setPinModalOpen(true);
      setTrimResultMsg("Buka Action PIN terlebih dahulu untuk menjalankan Trim Working Sets.");
      return;
    }
    try {
      const res = await trimMutation.mutateAsync();
      setTrimResultMsg(
        `Berhasil memangkas ${res.trimmed_processes} proses · RAM dibebaskan ${formatBytes(res.reclaimed_bytes)}.`,
      );
    } catch {
      setTrimResultMsg("Gagal menjalankan Trim Working Sets.");
    }
  };

  return (
    <div className="mx-auto flex max-w-7xl flex-col gap-4 lg:flex-row">
      {/* Left Resource Rail (Windows 11 Performance Style) */}
      <aside
        aria-label="Performance resource selector"
        className="flex shrink-0 gap-2 overflow-x-auto pb-1 lg:w-[260px] lg:flex-col lg:overflow-visible lg:pb-0"
      >
        {/* CPU Card */}
        <button
          type="button"
          onClick={() => setSelectedTab("cpu")}
          className={`flex min-w-[175px] flex-col gap-1.5 rounded-lg border p-2.5 text-left transition-colors lg:min-w-0 ${
            selectedTab === "cpu"
              ? "border-[var(--win-accent)] bg-[var(--win-surface-elevated)]"
              : "border-[var(--win-border)] bg-[var(--win-surface)] hover:bg-[var(--win-surface-elevated)]/60"
          }`}
        >
          <div className="flex items-center justify-between text-xs font-semibold">
            <span className="flex items-center gap-1.5">
              <Cpu size={15} className="text-[#60CDFF]" />
              CPU
            </span>
            <span className="font-mono-num text-[11px] text-[var(--win-text-secondary)]">
              {snapshot.cpu.total_usage_pct.toFixed(0)}% {formatGhz(snapshot.cpu.frequency_mhz)}
            </span>
          </div>
          <LiveCanvasChart values={cpuSeries} color="#60CDFF" height={38} showGrid={false} />
        </button>

        {/* Memory Card */}
        <button
          type="button"
          onClick={() => setSelectedTab("memory")}
          className={`flex min-w-[175px] flex-col gap-1.5 rounded-lg border p-2.5 text-left transition-colors lg:min-w-0 ${
            selectedTab === "memory"
              ? "border-[#B47CFF] bg-[var(--win-surface-elevated)]"
              : "border-[var(--win-border)] bg-[var(--win-surface)] hover:bg-[var(--win-surface-elevated)]/60"
          }`}
        >
          <div className="flex items-center justify-between text-xs font-semibold">
            <span className="flex items-center gap-1.5">
              <Memory size={15} className="text-[#B47CFF]" />
              Memory
            </span>
            <span className="font-mono-num text-[11px] text-[var(--win-text-secondary)]">
              {snapshot.memory.usage_pct.toFixed(0)}%
            </span>
          </div>
          <p className="font-mono-num text-[10px] text-[var(--win-text-secondary)]">
            {formatBytes(snapshot.memory.used_bytes)} / {formatBytes(snapshot.memory.total_bytes)}
          </p>
          <LiveCanvasChart values={memSeries} color="#B47CFF" height={34} showGrid={false} />
        </button>

        {/* Disks */}
        {snapshot.disks.map((disk, idx) => (
          <button
            key={`${disk.mount_point}-${idx}`}
            type="button"
            onClick={() => {
              setSelectedDiskIdx(idx);
              setSelectedTab("disk");
            }}
            className={`flex min-w-[175px] flex-col gap-1.5 rounded-lg border p-2.5 text-left transition-colors lg:min-w-0 ${
              selectedTab === "disk" && selectedDiskIdx === idx
                ? "border-[#6CCB5F] bg-[var(--win-surface-elevated)]"
                : "border-[var(--win-border)] bg-[var(--win-surface)] hover:bg-[var(--win-surface-elevated)]/60"
            }`}
          >
            <div className="flex items-center justify-between text-xs font-semibold">
              <span className="flex items-center gap-1.5 truncate">
                <HardDrive size={15} className="shrink-0 text-[#6CCB5F]" />
                Disk ({disk.mount_point})
              </span>
              <span className="font-mono-num text-[11px] text-[var(--win-text-secondary)]">
                {disk.active_time_pct.toFixed(0)}%
              </span>
            </div>
            <p className="text-[10px] text-[var(--win-text-secondary)]">{disk.disk_kind}</p>
            <LiveCanvasChart values={diskSeries} color="#6CCB5F" height={34} showGrid={false} />
          </button>
        ))}

        {/* Network Adapters (each adapter gets its own independent RX/TX graph, icon & color) */}
        {snapshot.networks.slice(0, 6).map((net) => {
          const visual = getAdapterVisual(net);
          const Icon = visual.Icon;
          const netSeries = getNetworkAdapterSeries(history, net.name, snapshot.networks.length);
          const isSelected = selectedTab === "network" && primaryNet?.name === net.name;
          return (
            <button
              key={net.name}
              type="button"
              onClick={() => {
                setSelectedNetName(net.name);
                setSelectedTab("network");
              }}
              className={`flex min-w-[175px] flex-col gap-1.5 rounded-lg border p-2.5 text-left transition-colors lg:min-w-0 ${
                isSelected
                  ? "bg-[var(--win-surface-elevated)]"
                  : "border-[var(--win-border)] bg-[var(--win-surface)] hover:bg-[var(--win-surface-elevated)]/60"
              }`}
              style={isSelected ? { borderColor: visual.color } : undefined}
            >
              <div className="flex items-center justify-between gap-1 text-xs font-semibold">
                <span className="flex items-center gap-1.5 truncate">
                  <Icon size={15} className="shrink-0" style={{ color: visual.color }} />
                  <span className="truncate">{net.is_tailscale ? "Tailscale" : net.name}</span>
                </span>
                {visual.badge && (
                  <span className={`rounded px-1 text-[9px] font-bold ${visual.badgeClass}`}>
                    {visual.badge}
                  </span>
                )}
              </div>
              <p className="font-mono-num truncate text-[10px] text-[var(--win-text-secondary)]">
                R: {formatNetworkBitsPerSec(net.rx_bytes_per_sec)} · S:{" "}
                {formatNetworkBitsPerSec(net.tx_bytes_per_sec)}
              </p>
              <LiveCanvasChart
                values={netSeries.rxSeries}
                secondaryValues={netSeries.txSeries}
                maxValue={netSeries.maxScale}
                color={visual.color}
                secondaryColor={visual.secondaryColor}
                height={34}
                showGrid={false}
              />
            </button>
          );
        })}

        {/* GPU Card */}
        <button
          type="button"
          onClick={() => setSelectedTab("gpu")}
          className={`flex min-w-[175px] flex-col gap-1.5 rounded-lg border p-2.5 text-left transition-colors lg:min-w-0 ${
            selectedTab === "gpu"
              ? "border-[#60CDFF] bg-[var(--win-surface-elevated)]"
              : "border-[var(--win-border)] bg-[var(--win-surface)] hover:bg-[var(--win-surface-elevated)]/60"
          }`}
        >
          <div className="flex items-center justify-between text-xs font-semibold">
            <span className="flex items-center gap-1.5">
              <GraphicsCard size={15} className="text-[#60CDFF]" />
              GPU 0
            </span>
            <span className="font-mono-num text-[11px] text-[var(--win-text-secondary)]">
              {snapshot.gpu.utilization_pct.toFixed(0)}%
            </span>
          </div>
          <p className="truncate text-[10px] text-[var(--win-text-secondary)]">
            {snapshot.gpu.name}
          </p>
          <LiveCanvasChart values={gpuSeries} color="#60CDFF" height={34} showGrid={false} />
        </button>
      </aside>

      {/* Right Detail Panel */}
      <section className="min-w-0 flex-1 rounded-lg border border-[var(--win-border)] bg-[var(--win-surface)] p-4 md:p-5">
        {selectedTab === "cpu" && (
          <div className="space-y-4">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div>
                <h1 className="text-lg font-semibold">CPU</h1>
                <p className="text-xs text-[var(--win-text-secondary)]">{snapshot.cpu.brand}</p>
              </div>
              <div className="inline-flex rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-0.5 text-xs">
                <button
                  type="button"
                  onClick={() => setCpuGridMode("overall")}
                  className={`rounded px-2.5 py-1 font-medium ${
                    cpuGridMode === "overall"
                      ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                      : "text-[var(--win-text-secondary)]"
                  }`}
                >
                  Overall utilization
                </button>
                <button
                  type="button"
                  onClick={() => setCpuGridMode("logical")}
                  className={`rounded px-2.5 py-1 font-medium ${
                    cpuGridMode === "logical"
                      ? "bg-[var(--win-accent)] text-[var(--win-accent-fg)]"
                      : "text-[var(--win-text-secondary)]"
                  }`}
                >
                  Logical processors ({snapshot.cpu.logical_processors})
                </button>
              </div>
            </div>

            {cpuGridMode === "overall" ? (
              <div className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-3">
                <div className="mb-2 flex items-center justify-between text-xs text-[var(--win-text-secondary)]">
                  <span>% Utilization (60 seconds)</span>
                  <span className="font-mono-num">100%</span>
                </div>
                <LiveCanvasChart
                  values={cpuSeries}
                  color="#60CDFF"
                  height={210}
                  ariaLabel="CPU overall utilization chart"
                />
              </div>
            ) : (
              <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 xl:grid-cols-4">
                {logicalCores.map((core) => {
                  const coreSeries = history.map((h) => h.per_core[core.coreIndex] ?? core.usage);
                  return (
                    <div
                      key={core.key}
                      data-testid="logical-core-card"
                      className="rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-2"
                    >
                      <div className="mb-1 flex items-center justify-between text-[11px]">
                        <span className="font-medium text-[var(--win-text-secondary)]">
                          CPU {core.coreIndex}
                        </span>
                        <span className="font-mono-num font-semibold text-[#60CDFF]">
                          {core.usage.toFixed(0)}%
                        </span>
                      </div>
                      <LiveCanvasChart values={coreSeries} color="#60CDFF" height={68} />
                    </div>
                  );
                })}
              </div>
            )}

            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 border-t border-[var(--win-border)] pt-4 text-xs sm:grid-cols-4">
              <div>
                <dt className="text-[var(--win-text-secondary)]">Utilization</dt>
                <dd className="font-mono-num mt-0.5 text-lg font-bold">
                  {snapshot.cpu.total_usage_pct.toFixed(0)}%
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Speed</dt>
                <dd className="font-mono-num mt-0.5 text-lg font-bold">
                  {formatGhz(snapshot.cpu.frequency_mhz)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Processes</dt>
                <dd className="font-mono-num mt-0.5 text-lg font-bold">
                  {snapshot.cpu.process_count}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Up time</dt>
                <dd className="font-mono-num mt-0.5 text-lg font-bold">
                  {formatUptimeClock(snapshot.cpu.uptime_seconds)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Threads</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {snapshot.cpu.thread_count.toLocaleString()}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Handles</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {snapshot.cpu.handle_count.toLocaleString()}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Cores</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {snapshot.cpu.physical_cores}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Logical processors</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {snapshot.cpu.logical_processors}
                </dd>
              </div>
            </dl>
          </div>
        )}

        {selectedTab === "memory" && (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h1 className="text-lg font-semibold">Memory</h1>
                <p className="font-mono-num text-xs text-[var(--win-text-secondary)]">
                  {formatBytes(snapshot.memory.total_bytes)} Total System Memory
                </p>
              </div>
              <button
                type="button"
                disabled={trimMutation.isPending || !caps.supports_trim_ram}
                onClick={handleTrimMemory}
                title={
                  !caps.supports_trim_ram
                    ? "RAM cache trim tidak didukung di target OS ini"
                    : caps.os_family === "linux"
                      ? "Sync & drop kernel page cache (membutuhkan root)"
                      : caps.os_family === "macos"
                        ? "Jalankan purge disk/inactive memory (membutuhkan root)"
                        : "EmptyWorkingSet pada proses non-sistem"
                }
                className="flex h-9 items-center gap-2 rounded-md bg-[var(--win-accent)] px-3.5 text-xs font-semibold text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)] disabled:opacity-60"
              >
                {!isActionUnlocked && <LockKey size={14} />}
                <Broom size={15} />
                <span>
                  {trimMutation.isPending
                    ? "Membersihkan RAM..."
                    : caps.os_family === "linux"
                      ? "Drop Page Cache (root)"
                      : caps.os_family === "macos"
                        ? "Purge Memory (root)"
                        : "Trim Working Sets (Free RAM)"}
                </span>
              </button>
            </div>

            {trimResultMsg && (
              <p className="rounded-md border border-[var(--win-accent)]/35 bg-[var(--win-accent)]/10 px-3 py-2 text-xs">
                {trimResultMsg}
              </p>
            )}

            <div className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-3">
              <div className="mb-2 flex items-center justify-between text-xs text-[var(--win-text-secondary)]">
                <span>Memory usage (60 seconds)</span>
                <span className="font-mono-num">{formatBytes(snapshot.memory.total_bytes)}</span>
              </div>
              <LiveCanvasChart
                values={memSeries}
                color="#B47CFF"
                height={190}
                ariaLabel="Memory usage chart"
              />
            </div>

            {/* Memory Composition Segmented Bar */}
            <div>
              <p className="mb-1.5 text-xs font-medium text-[var(--win-text-secondary)]">
                Memory composition
              </p>
              <div className="flex h-4 w-full overflow-hidden rounded border border-[var(--win-border)] bg-[var(--win-surface-subtle)]">
                <div
                  title="In Use"
                  className="bg-[#B47CFF]"
                  style={{
                    width: `${
                      snapshot.memory.total_bytes > 0
                        ? (snapshot.memory.used_bytes / snapshot.memory.total_bytes) * 100
                        : 0
                    }%`,
                  }}
                />
                <div
                  title="Cached"
                  className="bg-[#60CDFF]/60"
                  style={{
                    width: `${
                      snapshot.memory.total_bytes > 0
                        ? Math.min(
                            100,
                            (snapshot.memory.cached_bytes / snapshot.memory.total_bytes) * 100,
                          )
                        : 0
                    }%`,
                  }}
                />
              </div>
            </div>

            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 border-t border-[var(--win-border)] pt-4 text-xs sm:grid-cols-3">
              <div>
                <dt className="text-[var(--win-text-secondary)]">In use</dt>
                <dd className="font-mono-num mt-0.5 text-base font-bold">
                  {formatBytes(snapshot.memory.used_bytes)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Available</dt>
                <dd className="font-mono-num mt-0.5 text-base font-bold">
                  {formatBytes(snapshot.memory.available_bytes)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Committed</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatBytes(snapshot.memory.committed_bytes)} /{" "}
                  {formatBytes(snapshot.memory.commit_limit_bytes)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Cached</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatBytes(snapshot.memory.cached_bytes)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Paged pool</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatBytes(snapshot.memory.paged_pool_bytes)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Non-paged pool</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatBytes(snapshot.memory.non_paged_pool_bytes)}
                </dd>
              </div>
            </dl>
          </div>
        )}

        {selectedTab === "disk" && primaryDisk && (
          <div className="space-y-4">
            <div>
              <h1 className="text-lg font-semibold">Disk ({primaryDisk.mount_point})</h1>
              <p className="text-xs text-[var(--win-text-secondary)]">
                {primaryDisk.name} · {primaryDisk.disk_kind} · {primaryDisk.file_system}
              </p>
            </div>
            <div className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-3">
              <div className="mb-2 flex items-center justify-between text-xs text-[var(--win-text-secondary)]">
                <span>Active time (60 seconds)</span>
                <span className="font-mono-num">{primaryDisk.active_time_pct.toFixed(0)}%</span>
              </div>
              <LiveCanvasChart
                values={diskSeries}
                color="#6CCB5F"
                height={200}
                ariaLabel={`Disk ${primaryDisk.mount_point} active time chart`}
              />
            </div>
            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 border-t border-[var(--win-border)] pt-4 text-xs sm:grid-cols-4">
              <div>
                <dt className="text-[var(--win-text-secondary)]">Active time</dt>
                <dd className="font-mono-num mt-0.5 text-base font-bold">
                  {primaryDisk.active_time_pct.toFixed(0)}%
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Read speed</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatRateBps(primaryDisk.read_bytes_per_sec)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Write speed</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatRateBps(primaryDisk.write_bytes_per_sec)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Capacity / Free</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatBytes(primaryDisk.total_bytes)} /{" "}
                  {formatBytes(primaryDisk.available_bytes)}
                </dd>
              </div>
            </dl>
          </div>
        )}

        {selectedTab === "network" && primaryNet && primaryNetSeries && primaryNetVisual && (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h1 className="text-lg font-semibold">{primaryNet.name}</h1>
                <p className="text-xs text-[var(--win-text-secondary)]">
                  {primaryNet.description ?? primaryNetVisual.subtitle}
                </p>
              </div>
              <div className="flex items-center gap-2">
                {primaryNet.link_speed_bps && (
                  <span className="font-mono-num rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-2 py-1 text-[11px] font-semibold text-[var(--win-text-secondary)]">
                    Link {formatLinkSpeedBitsPerSec(primaryNet.link_speed_bps)}
                  </span>
                )}
                {primaryNet.is_tailscale ? (
                  <span className="rounded-md bg-[#D9822B]/20 px-2.5 py-1 text-xs font-semibold text-[#F5A65B]">
                    Tailscale Active
                  </span>
                ) : (
                  primaryNetVisual.badge && (
                    <span
                      className={`rounded-md px-2.5 py-1 text-xs font-semibold ${primaryNetVisual.badgeClass}`}
                    >
                      {primaryNetVisual.badge === "BT"
                        ? "Bluetooth PAN Active"
                        : primaryNetVisual.badge}
                    </span>
                  )
                )}
              </div>
            </div>
            <div className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-3">
              <div className="mb-2 flex items-center justify-between text-xs text-[var(--win-text-secondary)]">
                <span>Throughput (Solid: Receive · Dashed: Send)</span>
                <span className="font-mono-num" data-testid="net-chart-max-scale">
                  {formatNetworkBitsPerSec(primaryNetSeries.maxScale)}
                </span>
              </div>
              <LiveCanvasChart
                values={primaryNetSeries.rxSeries}
                secondaryValues={primaryNetSeries.txSeries}
                maxValue={primaryNetSeries.maxScale}
                color={primaryNetVisual.color}
                secondaryColor={primaryNetVisual.secondaryColor}
                height={200}
                ariaLabel={`Network ${primaryNet.name} throughput chart`}
              />
            </div>
            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 border-t border-[var(--win-border)] pt-4 text-xs sm:grid-cols-4">
              <div>
                <dt className="text-[var(--win-text-secondary)]">Receive</dt>
                <dd
                  className="font-mono-num mt-0.5 text-base font-bold"
                  style={{ color: primaryNetVisual.color }}
                >
                  {formatNetworkBitsPerSec(primaryNet.rx_bytes_per_sec)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Send</dt>
                <dd
                  className="font-mono-num mt-0.5 text-base font-bold"
                  style={{ color: primaryNetVisual.secondaryColor }}
                >
                  {formatNetworkBitsPerSec(primaryNet.tx_bytes_per_sec)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">IPv4 / Link Speed</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {primaryNet.ipv4 ?? "-"}
                  {primaryNet.link_speed_bps
                    ? ` · ${formatLinkSpeedBitsPerSec(primaryNet.link_speed_bps)}`
                    : ""}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Total RX / TX</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatBytes(primaryNet.total_rx_bytes)} /{" "}
                  {formatBytes(primaryNet.total_tx_bytes)}
                </dd>
              </div>
            </dl>
          </div>
        )}

        {selectedTab === "gpu" && (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h1 className="text-lg font-semibold">GPU 0</h1>
                <p className="text-xs text-[var(--win-text-secondary)]">{snapshot.gpu.name}</p>
              </div>
              {!snapshot.gpu.available && (
                <span className="rounded border border-[var(--win-warning)]/40 bg-[var(--win-warning)]/10 px-2.5 py-1 text-[11px] font-medium text-[var(--win-warning)]">
                  Telemetry GPU native tidak diekspos oleh host/driver ({caps.os_variant})
                </span>
              )}
            </div>
            <div className="rounded-lg border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-3">
              <div className="mb-2 flex items-center justify-between text-xs text-[var(--win-text-secondary)]">
                <span>GPU Engine Utilization (60 seconds)</span>
                <span className="font-mono-num">{snapshot.gpu.utilization_pct.toFixed(0)}%</span>
              </div>
              <LiveCanvasChart
                values={gpuSeries}
                color="#60CDFF"
                height={200}
                ariaLabel="GPU utilization chart"
              />
            </div>
            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 border-t border-[var(--win-border)] pt-4 text-xs sm:grid-cols-3">
              <div>
                <dt className="text-[var(--win-text-secondary)]">Utilization</dt>
                <dd className="font-mono-num mt-0.5 text-lg font-bold">
                  {snapshot.gpu.utilization_pct.toFixed(0)}%
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Dedicated GPU memory</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatBytes(snapshot.gpu.dedicated_used_bytes)}
                </dd>
              </div>
              <div>
                <dt className="text-[var(--win-text-secondary)]">Shared GPU memory</dt>
                <dd className="font-mono-num mt-0.5 font-semibold">
                  {formatBytes(snapshot.gpu.shared_used_bytes)}
                </dd>
              </div>
            </dl>
          </div>
        )}
      </section>
    </div>
  );
}
