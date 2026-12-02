export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  const value = bytes / 1024 ** idx;
  return `${value >= 100 || idx === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[idx]}`;
}

export function formatMemoryMb(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0.0 MB";
  const mb = bytes / (1024 * 1024);
  return `${mb.toFixed(1)} MB`;
}

export function formatRateBps(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) return "0.0 MB/s";
  const mbps = bps / (1024 * 1024);
  if (mbps >= 0.1) return `${mbps.toFixed(1)} MB/s`;
  const kbps = bps / 1024;
  return `${kbps.toFixed(0)} KB/s`;
}

export function formatNetworkBitsPerSec(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return "0 Kbps";
  const bitsPerSec = bytesPerSec * 8;
  if (bitsPerSec >= 1_000_000_000) {
    return `${(bitsPerSec / 1_000_000_000).toFixed(1)} Gbps`;
  }
  if (bitsPerSec >= 1_000_000) {
    return `${(bitsPerSec / 1_000_000).toFixed(1)} Mbps`;
  }
  return `${(bitsPerSec / 1_000).toFixed(0)} Kbps`;
}

export function formatLinkSpeedBitsPerSec(bitsPerSec?: number | null): string {
  if (!bitsPerSec || !Number.isFinite(bitsPerSec) || bitsPerSec <= 0) return "-";
  if (bitsPerSec >= 1_000_000_000) {
    const gbps = bitsPerSec / 1_000_000_000;
    return `${Number.isInteger(gbps) ? gbps.toFixed(0) : gbps.toFixed(1)} Gbps`;
  }
  if (bitsPerSec >= 1_000_000) {
    const mbps = bitsPerSec / 1_000_000;
    return `${Number.isInteger(mbps) ? mbps.toFixed(0) : mbps.toFixed(1)} Mbps`;
  }
  return `${(bitsPerSec / 1_000).toFixed(0)} Kbps`;
}

export function formatGhz(mhz: number): string {
  if (!Number.isFinite(mhz) || mhz <= 0) return "0.00 GHz";
  return `${(mhz / 1000).toFixed(2)} GHz`;
}

export function formatUptimeClock(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const days = Math.floor(safe / 86400);
  const hours = Math.floor((safe % 86400) / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const secs = safe % 60;
  return `${days}:${String(hours).padStart(2, "0")}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

export function getWin11HeatmapClass(intensityPct: number): string {
  if (!Number.isFinite(intensityPct) || intensityPct < 2) {
    return "bg-transparent";
  }
  if (intensityPct < 15) {
    return "bg-[#FFF4CE] text-[#5F4B00] dark:bg-[#FCE100]/12 dark:text-[#FCE883]";
  }
  if (intensityPct < 40) {
    return "bg-[#FCE100]/60 text-[#3B2E00] dark:bg-[#FCE100]/26 dark:text-[#FFF29C]";
  }
  if (intensityPct < 70) {
    return "bg-[#FFB900]/75 text-[#2D1A00] dark:bg-[#FFB900]/36 dark:text-[#FFD670]";
  }
  return "bg-[#D83B01]/80 text-white dark:bg-[#D83B01]/48 dark:text-[#FFD4C7]";
}
