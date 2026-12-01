import type { ProcessCategory, ProcessItem } from "@/domain/entities/telemetry.entity";

export type ProcessSortKey = "name" | "cpu" | "memory" | "disk";
export type ProcessSortDir = "asc" | "desc";
export type ProcessViewMode = "grouped" | "flat";

export type VirtualProcessRow =
  | {
      kind: "section";
      id: string;
      category: ProcessCategory;
      title: string;
      count: number;
    }
  | {
      kind: "group";
      id: string;
      name: string;
      category: ProcessCategory;
      count: number;
      cpu_pct: number;
      memory_bytes: number;
      disk_bps: number;
      primary: ProcessItem;
      children: ProcessItem[];
      expanded: boolean;
    }
  | {
      kind: "item";
      id: string;
      process: ProcessItem;
      indented: boolean;
      groupKey?: string;
    };

const CATEGORY_ORDER: Array<{ category: ProcessCategory; title: string }> = [
  { category: "app", title: "Apps" },
  { category: "background", title: "Background processes" },
  { category: "windows", title: "Windows processes" },
];

function getMetricForSort(
  name: string,
  cpu: number,
  memory: number,
  diskBps: number,
  sortKey: ProcessSortKey,
): number | string {
  switch (sortKey) {
    case "name":
      return name.toLowerCase();
    case "memory":
      return memory;
    case "disk":
      return diskBps;
    case "cpu":
      return cpu;
  }
}

function compareValues(a: number | string, b: number | string, dir: ProcessSortDir): number {
  let cmp = 0;
  if (typeof a === "string" && typeof b === "string") {
    cmp = a.localeCompare(b);
  } else {
    cmp = Number(a) - Number(b);
  }
  return dir === "asc" ? cmp : -cmp;
}

export function buildProcessRows(params: {
  processes: ProcessItem[];
  searchQuery: string;
  viewMode: ProcessViewMode;
  sortKey: ProcessSortKey;
  sortDir: ProcessSortDir;
  collapsedSections: Record<string, boolean>;
  expandedGroups: Record<string, boolean>;
}): VirtualProcessRow[] {
  const { processes, searchQuery, viewMode, sortKey, sortDir, collapsedSections, expandedGroups } =
    params;

  const trimmed = searchQuery.trim().toLowerCase();
  const filtered = trimmed
    ? processes.filter((p) => {
        if (p.name.toLowerCase().includes(trimmed)) return true;
        if (String(p.pid).includes(trimmed)) return true;
        if (p.exe_path?.toLowerCase().includes(trimmed)) return true;
        if (p.user?.toLowerCase().includes(trimmed)) return true;
        return false;
      })
    : processes;

  if (viewMode === "flat") {
    const sorted = [...filtered].sort((a, b) => {
      const va = getMetricForSort(
        a.name,
        a.cpu_pct,
        a.memory_bytes,
        a.disk_read_bps + a.disk_write_bps,
        sortKey,
      );
      const vb = getMetricForSort(
        b.name,
        b.cpu_pct,
        b.memory_bytes,
        b.disk_read_bps + b.disk_write_bps,
        sortKey,
      );
      const c = compareValues(va, vb, sortDir);
      return c !== 0 ? c : a.pid - b.pid;
    });

    return sorted.map((p) => ({
      kind: "item",
      id: `flat-${p.pid}`,
      process: p,
      indented: false,
    }));
  }

  const rows: VirtualProcessRow[] = [];

  for (const { category, title } of CATEGORY_ORDER) {
    const inCategory = filtered.filter((p) => p.category === category);
    if (inCategory.length === 0) continue;

    // Group processes within category by lowercase executable name
    const groupsMap = new Map<string, ProcessItem[]>();
    for (const p of inCategory) {
      const key = `${category}:${p.name.toLowerCase()}`;
      const existing = groupsMap.get(key);
      if (existing) {
        existing.push(p);
      } else {
        groupsMap.set(key, [p]);
      }
    }

    const groupEntries = Array.from(groupsMap.entries()).map(([groupId, items]) => {
      const sortedChildren = [...items].sort((a, b) => {
        const c = b.cpu_pct - a.cpu_pct;
        return c !== 0 ? c : b.memory_bytes - a.memory_bytes;
      });
      const primary = sortedChildren[0] as ProcessItem;
      const cpuSum = Math.min(
        100,
        items.reduce((acc, it) => acc + it.cpu_pct, 0),
      );
      const memSum = items.reduce((acc, it) => acc + it.memory_bytes, 0);
      const diskSum = items.reduce((acc, it) => acc + it.disk_read_bps + it.disk_write_bps, 0);

      return {
        groupId,
        primary,
        children: sortedChildren,
        cpuSum,
        memSum,
        diskSum,
      };
    });

    groupEntries.sort((a, b) => {
      const va = getMetricForSort(a.primary.name, a.cpuSum, a.memSum, a.diskSum, sortKey);
      const vb = getMetricForSort(b.primary.name, b.cpuSum, b.memSum, b.diskSum, sortKey);
      const c = compareValues(va, vb, sortDir);
      return c !== 0 ? c : a.primary.pid - b.primary.pid;
    });

    const isSectionCollapsed = Boolean(collapsedSections[category]);
    rows.push({
      kind: "section",
      id: `sec-${category}`,
      category,
      title,
      count: inCategory.length,
    });

    if (isSectionCollapsed) continue;

    for (const entry of groupEntries) {
      if (entry.children.length === 1) {
        rows.push({
          kind: "item",
          id: `pid-${entry.primary.pid}`,
          process: entry.primary,
          indented: false,
        });
      } else {
        const expanded = Boolean(expandedGroups[entry.groupId]);
        rows.push({
          kind: "group",
          id: entry.groupId,
          name: entry.primary.name,
          category,
          count: entry.children.length,
          cpu_pct: entry.cpuSum,
          memory_bytes: entry.memSum,
          disk_bps: entry.diskSum,
          primary: entry.primary,
          children: entry.children,
          expanded,
        });

        if (expanded) {
          for (const child of entry.children) {
            rows.push({
              kind: "item",
              id: `pid-${child.pid}`,
              process: child,
              indented: true,
              groupKey: entry.groupId,
            });
          }
        }
      }
    }
  }

  return rows;
}
