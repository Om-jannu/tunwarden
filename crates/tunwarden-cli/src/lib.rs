//! The `tunwarden` command line (PRD 7.7). Kept in a library so the system
//! tests can run exactly this code next to their fake tunnels.

mod actions;
mod daemon_cmd;
mod doctor;
mod edit;
mod groups;
mod import;
mod listing;
mod logins;
mod logs;
mod table;
mod trust;
mod ui;

// Print through anstream, which drops colour codes when the output is not a
// terminal, NO_COLOR is set, or TERM=dumb.
use anstream::{eprintln, println};

use std::ffi::OsString;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};

use clap::{Args, CommandFactory, Parser, Subcommand};
use clap_complete::engine::{ArgValueCandidates, CompletionCandidate};
use serde_json::Value;
use tunwarden_core::auth::{self as gauth, Outcome as AuthOutcome};
use tunwarden_core::client::{Client, ClientError, Launcher};
use tunwarden_core::config::{self, Config, LoadError, Login};
use tunwarden_core::daemon::{self, DaemonError, tunnel_info};
use tunwarden_core::fsutil::parse_timestamp;
use tunwarden_core::paths::{self, Os, SystemEnv};
use tunwarden_core::proto::{
    ActionResult, AuthParams, AuthResult, ConfigAddEntryParams, ConfigAddParams, ConfigEditParams,
    ConfigEditResult, ConfigRemoveParams, ListResult, LogNotice, LoginView, LogsParams, LogsResult,
    RecoveredParams, RecoveredResult, Selector, ShutdownParams, StatusParams, StatusResult,
    SubscribeParams, TunnelInfo, TunnelView, method, notice,
};
use tunwarden_core::state::Desired;
use tunwarden_core::supervisor::State;

use actions::*;
use daemon_cmd::*;
use doctor::*;
use edit::*;
use groups::*;
use import::*;
use listing::*;
use logins::*;
use logs::*;
use table::Table;
use trust::*;

/// Exit code when the daemon is not running (`daemon status`).
const EXIT_NOT_RUNNING: u8 = 3;
/// Exit code when the user cancels a prompt, as for Ctrl-C in a shell.
const EXIT_CANCELLED: u8 = 130;

const EXAMPLES_START: &str = "Examples:
  tunwarden start staging-db bastion-redis
  tunwarden start --group daily
  tunwarden start --profile prod --yes
  tunwarden start            pick from a list";
const EXAMPLES_ADD: &str = "Examples:
  tunwarden add                                   asks for each field
  tunwarden add grafana --command \"kubectl port-forward svc/grafana 3000:80\" --forward 3000
  tunwarden add redis --type ssh-local --set host=bastion --forward 6380:redis.internal:6379";
const EXAMPLES_COMPLETIONS: &str = "Setup:
  bash: echo 'source <(tunwarden completions bash)' >> ~/.bashrc
  zsh:  echo 'source <(tunwarden completions zsh)' >> ~/.zshrc
  fish: tunwarden completions fish > ~/.config/fish/completions/tunwarden.fish
  PowerShell: tunwarden completions powershell | Out-String | Invoke-Expression";
/// The example config written by `init`.
const EXAMPLE_CONFIG: &str = include_str!("../example-config.toml");

