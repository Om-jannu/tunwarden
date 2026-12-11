//! The daemon: the single owner of all tunnels (PRD FR-37, FR-38, design 5).
//!
//! Startup order:
//! 1. Take the exclusive lock `<state>/daemon.lock`; a second daemon exits.
//! 2. Load the config. An invalid or missing file is reported, not fatal.
//! 3. Read `state.json` and sweep processes a crashed daemon left (FR-52).
//! 4. Create one supervisor per tunnel, then restore and auto-start (FR-15).
//! 5. Serve the control endpoint until asked to shut down.

mod config_ops;
mod logins;
mod serve;
mod watchers;

use std::collections::BTreeMap;
use std::fs::{OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::auth::{self, Outcome};
use crate::config::{self, Config, LoadError, TunnelConfig};
use crate::failure::FailureReason;
use crate::fsutil::{format_timestamp_now, private_dir};
use crate::ipc::{self, Listener, Stream};
use crate::logs::{Activity, ActivityEvent, DEFAULT_MAX_BYTES, Logs, format_line};
use crate::persist::Persister;
use crate::probe::Prober;
use crate::process::{self, DEFAULT_STOP_GRACE, SweepOutcome};
use crate::proto::{self, method, notice, *};
use crate::state::{DaemonInfo, Desired, StateError, StateStore, now};
use crate::supervisor::{Event, LogSource, Observer, Spec, State, Status, Supervisor};
use crate::system::{self, SystemEvent};
use config_ops::*;
use logins::*;
use serve::*;
use watchers::*;

pub struct Options {
    pub config_path: PathBuf,
    pub state_dir: PathBuf,
    /// Handle SIGTERM, SIGINT and SIGHUP (Unix). Off for in-process tests.
    pub handle_signals: bool,
    /// Overrides the config's auth check interval, for tests.
    pub auth_interval: Option<Duration>,
    /// Wake and network events from the test instead of the system (FR-19).
    pub system_events: Option<mpsc::UnboundedReceiver<SystemEvent>>,
    /// Require the connection token in `hello` (see `ipc`). `None` means yes on
    /// Windows, where the pipe is not private to the user, and no elsewhere,
    /// where the socket's file mode already is.
    pub require_token: Option<bool>,
}

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error("a Tunwarden daemon is already running for {}", .0.display())]
    AlreadyRunning(PathBuf),
    #[error(transparent)]
    State(#[from] StateError),
    #[error("cannot set up {what}: {source}")]
    Io {
        what: String,
        #[source]
        source: io::Error,
    },
}

fn io_err(what: impl Into<String>) -> impl FnOnce(io::Error) -> DaemonError {
    let what = what.into();
    move |source| DaemonError::Io { what, source }
}

/// What the daemon broadcasts to subscribers.
#[derive(Clone, Debug)]
enum Notice {
    State(Status),
    Log { tunnel: String, line: String },
    Activity(ActivityEvent),
}

/// The supervisors' observer: persists, then broadcasts.
struct Hub {
    persister: Persister,
    tx: broadcast::Sender<Notice>,
}

impl Observer for Hub {
    fn log(&self, tunnel: &str, source: LogSource, line: &str) {
        self.persister.record_log(tunnel, source, line);
        let line = format_line(SystemTime::now(), source, line)
            .trim_end()
            .to_owned();
        let _ = self.tx.send(Notice::Log {
            tunnel: tunnel.to_owned(),
            line,
        });
    }

    fn status(&self, status: &Status) {
        if let Some(event) = self.persister.record_status(status) {
            let _ = self.tx.send(Notice::Activity(event));
        }
        let _ = self.tx.send(Notice::State(status.clone()));
    }
}

struct Entry {
    config: TunnelConfig,
    production: bool,
    /// The login this tunnel's profile uses, if any.
    login: Option<String>,
    supervisor: Supervisor,
    note: Option<String>,
}

struct Ctx {
    config_path: PathBuf,
    state_dir: PathBuf,
    config: std::sync::RwLock<Arc<Config>>,
    config_errors: Mutex<Vec<String>>,
    prober: Arc<Prober>,
    /// Serializes config writes and reloads.
    edits: tokio::sync::Mutex<Loaded>,
    notes: Vec<String>,
    tunnels: Mutex<BTreeMap<String, Entry>>,
    hub: Arc<Hub>,
    shutdown: watch::Sender<Option<bool>>,
    auth: tokio::sync::Mutex<BTreeMap<String, AuthState>>,
    /// The secret every `hello` must carry, when one is required.
    token: Option<String>,
}

