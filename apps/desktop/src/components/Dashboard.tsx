import { useEffect, useState } from "react";
import { wardenLantern } from "@/art/pixels";
import { LAMP, Pixels } from "@/components/Pixels";
import { ArrowDownIcon, ArrowUpIcon, PinIcon, ChevronDownIcon, ChevronRightIcon, CopyIcon, FileCodeIcon, LogInIcon, PlayIcon, PlusIcon, RotateCwIcon, SearchIcon, SquareIcon, TerminalIcon, UploadIcon } from "lucide-react";
import { cn } from "@/lib/utils";
import { Alert, AlertAction, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle } from "@/components/ui/empty";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectGroup, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Spinner } from "@/components/ui/spinner";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { toast } from "@/components/ui/toast";
import { api, selector } from "@/api";
import { arrange, detail, isActive, listOrder, moveBefore, moveInOrder, sectionSummary, sections, uptime, type GroupMode, type Section, type SortMode } from "@/logic";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import type { State, TunnelView } from "@/protocol";
import { one, useStore } from "@/store";
import { PageHeader } from "./Shell";
import { StateStrip } from "./StateStrip";
import { TunnelPane } from "./TunnelSheet";

/** The tunnel being dragged, shared by rows and group headers. */
let dragging: string | null = null;

const SORTS: { label: string; value: SortMode }[] = [
  { label: "Config order", value: "config" },
  { label: "Recently started", value: "recent" },
  { label: "Problems first", value: "status" },
  { label: "Name", value: "name" },
  { label: "Manual", value: "manual" },
];

const STATE_TEXT: Record<State, string> = {
  running: "text-running",
  starting: "text-busy",
  reconnecting: "text-busy",
  unhealthy: "text-busy",
  failed: "text-failed",
  stopped: "text-stopped",
};

export function StateLabel({ state }: { state: State }) {
  const moving = state === "starting" || state === "reconnecting";
  return (
    <span className={cn("inline-flex items-center gap-1.5 font-medium transition-colors duration-300 ease-out", STATE_TEXT[state])}>
      <span className={cn("size-1.5 rounded-full bg-current", moving && "motion-safe:animate-pulse")} />
      {state}
    </span>
  );
}

export async function copy(text: string, what = text) {
  await (await api()).copy(text);
  toast.add({ title: `Copied ${what}`, timeout: 1500 });
}

/** A local address you can copy, in monospace because you paste it elsewhere. */
export function Address({ value }: { value: string }) {
  return (
    <button
      type="button"
      onClick={(e) => {
        e.stopPropagation();
        void copy(value);
      }}
      className="group inline-flex items-center gap-1 rounded-sm font-mono text-[12px] text-foreground hover:text-primary focus-visible:outline-2"
      title={`Copy ${value}`}
    >
      {value}
      <CopyIcon className="size-3 opacity-0 group-hover:opacity-60 group-focus-visible:opacity-60" />
    </button>
  );
}

function Toolbar({ filter, setFilter }: { filter: string; setFilter: (s: string) => void }) {
  const groupBy = useStore((s) => s.prefs.groupBy);
  const sort = useStore((s) => s.prefs.sort);
  const setPrefs = useStore((s) => s.setPrefs);
  const edit = useStore((s) => s.edit);
  return (
    <PageHeader title="Tunnels">
      <span className="relative">
        <SearchIcon className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-muted-foreground" />
        <Input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Filter" aria-label="Filter tunnels" className="h-7 w-44 pl-7" />
      </span>
      <ToggleGroup
        value={[groupBy]}
        onValueChange={(v) => v[0] && setPrefs({ groupBy: v[0] as GroupMode })}
        variant="outline"
        size="sm"
        aria-label="Group tunnels by"
      >
        <ToggleGroupItem value="profile">Profile</ToggleGroupItem>
        <ToggleGroupItem value="group">Group</ToggleGroupItem>
        <ToggleGroupItem value="none">Flat</ToggleGroupItem>
      </ToggleGroup>
      <Select items={SORTS} value={sort} onValueChange={(v) => v && setPrefs({ sort: v as SortMode })}>
        <SelectTrigger size="sm" className="w-40" aria-label="Sort tunnels">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectGroup>
            {SORTS.map((o) => (
              <SelectItem key={o.value} value={o.value}>
                {o.label}
              </SelectItem>
            ))}
          </SelectGroup>
        </SelectContent>
      </Select>
      <Button variant="ghost" size="sm" onClick={() => useStore.setState({ phase: "first-run" })}>
        <UploadIcon data-icon="inline-start" />
        Import
      </Button>
      <Button variant="ghost" size="sm" onClick={() => void api().then((a) => a.openConfig())}>
        <FileCodeIcon data-icon="inline-start" />
        Edit config
      </Button>
      <Button size="sm" onClick={() => edit({ table: "tunnels", name: null })}>
        <PlusIcon data-icon="inline-start" />
        Add tunnel
      </Button>
    </PageHeader>
  );
}

