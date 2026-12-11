//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::{eprintln, print, println};

pub(super) async fn status(ctx: &Ctx, names: Vec<String>, json: bool) -> Outcome {
    let result: StatusResult = match Client::connect(&ctx.state_dir, "cli").await {
        Ok(mut c) => c.call(method::STATUS, StatusParams { names }).await?,
        Err(ClientError::NotRunning) => offline_status(ctx, &names)?,
        Err(e) => return Err(e.into()),
    };
    if json {
        print_json(&result);
        return Ok(ExitCode::SUCCESS);
    }
    for e in &result.config_errors {
        eprintln!("{} {e}", ui::paint(ui::RED, "config:"));
    }
    for n in &result.notes {
        eprintln!("{} {n}", ui::paint(ui::DIM, "note:"));
    }
    if result.tunnels.is_empty() {
        println!("no tunnels configured");
        return Ok(ExitCode::SUCCESS);
    }
    print!("{}", status_table(&result.tunnels));
    Ok(ExitCode::SUCCESS)
}

/// Without a daemon nothing runs, so every configured tunnel is stopped.
pub(super) fn offline_status(ctx: &Ctx, names: &[String]) -> Result<StatusResult, Failure> {
    let config = load(ctx)?;
    for n in names {
        if !config.tunnels.iter().any(|t| &t.name == n) {
            return Err(unknown_tunnel(&config, n));
        }
    }
    let tunnels = config
        .tunnels
        .iter()
        .filter(|t| names.is_empty() || names.contains(&t.name))
        .map(|t| {
            let info = tunnel_info(&config, t);
            TunnelView {
                name: info.name,
                kind: info.kind,
                profile: info.profile,
                production: info.production,
                groups: info.groups,
                local: info.local,
                state: State::Stopped,
                reason: None,
                last_error: None,
                pid: None,
                restarts: 0,
                retries: 0,
                since: String::new(),
                desired: Desired::Stopped,
                pending_restart: false,
                note: None,
            }
        })
        .collect();
    Ok(StatusResult {
        tunnels,
        config_errors: Vec::new(),
        notes: vec!["the daemon is not running, so no tunnels are running".into()],
    })
}

pub(super) fn status_table(tunnels: &[TunnelView]) -> Table {
    let mut table = Table::new(&[
        "NAME", "STATE", "LOCAL", "PID", "UPTIME", "RESTARTS", "DETAIL",
    ]);
    for t in tunnels {
        let uptime = match t.state {
            State::Running | State::Unhealthy => parse_timestamp(&t.since)
                .and_then(|since| SystemTime::now().duration_since(since).ok())
                .map(human_duration)
                .unwrap_or_default(),
            _ => String::new(),
        };
        table.row(vec![
            t.name.clone(),
            ui::state(t.state),
            or_dash(t.local.join(", ")),
            t.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into()),
            or_dash(uptime),
            t.restarts.to_string(),
            detail(t),
        ]);
    }
    table
}

pub(super) fn detail(t: &TunnelView) -> String {
    let mut parts = Vec::new();
    match (t.state, t.reason, &t.last_error) {
        (State::Failed, Some(reason), Some(e)) => parts.push(format!("{reason}: {e}")),
        (State::Failed, Some(reason), None) => parts.push(reason.to_string()),
        (State::Unhealthy | State::Reconnecting | State::Starting, _, Some(e)) => {
            parts.push(e.clone())
        }
        _ => {}
    }
    if t.pending_restart {
        parts.push("config changed; restart to apply".into());
    }
    if let Some(note) = &t.note {
        parts.push(note.clone());
    }
    parts.join("; ")
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Start,
    Stop,
    Restart,
}

