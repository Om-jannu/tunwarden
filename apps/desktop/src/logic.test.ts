import { describe, expect, it, vi } from "vitest";
import { Notifier, announce, arrange, mergeLog, moveBefore, moveInOrder, reportText, byProfile, listOrder, sectionSummary, sections, detail, health, summary, uptime } from "./logic";
import { DAY, timeline, timelineSummary } from "./logic";
import { sampleTunnels } from "./mock";
import { parseLine } from "./components/TunnelSheet";
import type { TunnelView } from "./protocol";

const tunnels = sampleTunnels();
const find = (n: string) => tunnels.find((t) => t.name === n)!;

describe("health and summary", () => {
  it("is the worst state that matters", () => {
    expect(health(null)).toBe("idle");
    expect(health([find("grafana")])).toBe("idle");
    expect(health([find("staging-db")])).toBe("good");
    expect(health([find("staging-db"), find("staging-redis")])).toBe("busy");
    expect(health(tunnels)).toBe("bad");
    expect(summary(tunnels)).toBe("2 running, 1 connecting, 1 failed");
    expect(summary([find("grafana")])).toBe("Nothing running");
  });
});

describe("byProfile", () => {
  it("keeps config order and puts tunnels without a profile last", () => {
    const g = byProfile(tunnels);
    expect(g.map((x) => x.profile)).toEqual(["staging", "prod", null]);
    expect(g[1]!.production).toBe(true);
    expect(g[2]!.tunnels.map((t) => t.name)).toEqual(["bastion-socks", "grafana"]);
  });
  it("filters by name, address, group and profile", () => {
    expect(byProfile(tunnels, "5433").flatMap((g) => g.tunnels.map((t) => t.name))).toEqual(["staging-db"]);
    expect(byProfile(tunnels, "daily").flatMap((g) => g.tunnels).length).toBe(2);
    expect(byProfile(tunnels, "PROD").flatMap((g) => g.tunnels).length).toBe(2);
  });
});

describe("detail and uptime", () => {
  it("says why a tunnel failed and what is pending", () => {
    expect(detail(find("prod-api"))).toBe("auth expired: the google login has expired; run `tunwarden login google`");
    expect(detail(find("bastion-socks"))).toBe("config changed; restart to apply");
    expect(detail(find("grafana"))).toBe("");
  });
  it("reads like 2h 13m", () => {
    const now = Date.parse("2026-11-27T12:00:00Z");
    expect(uptime("2026-11-27T09:47:00Z", now)).toBe("2h 13m");
    expect(uptime("2026-11-27T11:59:15Z", now)).toBe("45s");
    expect(uptime("2026-11-25T11:00:00Z", now)).toBe("2d 1h");
    expect(uptime("not a time", now)).toBe("");
  });
  it("splits stored log lines", () => {
    const p = parseLine("2026-11-27T12:00:01.000Z err Listening on port [5433].");
    expect(p.source).toBe("err");
    expect(p.text).toBe("Listening on port [5433].");
  });
});

describe("Notifier", () => {
  const failed = (name: string): TunnelView => ({ ...find("prod-api"), name });

  it("combines failures with the same reason into one notice", () => {
    vi.useFakeTimers();
    const sent: { title: string; body: string }[] = [];
    const n = new Notifier((x) => sent.push(x), 2000, 300_000, () => Date.now());
    n.observe("running", failed("a"));
    n.observe("running", failed("b"));
    n.observe("running", failed("c"));
    expect(sent).toEqual([]);
    vi.advanceTimersByTime(2000);
    expect(sent).toHaveLength(1);
    expect(sent[0]!.title).toBe("3 tunnels failed");
    expect(sent[0]!.body).toContain("a, b, c: the google login has expired");
    vi.useRealTimers();
  });

  it("stays quiet for 5 minutes per tunnel and event", () => {
    let t = 0;
    const sent: string[] = [];
    const n = new Notifier((x) => sent.push(x.title), 0, 300_000, () => t);
    n.observe("running", failed("a"));
    n.flush();
    t = 60_000;
    n.observe("running", failed("a"));
    n.flush();
    expect(sent).toEqual(["a failed"]);
    t = 301_000;
    n.observe("running", failed("a"));
    n.flush();
    expect(sent).toEqual(["a failed", "a failed"]);
  });

  it("ignores changes that are not news", () => {
    const sent: string[] = [];
    const n = new Notifier((x) => sent.push(x.title), 0);
    n.observe(undefined, failed("first-sight"));
    n.observe("stopped", { ...find("staging-db"), state: "starting" });
    n.flush();
    expect(sent).toEqual([]);
  });
});