#[derive(Parser)]
#[command(
    name = "tunwarden",
    version,
    about = "Keep tunnels running: any command that opens a local port, plus built-in SSH forwards"
)]
struct Cli {
    /// Config file to use [default: per-OS location; env: TUNWARDEN_CONFIG]
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create an example config file
    Init,
    /// Print where the config file is
    ConfigPath {
        /// Print `path:line` of this tunnel's entry instead
        #[arg(add = ArgValueCandidates::new(complete_tunnels))]
        tunnel: Option<String>,
    },
    /// List the configured tunnels
    List {
        /// Print JSON
        #[arg(long)]
        json: bool,
        /// Order: config (the default), name, or recent (last started first; needs the daemon)
        #[arg(long, value_enum, default_value_t = ListSort::Config)]
        sort: ListSort,
    },
    /// Make a group the only thing running: stop everything else, start the group
    #[command(
        after_help = "Examples:\n  tunwarden switch work\n  tunwarden switch work --yes   start production tunnels without asking"
    )]
    Switch {
        #[arg(add = ArgValueCandidates::new(complete_groups))]
        group: String,
        /// Start production tunnels without asking
        #[arg(long, short = 'y')]
        yes: bool,
        /// Seconds to wait for the tunnels to settle; 0 returns at once
        #[arg(long, default_value_t = 30, value_name = "SECONDS")]
        wait: u64,
    },
    /// List the groups and the tunnels in each
    Groups {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Add tunnels to a group or remove them from it
    #[command(subcommand)]
    Group(GroupCommand),
    /// Check the config file for errors, without starting anything
    Validate,
    /// Show the state of tunnels
    Status {
        /// Tunnels to show (default: all)
        names: Vec<String>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Start tunnels
    #[command(after_help = EXAMPLES_START)]
    Start(Action),
    /// Stop tunnels
    #[command(
        after_help = "Examples:\n  tunwarden stop staging-db\n  tunwarden stop --all\n  tunwarden stop          pick from the running tunnels"
    )]
    Stop(Action),
    /// Restart tunnels
    Restart(Action),
    /// Show a tunnel's log
    #[command(
        after_help = "Examples:\n  tunwarden logs staging-db -f\n  tunwarden logs staging-db -n 200 | grep -i error\n  tunwarden logs          pick a tunnel"
    )]
    Logs {
        /// The tunnel; asks when missing
        #[arg(add = ArgValueCandidates::new(complete_tunnels))]
        name: Option<String>,
        /// Number of lines to show
        #[arg(short = 'n', long = "lines", default_value_t = 50)]
        lines: usize,
        /// Keep printing new lines
        #[arg(short, long)]
        follow: bool,
        /// Only lines containing TEXT (ignoring case)
        #[arg(long, value_name = "TEXT")]
        grep: Option<String>,
        /// Only lines newer than a time ago (`30s`, `10m`, `2h`, `1d`) or an RFC 3339 time
        #[arg(long, value_name = "WHEN")]
        since: Option<String>,
    },
    /// Print the command a tunnel runs
    ShowCommand {
        #[arg(add = ArgValueCandidates::new(complete_tunnels))]
        name: String,
    },
    /// Add a tunnel to the config
    #[command(after_help = EXAMPLES_ADD)]
    Add {
        /// The new tunnel's name; asks when missing
        name: Option<String>,
        #[command(flatten)]
        fields: Fields,
    },
    /// Change a tunnel in the config
    Edit {
        name: String,
        #[command(flatten)]
        fields: Fields,
        /// Remove a field; repeat for several
        #[arg(long = "unset", value_name = "KEY")]
        unset: Vec<String>,
    },
    /// Remove a tunnel from the config (stops it if it runs)
    Remove {
        #[arg(add = ArgValueCandidates::new(complete_tunnels))]
        name: String,
    },
    /// Turn pasted tunnel commands or aliases into config entries
    #[command(
        after_help = "Examples:\n  tunwarden import ~/.zshrc            preview the entries\n  tunwarden import ~/.zshrc --write    pick which ones to add\n  pbpaste | tunwarden import"
    )]
    Import {
        /// File to read; standard input if missing or `-`
        file: Option<PathBuf>,
        /// Add the entries to the config instead of printing them
        #[arg(long)]
        write: bool,
    },
    /// Accept an SSH host key (asks before trusting it)
    Trust {
        /// An SSH tunnel's name, or a host
        target: String,
    },
    /// Check the setup: config, tools, daemon, logins and ports
    Doctor {
        /// Also write the report and the end of every tunnel's log to FILE, for a bug report.
        /// The logs are not redacted: read the file before you share it
        #[arg(long, value_name = "FILE")]
        bundle: Option<PathBuf>,
    },
    /// Check logins (runs each login's `check` command)
    Auth {
        /// A login, or a profile meaning its login; all logins if missing
        #[arg(add = ArgValueCandidates::new(complete_logins))]
        name: Option<String>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Run a login's `login` command, then restart the tunnels waiting for it
    #[command(
        after_help = "Examples:\n  tunwarden login google\n  tunwarden login staging   a profile means its login\n  tunwarden login           pick a login"
    )]
    Login {
        /// A login, or a profile meaning its login; asks when missing
        #[arg(add = ArgValueCandidates::new(complete_logins))]
        name: Option<String>,
    },
    /// Print a shell completion script; completes your tunnel, group, profile and login names
    #[command(after_help = EXAMPLES_COMPLETIONS)]
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Write man pages for every command to DIR
    #[command(hide = true)]
    Man { dir: PathBuf },
    /// Manage the background daemon that owns all tunnels
    #[command(subcommand)]
    Daemon(DaemonCommand),
    /// Start the daemon at login, so tunnels come back after a reboot
    #[command(subcommand)]
    Autostart(AutostartCommand),
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum ListSort {
    Config,
    Name,
    Recent,
}

