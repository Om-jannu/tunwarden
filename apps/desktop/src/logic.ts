// Pure rules the screens use: grouping, health, notifications (FR-31,
// FR-33, FR-35). Kept free of React so they are easy to test.
import type { ActivityEvent, State, TunnelView } from "./protocol";

export type Health = "idle" | "good" | "busy" | "bad";

const BUSY: State[] = ["starting", "reconnecting", "unhealthy"];

export function health(tunnels: TunnelView[] | null): Health {
  if (!tunnels) return "idle";
  if (tunnels.some((t) => t.state === "failed")) return "bad";
  if (tunnels.some((t) => BUSY.includes(t.state))) return "busy";
  if (tunnels.some((t) => t.state === "running")) return "good";
  return "idle";
}

/** "3 running, 1 failed", or "Nothing running". */
export function summary(tunnels: TunnelView[]): string {
  const n = (states: State[]) => tunnels.filter((t) => states.includes(t.state)).length;
  const parts = [
    [n(["running"]), "running"],
    [n(BUSY), "connecting"],
    [n(["failed"]), "failed"],
  ] as const;
  const text = parts.filter(([c]) => c > 0).map(([c, w]) => `${c} ${w}`);
  return text.length ? text.join(", ") : "Nothing running";
}

export type ProfileGroup = { profile: string | null; production: boolean; tunnels: TunnelView[] };

/** Tunnels grouped by profile, in config order; "No profile" last (FR-33). */
export function byProfile(tunnels: TunnelView[], filter = ""): ProfileGroup[] {
  const q = filter.trim().toLowerCase();
  const shown = q
    ? tunnels.filter((t) =>
        [t.name, t.profile ?? "", ...t.local, ...t.groups].some((s) => s.toLowerCase().includes(q)),
      )
    : tunnels;
  const groups: ProfileGroup[] = [];
  for (const t of shown) {
    let g = groups.find((x) => x.profile === t.profile);
    if (!g) {
      g = { profile: t.profile, production: t.production, tunnels: [] };
      groups.push(g);
    }
    g.tunnels.push(t);
  }
  return groups.sort((a, b) => Number(a.profile === null) - Number(b.profile === null));
}

export type GroupMode = "profile" | "group" | "none";

/** One block of the tunnel list. `label` is null for the unnamed block (no profile, no group, or flat). */
export type Section = {
  key: string;
  mode: GroupMode;
  label: string | null;
  production: boolean;
  tunnels: TunnelView[];
};

function matches(t: TunnelView, q: string): boolean {
  return [t.name, t.profile ?? "", ...t.local, ...t.groups].some((s) => s.toLowerCase().includes(q));
}

/**
 * The list's blocks for a grouping mode, in config order, with the unnamed block
 * last. In "group" mode a tunnel in several groups appears under each of them.
 */
export function sections(tunnels: TunnelView[], mode: GroupMode, filter = ""): Section[] {
  const q = filter.trim().toLowerCase();
  const shown = q ? tunnels.filter((t) => matches(t, q)) : tunnels;
  if (mode === "none") {
    return shown.length ? [{ key: "all", mode, label: null, production: false, tunnels: shown }] : [];
  }
  if (mode === "profile") {
    return byProfile(shown).map((g) => ({
      key: `profile:${g.profile ?? ""}`,
      mode,
      label: g.profile,
      production: g.production,
      tunnels: g.tunnels,
    }));
  }
  const out: Section[] = [];
  const rest: TunnelView[] = [];
  for (const t of shown) {
    if (t.groups.length === 0) rest.push(t);
    for (const name of t.groups) {
      let s = out.find((x) => x.label === name);
      if (!s) {
        s = { key: `group:${name}`, mode, label: name, production: false, tunnels: [] };
        out.push(s);
      }
      s.tunnels.push(t);
      s.production ||= t.production;
    }
  }
  if (rest.length) out.push({ key: "group:", mode, label: null, production: false, tunnels: rest });
  return out;
}