describe("timeline", () => {
  const now = Date.parse("2026-11-28T12:00:00Z");
  const at = (h: number) => new Date(now - h * 3600_000).toISOString();
  const ev = (h: number, tunnel: string, from: string, to: string) => ({ time: at(h), tunnel, from, to }) as never;

  it("is the current state for a day with no changes", () => {
    expect(timeline([], "db", "running", now, true)).toEqual([{ state: "running", start: now - DAY, end: now }]);
  });

  it("follows each change and joins equal neighbours", () => {
    const events = [ev(30, "db", "stopped", "running"), ev(5, "db", "running", "failed"), ev(4, "api", "stopped", "running"), ev(2, "db", "failed", "starting"), ev(1.9, "db", "starting", "running")];
    const segs = timeline(events, "db", "running", now, true);
    expect(segs.map((s) => s.state)).toEqual(["running", "failed", "starting", "running"]);
    expect(segs[0]!.start).toBe(now - DAY);
    expect(segs[1]!.end - segs[1]!.start).toBe(3 * 3600_000);
    expect(timelineSummary(segs)).toBe("running 20h 54m, failed 3h, connecting 6m");
  });

  it("marks the time before a cut-off log as no record", () => {
    const events = [ev(6, "api", "stopped", "running"), ev(3, "db", "running", "stopped")];
    const segs = timeline(events, "db", "stopped", now, false);
    expect(segs.map((s) => s.state)).toEqual(["unknown", "running", "stopped"]);
    expect(segs[0]!.end).toBe(Date.parse(at(6)));
  });
});

describe("sections", () => {
  it("groups by profile like byProfile, and flat gives one unnamed block", () => {
    expect(sections(tunnels, "profile").map((s) => s.label)).toEqual(byProfile(tunnels).map((g) => g.profile));
    const flat = sections(tunnels, "none");
    expect(flat).toHaveLength(1);
    expect(flat[0]?.label).toBeNull();
    expect(flat[0]?.tunnels).toHaveLength(tunnels.length);
    expect(sections([], "none")).toEqual([]);
  });

  it("lists a tunnel under every group it is in, and the rest last", () => {
    const s = sections(tunnels, "group");
    const daily = s.find((x) => x.label === "daily")!;
    expect(daily.tunnels.length).toBe(2);
    const named = s.filter((x) => x.label !== null);
    const total = named.reduce((n, x) => n + x.tunnels.length, 0);
    expect(total).toBe(tunnels.reduce((n, t) => n + t.groups.length, 0));
    if (s.some((x) => x.label === null)) expect(s[s.length - 1]?.label).toBeNull();
  });

  it("filters, orders without repeats, and summarises", () => {
    expect(sections(tunnels, "group", "no-such-thing")).toEqual([]);
    const order = listOrder(sections(tunnels, "group")).map((t) => t.name);
    expect(new Set(order).size).toBe(order.length);
    expect(sectionSummary([find("staging-db"), find("grafana")])).toBe("1/2 running");
  });
});

describe("arrange", () => {
  const flat = sections(tunnels, "none");
  const names = (secs: ReturnType<typeof arrange>) => secs[0]!.tunnels.map((t) => t.name);

  it("keeps config order, and sorts by name", () => {
    expect(names(arrange(flat, "config", []))).toEqual(tunnels.map((t) => t.name));
    expect(names(arrange(flat, "name", []))).toEqual(tunnels.map((t) => t.name).sort((a, b) => a.localeCompare(b)));
  });

  it("puts failed first for status, newest first for recent", () => {
    const first = names(arrange(flat, "status", []))[0]!;
    expect(find(first).state).toBe("failed");
    const last = tunnels[tunnels.length - 1]!.name;
    expect(names(arrange(flat, "recent", [], { [last]: 5 }))[0]).toBe(last);
  });

  it("floats pinned tunnels in every mode without changing the input", () => {
    const pick = tunnels[tunnels.length - 1]!.name;
    for (const mode of ["config", "name", "status", "recent"] as const) {
      expect(names(arrange(flat, mode, [pick]))[0]).toBe(pick);
    }
    expect(flat[0]!.tunnels.map((t) => t.name)).toEqual(tunnels.map((t) => t.name));
  });
});