pub(super) async fn action(ctx: &Ctx, kind: Kind, mut a: Action) -> Outcome {
    let mut client = if kind == Kind::Stop {
        match Client::connect(&ctx.state_dir, "cli").await {
            Ok(c) => c,
            Err(ClientError::NotRunning) => {
                println!("the daemon is not running, so no tunnels are running");
                return Ok(ExitCode::SUCCESS);
            }
            Err(e) => return Err(e.into()),
        }
    } else {
        connect_or_start(ctx).await?
    };
    let (rpc, verb) = match kind {
        Kind::Start => (method::START, "start"),
        Kind::Stop => (method::STOP, "stop"),
        Kind::Restart => (method::RESTART, "restart"),
    };

    // Nothing selected: pick from a list on a terminal. Otherwise the daemon
    // answers "no tunnels selected" with the hint.
    let nothing = a.names.is_empty() && !a.all && a.group.is_none() && a.profile.is_none();
    if nothing && ui::interactive() {
        let all: StatusResult = client
            .call(method::STATUS, StatusParams { names: Vec::new() })
            .await?;
        let active = |t: &&TunnelView| t.state != State::Stopped;
        let choices: Vec<&TunnelView> = match kind {
            Kind::Stop => all.tunnels.iter().filter(active).collect(),
            _ => all.tunnels.iter().collect(),
        };
        if choices.is_empty() {
            println!(
                "{}",
                if kind == Kind::Stop {
                    "no tunnels are running"
                } else {
                    "no tunnels are configured"
                }
            );
            return Ok(ExitCode::SUCCESS);
        }
        let width = choices.iter().map(|t| t.name.len()).max().unwrap_or(0);
        let items: Vec<String> = choices
            .iter()
            .map(|t| {
                format!(
                    "{:<width$}  {}  {}",
                    t.name,
                    ui::state_padded(t.state, 12),
                    ui::paint(ui::DIM, t.local.join(", "))
                )
            })
            .collect();
        let checked = vec![false; items.len()];
        let picked = ui::multi_select(&format!("Which tunnels to {verb}?"), &items, &checked)?;
        if picked.is_empty() {
            println!("nothing selected");
            return Ok(ExitCode::SUCCESS);
        }
        a.names = picked
            .into_iter()
            .map(|i| choices[i].name.clone())
            .collect();
    }

    // Ask before starting production tunnels (FR-33).
    if kind != Kind::Stop && !a.yes {
        let chosen: ActionResult = client.call(rpc, a.selector(true)).await?;
        let before: StatusResult = client
            .call(
                method::STATUS,
                StatusParams {
                    names: chosen.tunnels.clone(),
                },
            )
            .await?;
        let production: Vec<&str> = before
            .tunnels
            .iter()
            .filter(|t| t.production)
            .map(|t| t.name.as_str())
            .collect();
        if !production.is_empty() {
            confirm(verb, &production)?;
        }
    }

    let before: StatusResult = client
        .call(method::STATUS, StatusParams { names: Vec::new() })
        .await?;
    let done: ActionResult = client.call(rpc, a.selector(false)).await?;
    if a.wait == 0 {
        println!("{verb} requested for {}", done.tunnels.join(", "));
        return Ok(ExitCode::SUCCESS);
    }

    let settled = |now: &TunnelView| -> bool {
        let old = before.tunnels.iter().find(|t| t.name == now.name);
        let changed = old.is_none_or(|o| o.since != now.since);
        match kind {
            Kind::Stop => now.state == State::Stopped,
            Kind::Start if old.is_some_and(|o| o.state == State::Running) => {
                now.state == State::Running
            }
            Kind::Start | Kind::Restart => {
                changed && matches!(now.state, State::Running | State::Failed)
            }
        }
    };
    let deadline = Instant::now() + Duration::from_secs(a.wait);
    let progress = ui::live().then(|| Progress::new(&done.tunnels));
    let views = loop {
        let now: StatusResult = client
            .call(
                method::STATUS,
                StatusParams {
                    names: done.tunnels.clone(),
                },
            )
            .await?;
        if let Some(p) = &progress {
            p.update(&now.tunnels, &settled);
        }
        if now.tunnels.iter().all(settled) || Instant::now() >= deadline {
            break now.tunnels;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };

    let mut table = Table::new(&["NAME", "STATE", "LOCAL", "DETAIL"]);
    let mut ok = true;
    let mut results = Vec::new();
    for t in &views {
        let good = match kind {
            Kind::Stop => t.state == State::Stopped,
            _ => t.state == State::Running,
        };
        ok &= good;
        let mut d = detail(t);
        if !settled(t) {
            d = format!(
                "still {} after {}s; see `tunwarden logs {}`",
                t.state.as_str(),
                a.wait,
                t.name
            );
        }
        results.push((t.name.clone(), good, d.clone()));
        table.row(vec![
            t.name.clone(),
            ui::state(t.state),
            or_dash(t.local.join(", ")),
            d,
        ]);
    }
    // On a terminal the finished progress lines are the result; a pipe gets
    // the table.
    let drawn = progress.is_some_and(|p| p.finish(&views, &results));
    if !(drawn && std::io::stdout().is_terminal()) {
        print!("{table}");
    }
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// One live line per tunnel on stderr while `start`, `stop` or `restart`
/// waits, ending as `✓ name running 127.0.0.1:5433` or `✗ name failed ...`.
pub(super) struct Progress {
    bars: Vec<(String, indicatif::ProgressBar)>,
    width: usize,
}

impl Progress {
    pub(super) fn new(names: &[String]) -> Progress {
        let multi =
            indicatif::MultiProgress::with_draw_target(indicatif::ProgressDrawTarget::stderr());
        let style = indicatif::ProgressStyle::with_template("{spinner:.yellow} {msg}")
            .expect("a valid template")
            .tick_chars("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏ ");
        let width = names.iter().map(|n| n.len()).max().unwrap_or(0);
        let bars = names
            .iter()
            .map(|n| {
                let bar = multi.add(indicatif::ProgressBar::new_spinner());
                bar.set_style(style.clone());
                bar.set_message(format!("{n:<width$}  waiting"));
                bar.enable_steady_tick(Duration::from_millis(100));
                (n.clone(), bar)
            })
            .collect();
        Progress { bars, width }
    }

    pub(super) fn update(&self, views: &[TunnelView], settled: &dyn Fn(&TunnelView) -> bool) {
        let width = self.width;
        for (name, bar) in &self.bars {
            if let Some(t) = views.iter().find(|t| &t.name == name)
                && !settled(t)
                && t.state != State::Stopped
            {
                bar.set_message(format!(
                    "{name:<width$}  {}  {}",
                    ui::state_padded(t.state, 12),
                    ui::paint(ui::DIM, t.local.join(", "))
                ));
            }
        }
    }

    /// Ends every line. Returns true when lines were drawn.
    pub(super) fn finish(self, views: &[TunnelView], results: &[(String, bool, String)]) -> bool {
        let width = self.width;
        let done = indicatif::ProgressStyle::with_template("{msg}").expect("a valid template");
        for (name, bar) in &self.bars {
            let view = views.iter().find(|t| &t.name == name);
            let (good, detail) = results
                .iter()
                .find(|(n, _, _)| n == name)
                .map(|(_, g, d)| (*g, d.as_str()))
                .unwrap_or((false, ""));
            let mark = if good {
                ui::paint(ui::GREEN, "✓")
            } else {
                ui::paint(ui::RED, "✗")
            };
            let state = view
                .map(|t| ui::state_padded(t.state, 12))
                .unwrap_or_default();
            let local = view.map(|t| t.local.join(", ")).unwrap_or_default();
            let tail = if detail.is_empty() {
                ui::paint(ui::DIM, local)
            } else {
                format!("{}  {detail}", ui::paint(ui::DIM, local))
            };
            bar.set_style(done.clone());
            bar.finish_with_message(format!("{mark} {name:<width$}  {state}  {tail}"));
        }
        !self.bars.is_empty()
    }
}

pub(super) fn confirm(verb: &str, production: &[&str]) -> Result<(), Failure> {
    let list = production.join(", ");
    if !std::io::stdin().is_terminal() {
        return Err(Failure {
            message: format!("refusing to {verb} production tunnels ({list}) without confirmation"),
            hint: Some("pass --yes to confirm".into()),
        });
    }
    let question = format!(
        "{} belong to a production profile. {verb} anyway?",
        ui::paint(ui::YELLOW.bold(), &list)
    );
    if ui::confirm(&question)? {
        Ok(())
    } else {
        Err(format!("{verb} cancelled").into())
    }
}