/** "3/4 running" for a block, with the problem count when there is one. */
export function sectionSummary(tunnels: TunnelView[]): string {
  const running = tunnels.filter((t) => t.state === "running").length;
  const failed = tunnels.filter((t) => t.state === "failed").length;
  return `${running}/${tunnels.length} running${failed ? `, ${failed} failed` : ""}`;
}

export type SortMode = "config" | "name" | "status" | "recent" | "manual";

const RANK: Record<State, number> = { failed: 0, unhealthy: 1, reconnecting: 2, starting: 3, running: 4, stopped: 5 };

/**
 * Sorts the tunnels inside each block. Pinned tunnels come first in every mode;
 * ties keep config order (the sort is stable).
 */
export function arrange(
  secs: Section[],
  sort: SortMode,
  pinned: string[],
  lastStarted: Record<string, number> = {},
  order: string[] = [],
): Section[] {
  const pin = new Set(pinned);
  const cmp = (a: TunnelView, b: TunnelView): number => {
    const p = Number(pin.has(b.name)) - Number(pin.has(a.name));
    if (p !== 0) return p;
    if (sort === "name") return a.name.localeCompare(b.name);
    if (sort === "status") return RANK[a.state] - RANK[b.state];
    if (sort === "recent") return (lastStarted[b.name] ?? 0) - (lastStarted[a.name] ?? 0);
    if (sort === "manual") {
      const at = (n: string) => (order.includes(n) ? order.indexOf(n) : Number.MAX_SAFE_INTEGER);
      return at(a.name) - at(b.name);
    }
    return 0;
  };
  return secs.map((s) => ({ ...s, tunnels: [...s.tunnels].sort(cmp) }));
}

/**
 * The saved manual order after moving `name` one place up (-1) or down (1)
 * among `section`, the names shown in its block. `all` is every tunnel in config
 * order; names missing from `order` (new tunnels) follow the known ones. Only
 * the block's own slots change, so other blocks keep their places.
 */
export function moveInOrder(order: string[], all: string[], section: string[], name: string, dir: -1 | 1): string[] {
  const full = [...order.filter((n) => all.includes(n)), ...all.filter((n) => !order.includes(n))];
  const i = section.indexOf(name);
  const j = i + dir;
  if (i < 0 || j < 0 || j >= section.length) return full;
  const next = [...section];
  [next[i], next[j]] = [next[j]!, next[i]!];
  const slots = section.map((n) => full.indexOf(n)).sort((a, b) => a - b);
  slots.forEach((slot, k) => (full[slot] = next[k]!));
  return full;
}

/**
 * The saved manual order after dropping `name` just before `target`, both in
 * `section`. Like `moveInOrder`, only the block's own slots change.
 */
export function moveBefore(order: string[], all: string[], section: string[], name: string, target: string): string[] {
  const full = [...order.filter((n) => all.includes(n)), ...all.filter((n) => !order.includes(n))];
  if (name === target || !section.includes(name) || !section.includes(target)) return full;
  const next = section.filter((n) => n !== name);
  next.splice(next.indexOf(target), 0, name);
  const slots = section.map((n) => full.indexOf(n)).sort((a, b) => a - b);
  slots.forEach((slot, k) => (full[slot] = next[k]!));
  return full;
}

/** The doctor report as plain text, for a bug report. */
export function reportText(rows: { section: string; mark: string; item: string; detail: string }[], version: string | null): string {
  const head = `Tunwarden${version ? ` ${version}` : ""} doctor`;
  return [head, ...rows.map((r) => `${r.mark.padEnd(7)} [${r.section}] ${r.item}: ${r.detail}`.trimEnd())].join("\n");
}

/** Tunnels in list order with repeats removed, for keyboard movement. */
export function listOrder(secs: Section[]): TunnelView[] {
  const seen = new Set<string>();
  return secs.flatMap((s) => s.tunnels).filter((t) => !seen.has(t.name) && !!seen.add(t.name));
}

/** Whether a tunnel is doing something, so the main action is Stop. */
export function isActive(t: TunnelView): boolean {
  return t.state !== "stopped" && t.state !== "failed";
}