describe("manual order", () => {
  const all = ["a", "b", "c", "d"];
  it("orders by the saved list, with unknown names after it", () => {
    const flat = sections(tunnels, "none");
    const names = tunnels.map((t) => t.name);
    const order = [...names].reverse().slice(0, 2);
    const got = arrange(flat, "manual", [], {}, order)[0]!.tunnels.map((t) => t.name);
    expect(got.slice(0, 2)).toEqual(order);
    expect(got.slice(2)).toEqual(names.filter((n) => !order.includes(n)));
  });

  it("moves a tunnel one place within its block only", () => {
    expect(moveInOrder([], all, all, "c", -1)).toEqual(["a", "c", "b", "d"]);
    expect(moveInOrder(["a", "b", "c", "d"], all, all, "a", 1)).toEqual(["b", "a", "c", "d"]);
    // Within a block {a, c}: c moves above a, b and d keep their slots.
    expect(moveInOrder(["a", "b", "c", "d"], all, ["a", "c"], "c", -1)).toEqual(["c", "b", "a", "d"]);
    // At an edge nothing changes; new tunnels are appended.
    expect(moveInOrder(["b"], all, all, "a", -1)).toEqual(["b", "a", "c", "d"]);
  });
});

describe("reportText", () => {
  it("writes one line per row", () => {
    const text = reportText([{ section: "Tools", mark: "ok", item: "ssh", detail: "found" }], "0.1.0");
    expect(text).toBe("Tunwarden 0.1.0 doctor\nok      [Tools] ssh: found");
  });
});

describe("moveBefore", () => {
  const all = ["a", "b", "c", "d"];
  it("drops a tunnel just before another in its block", () => {
    expect(moveBefore([], all, all, "d", "b")).toEqual(["a", "d", "b", "c"]);
    expect(moveBefore([], all, all, "a", "d")).toEqual(["b", "c", "a", "d"]);
    // Within a block {a, c, d}, b keeps its slot.
    expect(moveBefore(all, all, ["a", "c", "d"], "d", "a")).toEqual(["d", "b", "a", "c"]);
  });
  it("ignores a drop on itself or from another block", () => {
    expect(moveBefore(all, all, all, "b", "b")).toEqual(all);
    expect(moveBefore(all, all, ["a", "b"], "d", "a")).toEqual(all);
  });
});

describe("announce", () => {
  const copy = (state: TunnelView["state"], name = "staging-db") => tunnels.map((t) => (t.name === name ? { ...t, state } : t));
  it("says what changed, and nothing on the first load or when nothing changed", () => {
    expect(announce(null, tunnels)).toBe("");
    expect(announce(tunnels, tunnels)).toBe("");
    expect(announce(tunnels, copy("failed"))).toBe("staging-db failed.");
  });
  it("keeps long lists short", () => {
    const all = tunnels.map((t) => ({ ...t, state: "stopped" as const }));
    const out = announce(tunnels.map((t) => ({ ...t, state: "running" as const })), all, 2);
    expect(out).toBe(`${tunnels[0]!.name} stopped. ${tunnels[1]!.name} stopped. ${tunnels.length - 2} more changed.`);
  });
});

describe("mergeLog", () => {
  const line = (sec: number, text = "x") => `2025-01-31T09:00:${String(sec).padStart(2, "0")}.000Z out ${text}`;
  it("appends new lines and drops ones already in the tail or older than it", () => {
    const tail = [line(1), line(2), line(3)];
    expect(mergeLog(tail, [line(2), line(3), line(4)], 100)).toEqual([...tail, line(4)]);
    expect(mergeLog(tail, [line(0), line(3, "y")], 100)).toEqual([...tail, line(3, "y")]);
    expect(mergeLog(tail, [line(4), line(4)], 100)).toEqual([...tail, line(4)]);
  });
  it("keeps only the last lines, and returns the same list when nothing is new", () => {
    expect(mergeLog([line(1), line(2)], [line(3)], 2)).toEqual([line(2), line(3)]);
    const tail = [line(1)];
    expect(mergeLog(tail, [], 5)).toBe(tail);
    expect(mergeLog(tail, [line(1)], 5)).toBe(tail);
    expect(mergeLog([], [line(1)], 5)).toEqual([line(1)]);
  });
});