export function Banners({ logins = true }: { logins?: boolean }) {
  const failure = useStore((s) => s.failure);
  const configErrors = useStore((s) => s.configErrors);
  const expired = useStore((s) => s.expired);
  const restartDaemon = useStore((s) => s.restartDaemon);
  return (
    <>
      {failure && (
        <Alert variant="destructive" className="mx-5 mt-1 mb-2 w-auto motion-safe:animate-in motion-safe:fade-in-0 motion-safe:duration-200">
          <AlertTitle>
            {failure.kind === "protocol_mismatch"
              ? "The running daemon is a different version"
              : failure.kind === "start_failed"
                ? "The daemon could not start"
                : "Not connected to the daemon"}
          </AlertTitle>
          <AlertDescription>
            <span className="whitespace-pre-wrap">{failure.message}</span>
            {failure.hint ? ` ${failure.hint}.` : failure.kind === "protocol_mismatch" ? "" : " Retrying every 2 seconds."}
          </AlertDescription>
          {failure.kind === "protocol_mismatch" && (
            <AlertAction>
              <Button size="sm" onClick={() => void restartDaemon()}>
                Restart daemon
              </Button>
            </AlertAction>
          )}
        </Alert>
      )}
      {configErrors.length > 0 && (
        <Alert className="mx-5 mt-1 mb-2 w-auto motion-safe:animate-in motion-safe:fade-in-0 motion-safe:duration-200">
          <AlertTitle>The config file has problems; the last valid version is in use</AlertTitle>
          <AlertDescription>
            <ul className="font-mono text-[12px]">
              {configErrors.map((e) => (
                <li key={e}>{e}</li>
              ))}
            </ul>
          </AlertDescription>
          <AlertAction>
            <Button size="sm" variant="outline" onClick={() => void api().then((a) => a.openConfig())}>
              Edit config
            </Button>
          </AlertAction>
        </Alert>
      )}
      {logins &&
        expired.map((l) => (
        <section
          key={l.name}
          aria-label={`The ${l.name} login has expired`}
          className="mx-5 mt-1 mb-2 flex items-center gap-4 rounded-lg border bg-card px-4 py-3 motion-safe:animate-in motion-safe:fade-in-0 motion-safe:slide-in-from-top-1 motion-safe:duration-200"
        >
          <Pixels art={wardenLantern} scale={2} lamp={LAMP.bad} className="shrink-0" />
          <div className="flex min-w-0 flex-col gap-0.5">
            <p className="font-semibold">The {l.name} login has expired</p>
            <p className="text-muted-foreground">
              {l.profiles.length ? `Tunnels in ${l.profiles.join(", ")}` : "Its tunnels"} stopped. They start again on their own after you log in.
            </p>
          </div>
          <span className="ml-auto flex shrink-0 gap-1.5">
            <Button size="sm" variant="outline" onClick={() => void api().then((a) => a.loginInTerminal(l.name))}>
              <TerminalIcon data-icon="inline-start" />
              In Terminal
            </Button>
            <Button size="sm" onClick={() => useStore.setState({ loggingIn: l.name })}>
              <LogInIcon data-icon="inline-start" />
              Log in
            </Button>
          </span>
        </section>
      ))}
    </>
  );
}

type RowDrag = { reorder: ((dragged: string) => void) | null };