/** What the row says after its state: the reason, a pending restart, a note. */
export function detail(t: TunnelView): string {
  const parts: string[] = [];
  if (t.state === "failed" && t.reason) parts.push(t.last_error ? `${t.reason}: ${t.last_error}` : t.reason);
  else if (BUSY.includes(t.state) && t.last_error) parts.push(t.last_error);
  if (t.pending_restart) parts.push("config changed; restart to apply");
  if (t.note) parts.push(t.note);
  return parts.join("; ");
}

/**
 * A sentence for a screen reader about the tunnels whose state changed between
 * two lists, such as "staging-db failed. prod-api running." Empty when nothing
 * changed or there is no earlier list (the first load is not news).
 */
export function announce(before: TunnelView[] | null, after: TunnelView[] | null, max = 3): string {
  if (!before || !after) return "";
  const was = new Map(before.map((t) => [t.name, t.state]));
  const changed = after.filter((t) => was.has(t.name) && was.get(t.name) !== t.state);
  const shown = changed.slice(0, max).map((t) => `${t.name} ${t.state}.`);
  if (changed.length > max) shown.push(`${changed.length - max} more changed.`);
  return shown.join(" ");
}

/**
 * `extra` log lines added to the end of `tail`, keeping the last `limit`. A line
 * is dropped if `tail` (or an earlier extra line) already has it, or if it is
 * older than the newest line of `tail`: a stream and a tail read overlap.
 * Stored lines start with a fixed-width UTC time, so text order is time order.
 */
export function mergeLog(tail: string[], extra: string[], limit: number): string[] {
  if (extra.length === 0) return tail;
  const seen = new Set(tail);
  const newest = tail.length ? tail[tail.length - 1]!.slice(0, 24) : "";
  const fresh = extra.filter((l) => {
    if (seen.has(l) || l.slice(0, 24) < newest) return false;
    seen.add(l);
    return true;
  });
  return fresh.length ? [...tail, ...fresh].slice(-limit) : tail;
}

/** Uptime like "2h 13m", "45s". */
export function uptime(since: string, now = Date.now()): string {
  const start = Date.parse(since);
  if (Number.isNaN(start)) return "";
  let s = Math.max(0, Math.floor((now - start) / 1000));
  const d = Math.floor(s / 86400);
  s -= d * 86400;
  const h = Math.floor(s / 3600);
  s -= h * 3600;
  const m = Math.floor(s / 60);
  s -= m * 60;
  if (d) return `${d}d ${h}h`;
  if (h) return `${h}h ${m}m`;
  if (m) return `${m}m ${s}s`;
  return `${s}s`;
}

// --- Notifications (FR-35) ---------------------------------------------------

export type Notice = { title: string; body: string };

type Event = { tunnel: string; kind: NoticeKind; reason: string };
type NoticeKind = "down" | "reconnecting" | "failed" | "recovered";

/** Which change of state is worth a notification. */
export function noticeKind(before: State | undefined, after: TunnelView): NoticeKind | null {
  if (before === undefined || before === after.state) return null;
  if (after.state === "failed") return "failed";
  if (after.state === "reconnecting" && before === "running") return "down";
  if (after.state === "running" && (before === "reconnecting" || before === "failed")) return "recovered";
  return null;
}

/**
 * Collects changes for a short window, then emits one notice per reason, so a
 * login expiry that fails five tunnels is one notification. The same tunnel
 * and kind is notified at most once per `quiet` milliseconds.
 */
export class Notifier {
  private pending: Event[] = [];
  private timer: ReturnType<typeof setTimeout> | null = null;
  private last = new Map<string, number>();

  constructor(
    private send: (n: Notice) => void,
    private windowMs = 2000,
    private quietMs = 5 * 60 * 1000,
    private now = () => Date.now(),
  ) {}

