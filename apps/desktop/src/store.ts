// App state, fed by daemon events. Screens read from here and call `act`.
import { create } from "zustand";
import { api, asFailure, selector, type Action, type ConfigInfo, type Failure } from "./api";
import { toast } from "@/components/ui/toast";
import { Notifier } from "./logic";
import { loadPrefs, savePrefs, type Prefs } from "./prefs";
import type { TableName } from "./forms";
import type { ActivityEvent, LoginView, Selector, TunnelView } from "./protocol";

export type Pending = { action: Action; selector: Selector; production: string[] };
export type View = "tunnels" | "logins" | "activity" | "doctor" | "settings";
export type Editing = { table: TableName; name: string | null };

type Store = {
  phase: "loading" | "first-run" | "ready";
  config: ConfigInfo | null;
  tunnels: TunnelView[] | null;
  configErrors: string[];
  version: string | null;
  failure: Failure | null;
  expired: LoginView[];
  logins: LoginView[];
  activity: ActivityEvent[];
  /** The daemon's recent activity (oldest first), for the 24-hour strips. */
  history: ActivityEvent[];
  /** Whether `history` holds every event the daemon kept, not a cut-off part. */
  historyComplete: boolean;
  loadHistory(): Promise<void>;
  view: View;
  editing: Editing | null;
  /** The login whose `login` command runs in the app now. */
  loggingIn: string | null;
  open: string | null;
  confirm: Pending | null;
  quitOpen: boolean;
  busy: Record<string, boolean>;
  /** View preferences kept on this machine (see prefs.ts). */
  prefs: Prefs;
  setPrefs(p: Partial<Prefs>): void;
  start(): Promise<void>;
  refreshConfig(): Promise<void>;
  setOpen(name: string | null): void;
  setQuitOpen(open: boolean): void;
  /** Runs an action, asking first when it would start production tunnels. */
  act(action: Action, sel: Selector, confirmed?: boolean): Promise<void>;
  cancelConfirm(): void;
  restartDaemon(): Promise<void>;
  setView(v: View): void;
  edit(e: Editing | null): void;
  loadLogins(): Promise<void>;
  /** Puts a tunnel in a group (a config edit that keeps its other groups). */
  addToGroup(tunnel: string, group: string): Promise<void>;
  /** Removes an entry and offers to put it back. Throws what the daemon says if it refuses. */
  removeWithUndo(table: TableName, name: string): Promise<void>;
};

let notifier: Notifier | null = null;
/** As many events as the daemon keeps in memory (core logs::RECENT_EVENTS). */
const HISTORY = 500;

