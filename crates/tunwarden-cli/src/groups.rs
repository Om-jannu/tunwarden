//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::{print, println};

/// Stops everything running outside `group`, then starts the group.
pub(super) async fn switch(ctx: &Ctx, group: String, yes: bool, wait: u64) -> Outcome {
    let config = load(ctx)?;
    if !config.tunnels.iter().any(|t| t.groups.contains(&group)) {
        let known: Vec<String> = group_members(&config).into_iter().map(|(g, _)| g).collect();
        return Err(Failure {
            message: format!("no group named \"{group}\""),
            hint: Some(if known.is_empty() {
                "no groups are configured; see `tunwarden group add --help`".into()
            } else {
                format!("groups: {}", known.join(", "))
            }),
        });
    }
    let others: Vec<String> = match Client::connect(&ctx.state_dir, "cli").await {
        Ok(mut c) => {
            let all: StatusResult = c
                .call(method::STATUS, StatusParams { names: Vec::new() })
                .await?;
            all.tunnels
                .into_iter()
                .filter(|t| t.state != State::Stopped && !t.groups.contains(&group))
                .map(|t| t.name)
                .collect()
        }
        Err(ClientError::NotRunning) => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    if !others.is_empty() {
        println!("stopping {}", others.join(", "));
        let stop = Action {
            names: others,
            all: false,
            group: None,
            profile: None,
            yes,
            wait,
        };
        // A stop that fails reports why itself; the group is started either way.
        let _ = action(ctx, Kind::Stop, stop).await?;
    }
    let start = Action {
        names: Vec::new(),
        all: false,
        group: Some(group),
        profile: None,
        yes,
        wait,
    };
    action(ctx, Kind::Start, start).await
}

/// Groups and their tunnels, in config order.
pub(super) fn group_members(config: &Config) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for t in &config.tunnels {
        for g in &t.groups {
            match out.iter_mut().find(|(name, _)| name == g) {
                Some((_, members)) => members.push(t.name.clone()),
                None => out.push((g.clone(), vec![t.name.clone()])),
            }
        }
    }
    out
}

pub(super) fn groups(ctx: &Ctx, json: bool) -> Outcome {
    let config = load(ctx)?;
    let groups = group_members(&config);
    if json {
        let list: Vec<Value> = groups
            .iter()
            .map(|(name, tunnels)| serde_json::json!({ "name": name, "tunnels": tunnels }))
            .collect();
        print_json(&serde_json::json!({ "groups": list }));
        return Ok(ExitCode::SUCCESS);
    }
    if groups.is_empty() {
        println!("no groups; add tunnels to one with `tunwarden group add <group> <tunnel>...`");
        return Ok(ExitCode::SUCCESS);
    }
    let mut table = Table::new(&["GROUP", "TUNNELS"]);
    for (name, tunnels) in &groups {
        table.row(vec![name.clone(), tunnels.join(", ")]);
    }
    print!("{table}");
    Ok(ExitCode::SUCCESS)
}

/// The groups a tunnel has after adding it to or removing it from `group`;
/// `None` when nothing changes.
pub(super) fn regroup(current: &[String], group: &str, add: bool) -> Option<Vec<String>> {
    let has = current.iter().any(|g| g == group);
    match (add, has) {
        (true, false) => Some(current.iter().cloned().chain([group.to_owned()]).collect()),
        (false, true) => Some(current.iter().filter(|g| *g != group).cloned().collect()),
        _ => None,
    }
}

pub(super) async fn group_change(
    ctx: &Ctx,
    add: bool,
    group: String,
    names: Vec<String>,
) -> Outcome {
    let config = load(ctx)?;
    let mut changes: Vec<(String, Vec<String>)> = Vec::new();
    for name in &names {
        let t = config
            .tunnels
            .iter()
            .find(|t| &t.name == name)
            .ok_or_else(|| unknown_tunnel(&config, name))?;
        match regroup(&t.groups, &group, add) {
            Some(groups) => changes.push((name.clone(), groups)),
            None if add => println!("{name} is already in {group}"),
            None => println!("{name} is not in {group}"),
        }
    }
    if changes.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    let mut client = connect_or_start(ctx).await?;
    for (name, groups) in changes {
        let (set, unset) = if groups.is_empty() {
            (serde_json::Map::new(), vec!["groups".to_owned()])
        } else {
            let mut m = serde_json::Map::new();
            m.insert("groups".into(), Value::from(groups));
            (m, Vec::new())
        };
        let r: ConfigEditResult = client
            .call(method::CONFIG_EDIT, ConfigEditParams { name, set, unset })
            .await?;
        let verb = if add { "added to" } else { "removed from" };
        println!("{} {verb} {group}", r.tunnel);
    }
    Ok(ExitCode::SUCCESS)
}