function Row({ t, now, compact, move, drag }: { t: TunnelView; now: number; compact: boolean; move?: { up: (() => void) | null; down: (() => void) | null }; drag?: RowDrag }) {
  const [over, setOver] = useState(false);
  const act = useStore((s) => s.act);
  const busy = useStore((s) => s.busy[t.name] ?? false);
  const setOpen = useStore((s) => s.setOpen);
  const selected = useStore((s) => s.open === t.name);
  const pinned = useStore((s) => s.prefs.pinned.includes(t.name));
  const togglePin = () => {
    const { prefs, setPrefs } = useStore.getState();
    setPrefs({ pinned: prefs.pinned.includes(t.name) ? prefs.pinned.filter((n) => n !== t.name) : [...prefs.pinned, t.name] });
  };
  const active = isActive(t);
  const text = detail(t);
  return (
    <TableRow
      onClick={() => setOpen(selected ? null : t.name)}
      aria-selected={selected}
      data-state={selected ? "selected" : undefined}
      draggable={drag ? true : undefined}
      onDragStart={
        drag
          ? (e) => {
              dragging = t.name;
              e.dataTransfer.setData("text/plain", t.name);
              e.dataTransfer.effectAllowed = "move";
            }
          : undefined
      }
      onDragEnd={drag ? () => ((dragging = null), setOver(false)) : undefined}
      onDragOver={
        drag?.reorder
          ? (e) => {
              if (dragging && dragging !== t.name) {
                e.preventDefault();
                setOver(true);
              }
            }
          : undefined
      }
      onDragLeave={drag?.reorder ? () => setOver(false) : undefined}
      onDrop={
        drag?.reorder
          ? (e) => {
              e.preventDefault();
              setOver(false);
              if (dragging) drag.reorder?.(dragging);
              dragging = null;
            }
          : undefined
      }
      className={cn("group/row cursor-default transition-colors duration-150 data-[state=selected]:bg-accent", over && "shadow-[inset_0_2px_0_0_var(--color-primary)]")}
    >
      <TableCell className="pl-5 font-medium">
        <button
          type="button"
          className="rounded-sm text-left focus-visible:outline-2 focus-visible:outline-ring"
          onClick={(e) => {
            e.stopPropagation();
            setOpen(selected ? null : t.name);
          }}
        >
          {t.name}
        </button>
      </TableCell>
      <TableCell>
        <StateLabel state={t.state} />
      </TableCell>
      <TableCell>
        <span className="flex flex-col">
          {t.local.length ? t.local.map((a) => <Address key={a} value={a} />) : <span className="text-muted-foreground">—</span>}
        </span>
      </TableCell>
      <TableCell className="text-muted-foreground tabular-nums">
        {t.state === "running" || t.state === "unhealthy" ? uptime(t.since, now) : ""}
      </TableCell>
      {!compact && (
        <>
          <TableCell>
            <StateStrip t={t} />
          </TableCell>
          <TableCell className="text-muted-foreground tabular-nums">{t.restarts || ""}</TableCell>
          <TableCell className="max-w-0 w-full">
            <span className={cn("block truncate", t.state === "failed" ? "text-failed" : "text-muted-foreground")} title={text}>
              {text}
            </span>
          </TableCell>
        </>
      )}
      <TableCell className="pr-5" onClick={(e) => e.stopPropagation()}>
        <span className="flex justify-end gap-1">
          {move && (
            <>
              <Button variant="ghost" size="icon" aria-label={`Move ${t.name} up`} title="Move up" disabled={!move.up} onClick={move.up ?? undefined}>
                <ArrowUpIcon />
              </Button>
              <Button variant="ghost" size="icon" aria-label={`Move ${t.name} down`} title="Move down" disabled={!move.down} onClick={move.down ?? undefined}>
                <ArrowDownIcon />
              </Button>
            </>
          )}
          <Button
            variant="ghost"
            size="icon"
            aria-label={pinned ? `Unpin ${t.name}` : `Pin ${t.name}`}
            aria-pressed={pinned}
            title={pinned ? "Unpin" : "Pin to top"}
            className={cn(pinned ? "text-primary" : "text-muted-foreground opacity-0 group-hover/row:opacity-100 focus-visible:opacity-100")}
            onClick={togglePin}
          >
            <PinIcon className={cn(pinned && "fill-current")} />
          </Button>
          {busy ? (
            <Button variant="ghost" size="icon" disabled aria-label="Working">
              <Spinner />
            </Button>
          ) : active ? (
            <Button variant="ghost" size="icon" aria-label={`Stop ${t.name}`} title="Stop" onClick={() => void act("stop", one(t.name))}>
              <SquareIcon />
            </Button>
          ) : (
            <Button variant="ghost" size="icon" aria-label={`Start ${t.name}`} title="Start" onClick={() => void act("start", one(t.name))}>
              <PlayIcon />
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon"
            aria-label={`Restart ${t.name}`}
            title={t.pending_restart ? "Restart to apply the config change" : "Restart"}
            disabled={busy}
            className={cn(t.pending_restart && "text-primary")}
            onClick={() => void act("restart", one(t.name))}
          >
            <RotateCwIcon />
          </Button>
        </span>
      </TableCell>
    </TableRow>
  );
}

function GroupHeader({ g, cols, collapsed, onToggle }: { g: Section; cols: number; collapsed: boolean; onToggle: () => void }) {
  const act = useStore((s) => s.act);
  const label = g.label ?? (g.mode === "profile" ? "No profile" : "Ungrouped");
  const sel = g.label === null ? null : g.mode === "profile" ? selector({ profile: g.label }) : selector({ group: g.label });
  const all = useStore((s) => s.tunnels);
  // Stop everything running outside this block, then start the block. Membership
  // comes from the full list, so a filter in the search box cannot hide members.
  const only = async () => {
    const inBlock = (t: TunnelView) => (g.mode === "profile" ? t.profile === g.label : t.groups.includes(g.label ?? ""));
    const others = (all ?? []).filter((t) => isActive(t) && !inBlock(t)).map((t) => t.name);
    if (others.length) await act("stop", selector({ names: others }));
    if (sel) await act("start", sel);
  };
  const Chevron = collapsed ? ChevronRightIcon : ChevronDownIcon;
  const addToGroup = useStore((s) => s.addToGroup);
  const [over, setOver] = useState(false);
  // In group mode a tunnel dropped on a header joins that group.
  const target = g.mode === "group" ? g.label : null;
  return (
    <TableRow
      className={cn("hover:bg-transparent", over && "bg-accent")}
      onDragOver={
        target
          ? (e) => {
              if (dragging) {
                e.preventDefault();
                setOver(true);
              }
            }
          : undefined
      }
      onDragLeave={target ? () => setOver(false) : undefined}
      onDrop={
        target
          ? (e) => {
              e.preventDefault();
              setOver(false);
              if (dragging) void addToGroup(dragging, target);
              dragging = null;
            }
          : undefined
      }
    >
      <TableCell colSpan={cols} className="pt-4 pb-1 pl-5">
        <span className="flex items-center gap-2">
          <button
            type="button"
            aria-expanded={!collapsed}
            aria-label={`${collapsed ? "Expand" : "Collapse"} ${label}`}
            onClick={onToggle}
            className="flex items-center gap-1 rounded-sm focus-visible:outline-2 focus-visible:outline-ring"
          >
            <Chevron className="size-3.5 text-muted-foreground" />
            <span className="text-[12px] font-semibold tracking-[0.02em] text-muted-foreground uppercase">{label}</span>
          </button>
          {g.production && (
            <Badge variant="outline" className="border-production text-production">
              production
            </Badge>
          )}
          <span className="text-[12px] text-muted-foreground tabular-nums">{sectionSummary(g.tunnels)}</span>
        </span>
      </TableCell>
      <TableCell className="pt-4 pr-5 pb-1">
        {sel && (
          <span className="flex justify-end gap-1">
            <Button variant="ghost" size="xs" onClick={() => void act("start", sel)}>
              Start all
            </Button>
            <Button variant="ghost" size="xs" onClick={() => void act("stop", sel)}>
              Stop all
            </Button>
            <Button variant="ghost" size="xs" title="Stop everything else, then start these" onClick={() => void only()}>
              Only these
            </Button>
          </span>
        )}
      </TableCell>
    </TableRow>
  );
}

function useNow(ms: number) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(id);
  }, [ms]);
  return now;
}