export const useStore = create<Store>((set, get) => ({
  phase: "loading",
  config: null,
  tunnels: null,
  configErrors: [],
  version: null,
  failure: null,
  expired: [],
  logins: [],
  activity: [],
  history: [],
  historyComplete: false,
  view: "tunnels",
  editing: null,
  loggingIn: null,
  open: null,
  confirm: null,
  quitOpen: false,
  busy: {},
  prefs: loadPrefs(),
  setPrefs(p) {
    const prefs = { ...get().prefs, ...p };
    savePrefs(prefs);
    set({ prefs });
  },

  async start() {
    const a = await api();
    notifier ??= new Notifier((n) => void a.notify(n.title, n.body));
    await get().refreshConfig();
    await a.onDaemon((e) => {
      switch (e.kind) {
        case "connected":
          set({ tunnels: e.status.tunnels, configErrors: e.status.config_errors, version: e.version, failure: null });
          void loadLogins();
          void get().loadHistory();
          break;
        case "disconnected":
          set({ tunnels: null, failure: e.failure });
          break;
        case "tunnel": {
          const before = get().tunnels?.find((t) => t.name === e.view.name)?.state;
          notifier?.observe(before, e.view);
          if (e.view.state === "starting" && before !== "starting") {
            get().setPrefs({ lastStarted: { ...get().prefs.lastStarted, [e.view.name]: Date.now() } });
          }
          set((s) => ({
            tunnels: s.tunnels
              ? s.tunnels.some((t) => t.name === e.view.name)
                ? s.tunnels.map((t) => (t.name === e.view.name ? e.view : t))
                : [...s.tunnels, e.view]
              : s.tunnels,
          }));
          if (e.view.reason === "auth expired" || before === "failed") void loadLogins();
          break;
        }
        case "activity":
          set((s) => ({ activity: [...s.activity, e.event].slice(-500), history: [...s.history, e.event] }));
          break;
      }
    });
    // The watcher sends `connected` once, as soon as it reaches the daemon.
    // With a daemon already running that happens before this listener exists
    // and the event is dropped, so ask for the status once ourselves. If the
    // daemon is not reachable, the watcher's next `disconnected` says why.
    if (get().tunnels === null) {
      try {
        const s = await a.status();
        if (get().tunnels === null) {
          set({ tunnels: s.tunnels, configErrors: s.config_errors, failure: null });
          void get().loadHistory();
        }
      } catch {
        // Left to the watcher.
      }
    }
    await a.onQuitRequested(() => set({ quitOpen: true }));
    await a.onOpenLogin((name) => set({ view: "logins", loggingIn: name }));
    await a.onConfirmStart((c) => set({ confirm: { action: "start", selector: c.selector, production: c.production } }));
  },

  async refreshConfig() {
    const a = await api();
    const config = await a.configInfo();
    set({ config, phase: config.exists ? "ready" : "first-run" });
  },

  setOpen: (open) => set({ open }),
  setView: (view) => set({ view }),
  edit: (editing) => set({ editing }),
  loadLogins: () => loadLogins(),
  async loadHistory() {
    try {
      const r = await (await api()).activity(HISTORY);
      set({ history: r.events, historyComplete: r.events.length < HISTORY });
    } catch {
      // The strips show what the live events give.
    }
  },
  setQuitOpen: (quitOpen) => set({ quitOpen }),
  cancelConfirm: () => set({ confirm: null }),

  async act(action, sel, confirmed = false) {
    const tunnels = get().tunnels ?? [];
    const chosen = sel.all
      ? tunnels
      : tunnels.filter(
          (t) =>
            sel.names.includes(t.name) ||
            (sel.group !== null && t.groups.includes(sel.group)) ||
            (sel.profile !== null && t.profile === sel.profile),
        );
    const production = chosen.filter((t) => t.production).map((t) => t.name);
    if (action !== "stop" && production.length > 0 && !confirmed) {
      set({ confirm: { action, selector: sel, production } });
      return;
    }
    set((s) => ({ confirm: null, busy: { ...s.busy, ...Object.fromEntries(chosen.map((t) => [t.name, true])) } }));
    try {
      await (await api()).act(action, sel);
    } catch (e) {
      set({ failure: asFailure(e) });
    } finally {
      set((s) => ({ busy: Object.fromEntries(Object.entries(s.busy).filter(([n]) => !chosen.some((t) => t.name === n))) }));
    }
  },

  async addToGroup(tunnel, group) {
    const a = await api();
    try {
      const old = (await a.configEntries()).tunnels.find((t) => t.name === tunnel);
      if (!old) throw new Error(`No tunnel named ${tunnel} in the config file.`);
      const groups = Array.isArray(old.groups) ? old.groups.map(String) : [];
      if (groups.includes(group)) return;
      const { name: _name, ...rest } = old;
      const fields = { ...rest, groups: [...groups, group] };
      await a.saveEntry("tunnels", tunnel, old, fields);
      toast.add({ title: `${tunnel} is now in ${group}`, timeout: 2500 });
    } catch (e) {
      toast.add({ title: `Cannot add ${tunnel} to ${group}`, description: asFailure(e).message });
    }
  },

  async removeWithUndo(table, name) {
    const a = await api();
    const old = (await a.configEntries())[table].find((e) => e.name === name);
    await a.removeEntry(table, name);
    const restore = async () => {
      if (!old) return;
      const { name: _name, ...fields } = old;
      try {
        await a.saveEntry(table, name, null, fields);
        toast.add({ title: `Restored ${name}`, description: "It is at the end of the config file, and stopped.", timeout: 4000 });
        if (table !== "tunnels") void loadLogins();
      } catch (e) {
        toast.add({ title: `Cannot restore ${name}`, description: asFailure(e).message });
      }
    };
    toast.add({
      title: `Removed ${name}`,
      timeout: 8000,
      actionProps: old ? { children: "Undo", onClick: () => void restore() } : undefined,
    });
  },

  async restartDaemon() {
    try {
      await (await api()).restartDaemon();
      set({ failure: null });
    } catch (e) {
      set({ failure: asFailure(e) });
    }
  },
}));

async function loadLogins() {
  try {
    const r = await (await api()).authStatus();
    useStore.setState({ logins: r.logins, expired: r.logins.filter((l) => l.result === "expired") });
  } catch {
    // The banner is only a shortcut; the tunnel rows already say what failed.
  }
}

export const one = (name: string) => selector({ names: [name] });
