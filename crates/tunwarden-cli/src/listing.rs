//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::{eprintln, print, println};

pub(super) fn config_path(ctx: &Ctx, tunnel: Option<String>) -> Outcome {
    let Some(name) = tunnel else {
        println!("{}", ctx.config.display());
        return Ok(ExitCode::SUCCESS);
    };
    let text = std::fs::read_to_string(&ctx.config)
        .map_err(|e| Failure::from(format!("cannot read {}: {e}", ctx.config.display())))?;
    match config::tunnel_position(&text, &name) {
        Some(p) => {
            println!("{}:{}", ctx.config.display(), p.line);
            Ok(ExitCode::SUCCESS)
        }
        None => Err(unknown_tunnel(&load(ctx)?, &name)),
    }
}

/// When each tunnel was last seen starting, from the daemon's activity log.
/// `None` if no daemon is running.
pub(super) async fn last_started(
    ctx: &Ctx,
) -> Result<Option<std::collections::HashMap<String, String>>, Failure> {
    let mut client = match Client::connect(&ctx.state_dir, "cli").await {
        Ok(c) => c,
        Err(ClientError::NotRunning) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let r: tunwarden_core::proto::ActivityResult = client
        .call(
            method::ACTIVITY,
            tunwarden_core::proto::ActivityParams { limit: 500 },
        )
        .await?;
    let mut last = std::collections::HashMap::new();
    for e in r.events {
        if e.to == State::Starting {
            // Events are oldest first, so a later one replaces an earlier one.
            last.insert(e.tunnel, e.time);
        }
    }
    Ok(Some(last))
}

/// `tunnels` in the order `sort` asks for. Ties and unknowns keep config order.
pub(super) fn sort_tunnels(
    tunnels: &mut [TunnelInfo],
    sort: ListSort,
    started: &std::collections::HashMap<String, String>,
) {
    match sort {
        ListSort::Config => {}
        ListSort::Name => tunnels.sort_by_key(|t| t.name.to_lowercase()),
        // Times are fixed-width RFC 3339 text, so text order is time order.
        ListSort::Recent => tunnels.sort_by(|a, b| started.get(&b.name).cmp(&started.get(&a.name))),
    }
}

pub(super) async fn list(ctx: &Ctx, json: bool, sort: ListSort) -> Outcome {
    let config = load(ctx)?;
    let mut tunnels: Vec<TunnelInfo> = config
        .tunnels
        .iter()
        .map(|t| tunnel_info(&config, t))
        .collect();
    let started = if sort == ListSort::Recent {
        match last_started(ctx).await? {
            Some(s) => s,
            None => {
                eprintln!(
                    "note: the daemon is not running, so there is no start history; showing config order"
                );
                Default::default()
            }
        }
    } else {
        Default::default()
    };
    sort_tunnels(&mut tunnels, sort, &started);
    if json {
        print_json(&ListResult { tunnels });
        return Ok(ExitCode::SUCCESS);
    }
    if tunnels.is_empty() {
        println!("no tunnels configured in {}", ctx.config.display());
        return Ok(ExitCode::SUCCESS);
    }
    let mut table = Table::new(&["NAME", "TYPE", "PROFILE", "LOCAL", "GROUPS"]);
    for t in &tunnels {
        let profile = match (&t.profile, t.production) {
            (Some(p), true) => format!("{p} (production)"),
            (Some(p), false) => p.clone(),
            (None, _) => "-".into(),
        };
        table.row(vec![
            t.name.clone(),
            t.kind.clone(),
            profile,
            or_dash(t.local.join(", ")),
            or_dash(t.groups.join(", ")),
        ]);
    }
    print!("{table}");
    Ok(ExitCode::SUCCESS)
}

pub(super) fn show_command(ctx: &Ctx, name: &str) -> Outcome {
    let config = load(ctx)?;
    let t = config
        .tunnels
        .iter()
        .find(|t| t.name == name)
        .ok_or_else(|| unknown_tunnel(&config, name))?;
    println!("{}", tunnel_info(&config, t).command);
    Ok(ExitCode::SUCCESS)
}

pub(super) fn validate(ctx: &Ctx) -> Outcome {
    let config = load(ctx)?;
    println!(
        "{} is valid: {} tunnels, {} profiles, {} logins",
        ctx.config.display(),
        config.tunnels.len(),
        config.profiles.len(),
        config.logins.len()
    );
    Ok(ExitCode::SUCCESS)
}