#[derive(Args)]
struct Action {
    /// Tunnel names; asks when none are given and no --all, --group or --profile
    #[arg(add = ArgValueCandidates::new(complete_tunnels))]
    names: Vec<String>,
    /// All tunnels
    #[arg(long)]
    all: bool,
    /// The tunnels in a group
    #[arg(long, add = ArgValueCandidates::new(complete_groups))]
    group: Option<String>,
    /// The tunnels of a profile
    #[arg(long, add = ArgValueCandidates::new(complete_profiles))]
    profile: Option<String>,
    /// Start production tunnels without asking
    #[arg(long, short = 'y')]
    yes: bool,
    /// Seconds to wait for the tunnels to settle; 0 returns at once
    #[arg(long, default_value_t = 30, value_name = "SECONDS")]
    wait: u64,
}

impl Action {
    fn selector(&self, dry_run: bool) -> Selector {
        Selector {
            names: self.names.clone(),
            group: self.group.clone(),
            profile: self.profile.clone(),
            all: self.all,
            dry_run,
        }
    }
}

#[derive(Subcommand)]
enum GroupCommand {
    /// Put tunnels in a group (creates the group if it is new)
    Add {
        group: String,
        /// The tunnels to add
        #[arg(required = true, add = ArgValueCandidates::new(complete_tunnels))]
        names: Vec<String>,
    },
    /// Take tunnels out of a group
    Remove {
        #[arg(add = ArgValueCandidates::new(complete_groups))]
        group: String,
        /// The tunnels to remove
        #[arg(required = true, add = ArgValueCandidates::new(complete_tunnels))]
        names: Vec<String>,
    },
}

#[derive(Subcommand)]
enum DaemonCommand {
    /// Run the daemon in the foreground (used by `start` and autostart)
    Run,
    /// Start the daemon in the background if it is not running
    Start,
    /// Stop the daemon and all tunnels
    Stop {
        /// Start the running tunnels again the next time the daemon starts
        #[arg(long)]
        keep: bool,
    },
    /// Stop the daemon, keeping running tunnels, and start it again
    Restart,
    /// Show whether the daemon is running
    Status,
}

#[derive(Subcommand)]
enum AutostartCommand {
    /// Start the daemon at every login (launchd, systemd user unit, or the Windows Run key)
    Enable,
    /// Stop starting the daemon at login
    Disable,
    /// Show whether the daemon starts at login; exits 3 if it does not
    Status,
}

struct Ctx {
    config: PathBuf,
    state_dir: PathBuf,
}

/// A failure with an optional next step, shown as `error:` and `hint:`.
struct Failure {
    message: String,
    hint: Option<String>,
}

impl From<ClientError> for Failure {
    fn from(e: ClientError) -> Failure {
        Failure {
            hint: e.hint().map(str::to_owned),
            message: e.to_string(),
        }
    }
}