/// What the daemon knows about one login.
struct AuthState {
    profiles: Vec<String>,
    last: Option<(Outcome, String, Instant)>,
}

impl Ctx {
    fn config(&self) -> Arc<Config> {
        self.config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn errors(&self) -> Vec<String> {
        self.config_errors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn errors_set(&self, errors: Vec<String>) {
        *self.config_errors.lock().unwrap_or_else(|e| e.into_inner()) = errors;
    }

    fn tunnels(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Entry>> {
        self.tunnels.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Runs the daemon until it is asked to shut down.
pub async fn run(mut opts: Options) -> Result<(), DaemonError> {
    let state_dir = opts.state_dir.clone();
    private_dir(&state_dir).map_err(io_err(format!(
        "the state directory {}",
        state_dir.display()
    )))?;

    // 1. Single instance.
    let lock_path = state_dir.join("daemon.lock");
    let mut lock_options = OpenOptions::new();
    lock_options.create(true).truncate(false).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        lock_options.mode(0o600);
    }
    let lock = lock_options
        .open(&lock_path)
        .map_err(io_err(format!("the lock file {}", lock_path.display())))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(DaemonError::AlreadyRunning(state_dir)),
        Err(TryLockError::Error(e)) => {
            return Err(io_err(format!("the lock file {}", lock_path.display()))(e));
        }
    }

    // 2. Config.
    let (config, config_errors, config_text) = load_config(&opts.config_path);

    // 3. State and crash sweep.
    let (store, previous) = StateStore::open(&state_dir)?;
    let mut notes: Vec<String> = previous.note.into_iter().collect();
    let logs = Logs::new(&state_dir, DEFAULT_MAX_BYTES).map_err(io_err("the log directory"))?;
    let activity =
        Activity::new(&state_dir, DEFAULT_MAX_BYTES).map_err(io_err("the activity log"))?;
    let persister = Persister::new(logs, activity, store);

    let crashed = previous.state.daemon.is_some();
    for (name, record) in &previous.state.tunnels {
        let Some(p) = record.process else { continue };
        let outcome = tokio::task::spawn_blocking(move || process::sweep(&p, DEFAULT_STOP_GRACE))
            .await
            .unwrap_or(SweepOutcome::NothingLeft);
        if outcome == SweepOutcome::Killed {
            persister.record_log(
                name,
                LogSource::Tunwarden,
                &format!(
                    "removed processes left by the previous daemon (PID {})",
                    p.pid
                ),
            );
        }
    }
    let _ = persister.state.mark_all_stopped(None);
    for name in previous.state.tunnels.keys() {
        if !config.tunnels.iter().any(|t| &t.name == name) {
            let _ = persister.state.remove(name);
        }
    }
    if crashed {
        notes.push(
            "the previous daemon stopped unexpectedly; leftover tunnel processes were removed"
                .to_owned(),
        );
    }

    // 4. Supervisors, restore and auto-start.
    let (tx, _) = broadcast::channel(1024);
    let hub = Arc::new(Hub { persister, tx });
    let prober = Arc::new(Prober::new());
    let mut tunnels = BTreeMap::new();
    for t in &config.tunnels {
        let mut entry = new_entry(t, &config, &prober, &hub);
        let was_running = previous
            .state
            .tunnels
            .get(&t.name)
            .is_some_and(|r| r.desired == Desired::Running);
        let restore = was_running && (!crashed || config.settings.restore_on_start);
        let note = match (crashed && was_running, restore) {
            (true, true) => Some("restored after the previous daemon stopped unexpectedly".to_owned()),
            (true, false) => Some(
                "was running when the previous daemon stopped unexpectedly; not restored because restore_on_start is off"
                    .to_owned(),
            ),
            _ => None,
        };
        if restore || t.auto_start {
            entry.supervisor.send(Event::Start);
        }
        entry.note = note;
        tunnels.insert(t.name.clone(), entry);
    }
    hub.persister
        .state
        .set_daemon(Some(DaemonInfo {
            pid: std::process::id(),
            started_at: now(),
            protocol: PROTOCOL,
        }))
        .map_err(io_err("the state file"))?;

    // 5. Serve.
    let token = if opts.require_token.unwrap_or(cfg!(windows)) {
        Some(ipc::create_token(&state_dir).map_err(io_err("the connection token"))?)
    } else {
        None
    };
    let endpoint = ipc::endpoint(&state_dir);
    let mut listener =
        Listener::bind(&endpoint).map_err(io_err(format!("the control endpoint {endpoint}")))?;
    let (shutdown, mut shutdown_rx) = watch::channel(None);
    let auth_interval = opts
        .auth_interval
        .unwrap_or(config.settings.login_check_interval);
    let auth_states = login_states(&config, &mut BTreeMap::new());
    let ctx = Arc::new(Ctx {
        config_path: opts.config_path.clone(),
        state_dir: state_dir.clone(),
        config: std::sync::RwLock::new(Arc::new(config)),
        config_errors: Mutex::new(config_errors),
        prober: prober.clone(),
        edits: tokio::sync::Mutex::new(Loaded::new(config_text, &opts.config_path)),
        notes,
        tunnels: Mutex::new(tunnels),
        hub,
        shutdown,
        auth: tokio::sync::Mutex::new(auth_states),
        token,
    });
    let watcher = tokio::spawn(auth_watcher(ctx.clone(), auth_interval));
    let config_watch = tokio::spawn(config_watcher(ctx.clone()));
    let (system_source, system_rx) = match opts.system_events.take() {
        Some(rx) => (None, rx),
        None => {
            let (tx, rx) = mpsc::unbounded_channel();
            (Some(tokio::spawn(system::watch(tx))), rx)
        }
    };
    let system_watch = tokio::spawn(system_watcher(ctx.clone(), system_rx));
    diag(&format!(
        "daemon {} (PID {}) listening on {endpoint}",
        crate::VERSION,
        std::process::id()
    ));

    let mut signals = Signals::new(opts.handle_signals);
    let mut connections = JoinSet::new();
    let keep = loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(stream) => {
                    connections.spawn(serve(stream, ctx.clone()));
                }
                Err(e) => diag(&format!("accept failed: {e}")),
            },
            _ = shutdown_rx.changed() => {
                if let Some(keep) = *shutdown_rx.borrow() {
                    break keep;
                }
            }
            signal = signals.next() => match signal {
                Sig::Terminate => {
                    diag("received a stop signal; stopping tunnels and keeping them for the next start");
                    break true;
                }
                #[cfg(unix)]
                Sig::Ignore => {}
            },
        }
    };

