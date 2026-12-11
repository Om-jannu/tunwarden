// Per-machine view preferences (grouping, collapsed blocks). They live in the
// web view's local storage, not in the config file, so reordering or collapsing
// never touches the TOML. A failed read or write only loses the preference.
import type { GroupMode, SortMode } from "./logic";

const KEY = "tunwarden.prefs.v1";

export type Prefs = {
  groupBy: GroupMode;
  /** Keys of collapsed blocks (see `Section.key`). */
  collapsed: string[];
  sort: SortMode;
  /** The manual order (names), used by the "manual" sort. */
  order: string[];
  /** Tunnels kept at the top of their block, whatever the sort. */
  pinned: string[];
  /** When each tunnel was last seen starting (ms), for the "recent" sort. */
  lastStarted: Record<string, number>;
};

const DEFAULTS: Prefs = { groupBy: "profile", collapsed: [], sort: "config", order: [], pinned: [], lastStarted: {} };

const strings = (v: unknown): string[] => (Array.isArray(v) ? v.filter((k): k is string => typeof k === "string") : []);

export function loadPrefs(): Prefs {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (raw && typeof raw === "object") {
      const r = raw as Partial<Prefs>;
      return {
        groupBy: r.groupBy === "group" || r.groupBy === "none" ? r.groupBy : "profile",
        collapsed: strings(r.collapsed),
        sort: r.sort === "name" || r.sort === "status" || r.sort === "recent" || r.sort === "manual" ? r.sort : "config",
        order: strings(r.order),
        pinned: strings(r.pinned),
        lastStarted:
          r.lastStarted && typeof r.lastStarted === "object"
            ? Object.fromEntries(Object.entries(r.lastStarted).filter(([, v]) => typeof v === "number"))
            : {},
      };
    }
  } catch {
    // Fall through to the defaults.
  }
  return DEFAULTS;
}

export function savePrefs(p: Prefs) {
  try {
    localStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    // Storage may be unavailable; the choice then lasts for this session only.
  }
}