impl From<ui::Cancelled> for Failure {
    fn from(_: ui::Cancelled) -> Failure {
        Failure {
            message: "cancelled".into(),
            hint: None,
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Failure {
        Failure {
            message,
            hint: None,
        }
    }
}

type Outcome = Result<ExitCode, Failure>;

/// Runs the command line with `args` (including the program name).
pub fn run<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    // `COMPLETE=<shell> tunwarden ...` is the shell asking for completions.
    clap_complete::CompleteEnv::with_factory(Cli::command).complete();
    let cli = Cli::parse_from(args);
    let Some(command) = cli.command else {
        return welcome();
    };
    let ctx = match locations(cli.config) {
        Ok(ctx) => ctx,
        Err(e) => return report(e),
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return report(format!("cannot start: {e}").into()),
    };
    match runtime.block_on(dispatch(&ctx, command)) {
        Ok(code) => code,
        Err(e) => report(e),
    }
}

/// A bare `tunwarden`: what it is and where to start.
fn welcome() -> ExitCode {
    let b = |s: &str| ui::paint(ui::BOLD, s);
    const START: [(&str, &str); 4] = [
        ("tunwarden init", "write an example config"),
        (
            "tunwarden import ~/.zshrc",
            "turn your tunnel aliases into entries",
        ),
        ("tunwarden start", "start, then see what runs"),
        ("tunwarden doctor", "check tools, logins and ports"),
    ];
    let width = START.iter().map(|(c, _)| c.len()).max().unwrap_or(0);
    println!("{} keeps your tunnels running.", b("Tunwarden"));
    println!();
    for (command, what) in START {
        // Padded before painting, so the colour codes do not count as width.
        println!("  {}  {what}", b(&format!("{command:<width$}")));
    }
    println!();
    println!("Every command: {}", b("tunwarden --help"));
    ExitCode::SUCCESS
}

fn report(e: Failure) -> ExitCode {
    if e.message == "cancelled" && e.hint.is_none() {
        return ExitCode::from(EXIT_CANCELLED);
    }
    eprintln!("{} {}", ui::paint(ui::RED.bold(), "error:"), e.message);
    if let Some(hint) = e.hint {
        eprintln!("{} {hint}", ui::paint(ui::CYAN, "hint:"));
    }
    ExitCode::FAILURE
}

fn locations(flag: Option<PathBuf>) -> Result<Ctx, Failure> {
    let os = Os::current();
    let config = paths::config_file(flag.as_deref(), &SystemEnv, os).map_err(|e| e.to_string())?;
    let config = std::path::absolute(&config).unwrap_or(config);
    let state_dir = paths::state_dir(&SystemEnv, os).map_err(|e| e.to_string())?;
    Ok(Ctx { config, state_dir })
}

async fn dispatch(ctx: &Ctx, command: Cmd) -> Outcome {
    match command {
        Cmd::Init => init(ctx),
        Cmd::ConfigPath { tunnel } => config_path(ctx, tunnel),
        Cmd::List { json, sort } => list(ctx, json, sort).await,
        Cmd::Switch { group, yes, wait } => switch(ctx, group, yes, wait).await,
        Cmd::Groups { json } => groups(ctx, json),
        Cmd::Group(GroupCommand::Add { group, names }) => {
            group_change(ctx, true, group, names).await
        }
        Cmd::Group(GroupCommand::Remove { group, names }) => {
            group_change(ctx, false, group, names).await
        }
        Cmd::Validate => validate(ctx),
        Cmd::ShowCommand { name } => show_command(ctx, &name),
        Cmd::Add { name, fields } => add(ctx, name, fields).await,
        Cmd::Edit {
            name,
            fields,
            unset,
        } => edit(ctx, name, fields, unset).await,
        Cmd::Remove { name } => remove(ctx, name).await,
        Cmd::Import { file, write } => import_cmd(ctx, file, write).await,
        Cmd::Trust { target } => trust(ctx, &target),
        Cmd::Doctor { bundle } => doctor(ctx, bundle).await,
        Cmd::Auth { name, json } => auth(ctx, name, json).await,
        Cmd::Login { name } => {
            let name = match name {
                Some(n) => n,
                None => pick_login(ctx)?,
            };
            login(ctx, &name).await
        }
        Cmd::Status { names, json } => status(ctx, names, json).await,
        Cmd::Start(a) => action(ctx, Kind::Start, a).await,
        Cmd::Stop(a) => action(ctx, Kind::Stop, a).await,
        Cmd::Restart(a) => action(ctx, Kind::Restart, a).await,
        Cmd::Logs {
            name,
            lines,
            follow,
            grep,
            since,
        } => {
            let name = match name {
                Some(n) => n,
                None => pick_tunnel(ctx, "Show the log of")?,
            };
            let filter = LogFilter::new(grep, since.as_deref())?;
            logs(ctx, &name, lines, follow, &filter).await
        }
        Cmd::Completions { shell } => {
            let shells = clap_complete::env::Shells::builtins();
            let completer = shells
                .completer(&shell.to_string())
                .ok_or_else(|| format!("no completions for {shell}"))?;
            completer
                .write_registration(
                    "COMPLETE",
                    "tunwarden",
                    "tunwarden",
                    "tunwarden",
                    &mut std::io::stdout(),
                )
                .map_err(|e| format!("cannot write the script: {e}"))?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Man { dir } => {
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
            clap_mangen::generate_to(Cli::command(), &dir)
                .map_err(|e| format!("cannot write man pages: {e}"))?;
            println!("wrote man pages to {}", dir.display());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Daemon(cmd) => daemon_command(ctx, cmd).await,
        Cmd::Autostart(cmd) => autostart_command(ctx, cmd),
    }
}

// --- Autostart (FR-15) -------------------------------------------------------

// --- Config-only commands ----------------------------------------------------

fn init(ctx: &Ctx) -> Outcome {
    if ctx.config.exists() {
        return Err(Failure {
            message: format!("{} already exists", ctx.config.display()),
            hint: Some("edit it, or pass --config with another path".into()),
        });
    }
    if let Some(dir) = ctx.config.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    std::fs::write(&ctx.config, EXAMPLE_CONFIG)
        .map_err(|e| format!("cannot write {}: {e}", ctx.config.display()))?;
    println!("created {}", ctx.config.display());
    println!(
        "Replace the example logins, profiles and tunnels with your own, then run `tunwarden list`."
    );
    Ok(ExitCode::SUCCESS)
}

fn load(ctx: &Ctx) -> Result<Config, Failure> {
    config::load(&ctx.config).map_err(|e| match e {
        LoadError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound => Failure {
            message: format!("no config file at {}", ctx.config.display()),
            hint: Some("run `tunwarden init` to create one".into()),
        },
        LoadError::Io { .. } => Failure::from(e.to_string()),
        LoadError::Invalid(errors) => Failure {
            message: config_errors_message(&ctx.config, &errors),
            hint: None,
        },
    })
}

/// The problems in the config file: drawn with the lines they are on when
/// stderr is a terminal, one `file:line:column: ...` per line otherwise.
fn config_errors_message(path: &std::path::Path, errors: &config::ConfigErrors) -> String {
    let count = errors.0.len();
    let drawn = std::io::stderr()
        .is_terminal()
        .then(|| ui::render_config_errors(path, errors))
        .flatten();
    match drawn {
        Some(d) => format!(
            "the config file has {count} problem(s):\n\n{}",
            d.trim_end()
        ),
        None => format!("the config file has {count} problem(s):\n{errors}"),
    }
}

fn unknown_tunnel(config: &Config, name: &str) -> Failure {
    let names: Vec<&str> = config.tunnels.iter().map(|t| t.name.as_str()).collect();
    Failure {
        message: format!("no tunnel named \"{name}\""),
        hint: Some(if names.is_empty() {
            "no tunnels are configured".into()
        } else {
            format!("configured tunnels: {}", names.join(", "))
        }),
    }
}

// --- Daemon-backed commands --------------------------------------------------

async fn connect_or_start(ctx: &Ctx) -> Result<Client, Failure> {
    let launcher =
        Launcher::current_exe(&ctx.config).map_err(|e| format!("cannot find this program: {e}"))?;
    Ok(Client::connect_or_start(&ctx.state_dir, "cli", &launcher).await?)
}

// --- Config edits (FR-5) ---------------------------------------------------------

// --- doctor (FR-36) --------------------------------------------------------------

use tunwarden_core::doctor::Mark;

// --- import (FR-6, FR-43) --------------------------------------------------------

// --- trust (FR-42) ---------------------------------------------------------------

// --- Logins (FR-22, FR-25) -------------------------------------------------------

// --- daemon ------------------------------------------------------------------

// --- helpers -------------------------------------------------------------------

fn print_json(value: &impl serde::Serialize) {
    match serde_json::to_string_pretty(value) {
        Ok(text) => println!("{text}"),
        Err(e) => eprintln!("error: {e}"),
    }
}

fn or_dash(s: String) -> String {
    if s.is_empty() { "-".into() } else { s }
}

/// `45s`, `12m 5s`, `3h 20m`, `2d 4h`.
fn human_duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m {}s", s / 60, s % 60),
        3600..86400 => format!("{}h {}m", s / 3600, s % 3600 / 60),
        _ => format!("{}d {}h", s / 86400, s % 86400 / 3600),
    }
}

// --- Pickers and completions -------------------------------------------------

/// The config for completions: the `TUNWARDEN_CONFIG` or default file. The
/// `--config` flag is not visible to the completion engine.
fn completion_config() -> Option<Config> {
    let path = paths::config_file(None, &SystemEnv, Os::current()).ok()?;
    config::load(&path).ok()
}

fn complete_tunnels() -> Vec<CompletionCandidate> {
    let Some(c) = completion_config() else {
        return Vec::new();
    };
    c.tunnels
        .iter()
        .map(|t| {
            let info = tunnel_info(&c, t);
            CompletionCandidate::new(&t.name).help(Some(
                format!("{} {}", info.kind, info.local.join(", ")).into(),
            ))
        })
        .collect()
}

fn complete_groups() -> Vec<CompletionCandidate> {
    let Some(c) = completion_config() else {
        return Vec::new();
    };
    let mut groups: Vec<&String> = c.tunnels.iter().flat_map(|t| &t.groups).collect();
    groups.sort();
    groups.dedup();
    groups.into_iter().map(CompletionCandidate::new).collect()
}

fn complete_profiles() -> Vec<CompletionCandidate> {
    completion_config()
        .map(|c| {
            c.profiles
                .iter()
                .map(|p| CompletionCandidate::new(&p.name))
                .collect()
        })
        .unwrap_or_default()
}

fn complete_logins() -> Vec<CompletionCandidate> {
    completion_config()
        .map(|c| {
            let mut v: Vec<_> = c
                .logins
                .iter()
                .map(|l| CompletionCandidate::new(&l.name).help(Some("login".into())))
                .collect();
            v.extend(
                c.profiles
                    .iter()
                    .map(|p| CompletionCandidate::new(&p.name).help(Some("profile".into()))),
            );
            v
        })
        .unwrap_or_default()
}

/// A missing NAME: asked for on a terminal, an error with the choices otherwise.
fn pick_tunnel(ctx: &Ctx, prompt: &str) -> Result<String, Failure> {
    let config = load(ctx)?;
    let names: Vec<String> = config.tunnels.iter().map(|t| t.name.clone()).collect();
    if names.is_empty() {
        return Err(Failure {
            message: "no tunnels are configured".into(),
            hint: Some("add one with `tunwarden add` or `tunwarden import`".into()),
        });
    }
    if !ui::interactive() {
        return Err(Failure {
            message: "name a tunnel".into(),
            hint: Some(format!("configured tunnels: {}", names.join(", "))),
        });
    }
    let items: Vec<String> = config
        .tunnels
        .iter()
        .map(|t| {
            let info = tunnel_info(&config, t);
            format!(
                "{:<20} {}",
                t.name,
                ui::paint(ui::DIM, info.local.join(", "))
            )
        })
        .collect();
    let i = ui::select(prompt, &items)?;
    Ok(names[i].clone())
}

fn pick_login(ctx: &Ctx) -> Result<String, Failure> {
    let config = load(ctx)?;
    if config.logins.is_empty() {
        return Err(Failure {
            message: "no logins are configured".into(),
            hint: Some("add a [[logins]] entry to the config".into()),
        });
    }
    let names: Vec<String> = config.logins.iter().map(|l| l.name.clone()).collect();
    if !ui::interactive() {
        return Err(Failure {
            message: "name a login".into(),
            hint: Some(format!("configured logins: {}", names.join(", "))),
        });
    }
    let items: Vec<String> = config
        .logins
        .iter()
        .map(|l| {
            let view = login_view(&config, l, None);
            format!(
                "{:<16} {}",
                l.name,
                ui::paint(
                    ui::DIM,
                    format!("used by {}", or_dash(view.profiles.join(", ")))
                )
            )
        })
        .collect();
    let i = ui::select("Log in to", &items)?;
    Ok(names[i].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(human_duration(Duration::from_secs(45)), "45s");
        assert_eq!(human_duration(Duration::from_secs(725)), "12m 5s");
        assert_eq!(human_duration(Duration::from_secs(12_000)), "3h 20m");
        assert_eq!(human_duration(Duration::from_secs(187_200)), "2d 4h");
    }

    #[test]
    fn trust_checks_only_the_host_key() {
        let t = tunwarden_core::types::SshTarget {
            host: "10.0.0.5".into(),
            user: Some("deploy".into()),
            port: Some(2222),
            jump: vec!["jump1".into(), "jump2".into()],
        };
        assert_eq!(
            trust_args(&t, "ask").join(" "),
            "-o StrictHostKeyChecking=ask -o BatchMode=no -o PreferredAuthentications=none -o ControlMaster=no \
             -o ControlPath=none -o ConnectTimeout=15 -p 2222 -l deploy -J jump1,jump2 10.0.0.5 true"
        );
        assert!(trust_args(&t, "yes").contains(&"BatchMode=yes".to_owned()));
    }

    #[test]
    fn regroup_adds_and_removes_once() {
        let g = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(regroup(&g(&["a"]), "b", true), Some(g(&["a", "b"])));
        assert_eq!(regroup(&g(&["a", "b"]), "b", true), None);
        assert_eq!(regroup(&g(&["a", "b"]), "a", false), Some(g(&["b"])));
        assert_eq!(regroup(&g(&["a"]), "a", false), Some(g(&[])));
        assert_eq!(regroup(&g(&["a"]), "z", false), None);
    }

    #[test]
    fn since_takes_durations_and_times() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert_eq!(
            parse_since("10m", now),
            Some(now - Duration::from_secs(600))
        );
        assert_eq!(
            parse_since("2h", now),
            Some(now - Duration::from_secs(7200))
        );
        assert_eq!(
            parse_since("1d", now),
            Some(now - Duration::from_secs(86_400))
        );
        assert!(parse_since("2025-01-31T09:00:00Z", now).is_some());
        assert_eq!(parse_since("soon", now), None);
        assert_eq!(parse_since("m", now), None);
    }