  observe(before: State | undefined, after: TunnelView) {
    const kind = noticeKind(before, after);
    if (!kind) return;
    const key = `${after.name}:${kind}`;
    const t = this.now();
    if ((this.last.get(key) ?? -Infinity) > t - this.quietMs) return;
    this.last.set(key, t);
    this.pending.push({ tunnel: after.name, kind, reason: after.last_error ?? after.reason ?? "" });
    this.timer ??= setTimeout(() => this.flush(), this.windowMs);
  }

  flush() {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    const groups = new Map<string, Event[]>();
    for (const e of this.pending) {
      const k = `${e.kind}|${e.reason}`;
      groups.set(k, [...(groups.get(k) ?? []), e]);
    }
    this.pending = [];
    for (const events of groups.values()) this.send(describe(events));
  }
}

function describe(events: Event[]): Notice {
  const first = events[0]!;
  const names = events.map((e) => e.tunnel);
  const who = names.length === 1 ? names[0]! : `${names.length} tunnels`;
  const list = names.length > 1 ? `${names.join(", ")}: ` : "";
  switch (first.kind) {
    case "failed":
      return { title: `${who} failed`, body: `${list}${first.reason || "see the log for details"}` };
    case "down":
      return { title: `${who} dropped`, body: `${list}reconnecting` };
    case "recovered":
      return { title: `${who} running again`, body: names.length > 1 ? names.join(", ") : "" };
    case "reconnecting":
      return { title: `${who} reconnecting`, body: list };
  }
}

/** A stretch of a tunnel's state; "unknown" where the activity log has no record. */
export type Segment = { state: State | "unknown"; start: number; end: number };

export const DAY = 24 * 60 * 60 * 1000;

/**
 * A tunnel's states over the `span` before `now`, from the activity log.
 * `events` are all tunnels' events, oldest first. When the log may have been
 * cut off (`complete` false), the time before its oldest event is unknown.
 */
export function timeline(events: ActivityEvent[], name: string, current: State, now: number, complete: boolean, span = DAY): Segment[] {
  const windowStart = now - span;
  const oldest = events.length ? Date.parse(events[0]!.time) : now;
  const start = complete ? windowStart : Math.max(windowStart, Math.min(oldest, now));
  const mine = events.filter((e) => e.tunnel === name).map((e) => ({ ...e, at: Date.parse(e.time) }));
  const before = mine.filter((e) => e.at <= start).at(-1);
  const after = mine.filter((e) => e.at > start && e.at <= now);
  let state: State = before?.to ?? after[0]?.from ?? current;
  const out: Segment[] = [];
  if (start > windowStart) out.push({ state: "unknown", start: windowStart, end: start });
  let cursor = start;
  for (const e of after) {
    if (e.at > cursor) out.push({ state, start: cursor, end: e.at });
    cursor = Math.max(cursor, e.at);
    state = e.to;
  }
  if (now > cursor) out.push({ state, start: cursor, end: now });
  // Join neighbours in the same state.
  return out.reduce<Segment[]>((acc, seg) => {
    const last = acc.at(-1);
    if (last && last.state === seg.state && last.end === seg.start) last.end = seg.end;
    else acc.push({ ...seg });
    return acc;
  }, []);
}

/** "running 22h 10m, failed 1h 2m, stopped 48m": how long in each state. */
export function timelineSummary(segments: Segment[]): string {
  const total = new Map<string, number>();
  for (const s of segments) {
    const k = s.state === "starting" || s.state === "reconnecting" || s.state === "unhealthy" ? "connecting" : s.state === "unknown" ? "no record" : s.state;
    total.set(k, (total.get(k) ?? 0) + (s.end - s.start));
  }
  return [...total.entries()]
    .filter(([, ms]) => ms >= 60_000)
    .sort((a, b) => b[1] - a[1])
    .map(([k, ms]) => `${k} ${span(ms)}`)
    .join(", ");
}

function span(ms: number): string {
  const m = Math.round(ms / 60_000);
  const h = Math.floor(m / 60);
  return h ? (m % 60 ? `${h}h ${m % 60}m` : `${h}h`) : `${m}m`;
}