export function TunnelsView() {
  const tunnels = useStore((s) => s.tunnels);
  const [filter, setFilter] = useState("");
  const now = useNow(1000);
  const groupBy = useStore((s) => s.prefs.groupBy);
  const collapsed = useStore((s) => s.prefs.collapsed);
  const setPrefs = useStore((s) => s.setPrefs);
  const sort = useStore((s) => s.prefs.sort);
  const pinned = useStore((s) => s.prefs.pinned);
  const lastStarted = useStore((s) => s.prefs.lastStarted);
  const order = useStore((s) => s.prefs.order);
  const groups = arrange(sections(tunnels ?? [], groupBy, filter), sort, pinned, lastStarted, order);
  const allNames = (tunnels ?? []).map((t) => t.name);
  const moveIn = (section: string[], name: string, dir: -1 | 1) => () =>
    setPrefs({ order: moveInOrder(order, allNames, section, name, dir) });
  const toggle = (key: string) => setPrefs({ collapsed: collapsed.includes(key) ? collapsed.filter((k) => k !== key) : [...collapsed, key] });
  const open = useStore((s) => s.open);
  // j / k move through the list (opening each tunnel beside it), space starts
  // or stops the selected one. Not while typing or with a dialog open.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const el = e.target;
      if (el instanceof Element && el.closest("input, textarea, select, [contenteditable=true], [role=dialog], [role=alertdialog]")) return;
      if (document.querySelector("[role=dialog], [role=alertdialog]")) return;
      const list = listOrder(groups.filter((g) => !collapsed.includes(g.key)));
      if (!list.length) return;
      const s = useStore.getState();
      const i = list.findIndex((t) => t.name === s.open);
      const next = e.key === "j" || e.key === "ArrowDown" ? list[Math.min(i + 1, list.length - 1)] : e.key === "k" || e.key === "ArrowUp" ? list[Math.max(i - 1, 0)] : undefined;
      const selected = list[i];
      if (next) {
        e.preventDefault();
        s.setOpen(next.name);
      } else if (e.key === " " && selected) {
        e.preventDefault();
        void s.act(isActive(selected) ? "stop" : "start", one(selected.name));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [groups, collapsed]);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <Toolbar filter={filter} setFilter={setFilter} />
      <Banners />
      <div className="flex min-h-0 flex-1">
      <div className="min-h-0 min-w-0 flex-1 overflow-auto">
        {tunnels === null ? (
          <div className="flex h-full items-center justify-center gap-2 text-muted-foreground">
            <Spinner /> Waiting for the daemon
          </div>
        ) : tunnels.length === 0 ? (
          <Empty className="h-full">
            <EmptyHeader>
              <Pixels art={wardenLantern} scale={3} lamp={LAMP.idle} className="mb-2" />
              <EmptyTitle>No tunnels yet</EmptyTitle>
              <EmptyDescription>Import them from your shell aliases, or add one.</EmptyDescription>
            </EmptyHeader>
            <EmptyContent className="flex-row justify-center">
              <Button onClick={() => useStore.setState({ phase: "first-run" })}>Import tunnels</Button>
              <Button variant="outline" onClick={() => useStore.getState().edit({ table: "tunnels", name: null })}>
                Add tunnel
              </Button>
              <Button variant="outline" onClick={() => void api().then((a) => a.openConfig())}>
                Edit config
              </Button>
            </EmptyContent>
          </Empty>
        ) : (
          <Table>
            <TableHeader className="sticky top-0 z-10 bg-background">
              <TableRow className="hover:bg-transparent">
                <TableHead className="pl-5">Name</TableHead>
                <TableHead>State</TableHead>
                <TableHead>Local</TableHead>
                <TableHead>Uptime</TableHead>
                {!open && (
                  <>
                    <TableHead>Last 24 h</TableHead>
                    <TableHead>Restarts</TableHead>
                    <TableHead>Detail</TableHead>
                  </>
                )}
                <TableHead className="pr-5">
                  <span className="sr-only">Actions</span>
                </TableHead>
              </TableRow>
            </TableHeader>
            {groups.map((g) => (
              <TableBody key={g.key}>
                {g.mode !== "none" && <GroupHeader g={g} cols={open ? 4 : 7} collapsed={collapsed.includes(g.key)} onToggle={() => toggle(g.key)} />}
                {!collapsed.includes(g.key) && g.tunnels.map((t, i) => {
                    const names = g.tunnels.map((x) => x.name);
                    const move = sort === "manual" ? { up: i > 0 ? moveIn(names, t.name, -1) : null, down: i < names.length - 1 ? moveIn(names, t.name, 1) : null } : undefined;
                    const reorder = sort === "manual" ? (dragged: string) => setPrefs({ order: moveBefore(order, allNames, names, dragged, t.name) }) : null;
                    const drag = reorder || groupBy === "group" ? { reorder } : undefined;
                    return <Row key={t.name} t={t} now={now} compact={open !== null} move={move} drag={drag} />;
                  })}
              </TableBody>
            ))}
          </Table>
        )}
      </div>
      {open && <TunnelPane />}
      </div>
    </div>
  );
}