    #[test]
    fn log_filter_matches_text_and_time() {
        let old = "2025-01-31T09:00:00.000Z err Permission denied".to_owned();
        let new = "2025-01-31T10:00:00.000Z tw  restarting".to_owned();
        let f = LogFilter::new(Some("PERMISSION".into()), None)
            .ok()
            .unwrap();
        assert_eq!(
            f.last(vec![old.clone(), new.clone()], 10),
            vec![old.clone()]
        );
        let f = LogFilter::new(None, Some("2025-01-31T09:30:00Z"))
            .ok()
            .unwrap();
        assert_eq!(
            f.last(vec![old.clone(), new.clone()], 10),
            vec![new.clone()]
        );
        let none = LogFilter::new(None, None).ok().unwrap();
        assert_eq!(none.window(50), 50);
        assert_eq!(none.last(vec![old, new.clone()], 1), vec![new]);
        assert!(LogFilter::new(None, Some("soon")).is_err());
    }

    #[test]
    fn list_sorts_by_name_and_by_last_start() {
        let info = |n: &str| TunnelInfo {
            name: n.into(),
            kind: "command".into(),
            profile: None,
            production: false,
            groups: Vec::new(),
            local: Vec::new(),
            command: String::new(),
        };
        let names = |v: &[TunnelInfo]| v.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
        let mut v = vec![info("db"), info("API"), info("cache")];
        sort_tunnels(&mut v, ListSort::Name, &Default::default());
        assert_eq!(names(&v), ["API", "cache", "db"]);
        let started = [
            ("cache".to_owned(), "2025-01-02T00:00:00.000Z".to_owned()),
            ("db".to_owned(), "2025-01-03T00:00:00.000Z".to_owned()),
        ]
        .into_iter()
        .collect();
        let mut v = vec![info("API"), info("cache"), info("db")];
        sort_tunnels(&mut v, ListSort::Recent, &started);
        // Newest first; a tunnel never started goes last.
        assert_eq!(names(&v), ["db", "cache", "API"]);
    }

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