    // Shutdown: stop every tunnel, then record how the daemon stopped.
    diag(&format!("shutting down (keep = {keep})"));
    watcher.abort();
    config_watch.abort();
    system_watch.abort();
    if let Some(source) = system_source {
        source.abort();
    }
    let entries = std::mem::take(&mut *ctx.tunnels());
    let mut stopping = JoinSet::new();
    for (_, entry) in entries {
        stopping.spawn(entry.supervisor.shutdown());
    }
    while stopping.join_next().await.is_some() {}
    let desired = if keep { None } else { Some(Desired::Stopped) };
    let state = &ctx.hub.persister.state;
    let _ = state.mark_all_stopped(desired);
    let _ = state.set_daemon(None);
    listener.cleanup();
    ipc::remove_token(&state_dir);
    connections.abort_all();
    drop(lock);
    Ok(())
}

fn load_config(path: &Path) -> (Config, Vec<String>, Option<String>) {
    let text = read_config(path).ok().flatten();
    let (config, errors) = load_config_errors(path);
    (config, errors, text)
}

fn load_config_errors(path: &Path) -> (Config, Vec<String>) {
    let empty = Config::empty;
    match config::load(path) {
        Ok(c) => (c, Vec::new()),
        Err(LoadError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => (
            empty(),
            vec![format!(
                "no config file at {}; run `tunwarden init` to create one",
                path.display()
            )],
        ),
        Err(LoadError::Io { path, source }) => (
            empty(),
            vec![format!("cannot read {}: {source}", path.display())],
        ),
        Err(LoadError::Invalid(errors)) => {
            (empty(), errors.0.iter().map(|e| e.to_string()).collect())
        }
    }
}

/// A line for the daemon's own log. Its stderr goes to `<state>/daemon.log`.
fn diag(message: &str) {
    eprintln!("{} {message}", format_timestamp_now());
}

// --- OS signals ----------------------------------------------------------------

enum Sig {
    /// Stop and keep tunnels for the next start (logout, shutdown, Ctrl-C).
    Terminate,
    /// SIGHUP: a closed terminal must not stop the daemon.
    #[cfg(unix)]
    Ignore,
}

#[cfg(unix)]
struct Signals(
    Option<(
        tokio::signal::unix::Signal,
        tokio::signal::unix::Signal,
        tokio::signal::unix::Signal,
    )>,
);

#[cfg(unix)]
impl Signals {
    fn new(enabled: bool) -> Signals {
        use tokio::signal::unix::{SignalKind, signal};
        if !enabled {
            return Signals(None);
        }
        let make = |kind| signal(kind).ok();
        match (
            make(SignalKind::terminate()),
            make(SignalKind::interrupt()),
            make(SignalKind::hangup()),
        ) {
            (Some(t), Some(i), Some(h)) => Signals(Some((t, i, h))),
            _ => Signals(None),
        }
    }

    async fn next(&mut self) -> Sig {
        match &mut self.0 {
            Some((term, int, hup)) => tokio::select! {
                _ = term.recv() => Sig::Terminate,
                _ = int.recv() => Sig::Terminate,
                _ = hup.recv() => Sig::Ignore,
            },
            None => std::future::pending().await,
        }
    }
}

#[cfg(windows)]
struct Signals(bool);

#[cfg(windows)]
impl Signals {
    fn new(enabled: bool) -> Signals {
        Signals(enabled)
    }

    async fn next(&mut self) -> Sig {
        if self.0 {
            let _ = tokio::signal::ctrl_c().await;
            Sig::Terminate
        } else {
            std::future::pending().await
        }
    }
}

// --- Connections -------------------------------------------------------------

// --- Config changes (FR-5, design 3.3 and 3.4) -------------------------------

/// The entry for one tunnel of `config`, with a stopped supervisor.
fn new_entry(t: &TunnelConfig, config: &Config, prober: &Arc<Prober>, hub: &Arc<Hub>) -> Entry {
    let (spec, production, login) = new_entry_parts(t, config);
    Entry {
        config: t.clone(),
        production,
        login,
        supervisor: Supervisor::spawn(spec, prober.clone(), hub.clone()),
        note: None,
    }
}

/// The login states for `config`, keeping known results for logins that
/// still exist.
fn login_states(
    config: &Config,
    old: &mut BTreeMap<String, AuthState>,
) -> BTreeMap<String, AuthState> {
    config
        .logins
        .iter()
        .map(|l| {
            let profiles = config
                .profiles
                .iter()
                .filter(|p| p.login.as_ref() == Some(&l.name))
                .map(|p| p.name.clone())
                .collect();
            let last = old.remove(&l.name).and_then(|s| s.last);
            (l.name.clone(), AuthState { profiles, last })
        })
        .collect()
}

// --- Logins (FR-22 to FR-25) ---------------------------------------------------

/// A tunnel's configuration as `list` shows it. Also used by the CLI, which
/// reads the config file directly.
pub fn tunnel_info(config: &Config, t: &TunnelConfig) -> TunnelInfo {
    let (profile, login) = config.context_of(t);
    TunnelInfo {
        name: t.name.clone(),
        kind: t.kind.id().into(),
        profile: t.profile.clone(),
        production: profile.is_some_and(|p| p.production),
        groups: t.groups.clone(),
        local: local(t),
        command: t.launch_plan(profile, login).display(),
    }
}

fn local(t: &TunnelConfig) -> Vec<String> {
    t.forwards
        .iter()
        .map(|f| std::net::SocketAddr::new(f.bind, f.local_port).to_string())
        .collect()
}

fn view(e: &Entry, s: &Status) -> TunnelView {
    TunnelView {
        name: e.config.name.clone(),
        kind: e.config.kind.id().into(),
        profile: e.config.profile.clone(),
        production: e.production,
        groups: e.config.groups.clone(),
        local: local(&e.config),
        state: s.state,
        reason: s.reason,
        last_error: s.last_error.clone(),
        pid: s.process.map(|p| p.pid),
        restarts: s.restarts,
        retries: s.retries,
        since: crate::fsutil::timestamp(s.since),
        desired: if s.desired_running {
            Desired::Running
        } else {
            Desired::Stopped
        },
        pending_restart: s.pending_restart,
        note: e
            .note
            .clone()
            .filter(|_| s.state != State::Failed || s.reason.is_none()),
    }
}
