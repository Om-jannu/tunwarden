//! Part of the daemon: see `mod.rs`.

use super::*;

/// Whether anything that affects how `t` runs differs between two configs:
/// its own fields, its profile, its profile's login, or the tool paths.
pub(super) fn tunnel_changed(
    t: &TunnelConfig,
    old_cfg: &Config,
    old: &TunnelConfig,
    new_cfg: &Config,
) -> bool {
    let context = |c: &Config, t: &TunnelConfig| {
        let (p, l) = c.context_of(t);
        (p.cloned(), l.cloned())
    };
    old != t || context(old_cfg, old) != context(new_cfg, t) || old_cfg.tools != new_cfg.tools
}

/// Switches the daemon to `new` (design 3.4). Added tunnels start stopped,
/// removed ones are stopped, and changed ones get their new settings at once
/// when stopped or on the next restart when running ("restart to apply").
pub(super) async fn apply_config(ctx: &Ctx, new: Config) {
    let old = ctx.config();
    let mut removed = Vec::new();
    let mut summary = Vec::new();
    let mut confirmations = Vec::new();
    {
        let mut tunnels = ctx.tunnels();
        let gone: Vec<String> = tunnels
            .keys()
            .filter(|n| !new.tunnels.iter().any(|t| &t.name == *n))
            .cloned()
            .collect();
        for name in gone {
            if let Some(e) = tunnels.remove(&name) {
                summary.push(format!("removed {name}"));
                removed.push(e);
            }
        }
        for t in &new.tunnels {
            match tunnels.get_mut(&t.name) {
                None => {
                    summary.push(format!("added {}", t.name));
                    tunnels.insert(t.name.clone(), new_entry(t, &new, &ctx.prober, &ctx.hub));
                }
                Some(e) if tunnel_changed(t, &old, &e.config, &new) => {
                    summary.push(format!("changed {}", t.name));
                    let fresh = new_entry_parts(t, &new);
                    confirmations.push(e.supervisor.update_confirmed(fresh.0));
                    e.config = t.clone();
                    e.production = fresh.1;
                    e.login = fresh.2;
                }
                Some(_) => {}
            }
        }
    }
    for c in confirmations {
        let _ = c.await;
    }
    *ctx.config.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(new.clone());
    ctx.errors_set(Vec::new());

    // Logins: keep what is known about logins that still exist.
    {
        let mut auth_states = ctx.auth.lock().await;
        let fresh = login_states(&new, &mut auth_states);
        *auth_states = fresh;
    }

    for e in removed {
        let name = e.config.name.clone();
        ctx.hub.persister.record_log(
            &name,
            LogSource::Tunwarden,
            "removed from the config; stopping",
        );
        e.supervisor.shutdown().await;
        let _ = ctx.hub.persister.state.remove(&name);
        ctx.hub.persister.logs.close(&name);
    }
    if !summary.is_empty() {
        diag(&format!("config reloaded: {}", summary.join(", ")));
    }
}

/// The spec, production flag and login name of `t` in `config`.
pub(super) fn new_entry_parts(t: &TunnelConfig, config: &Config) -> (Spec, bool, Option<String>) {
    let (profile, login) = config.context_of(t);
    (
        Spec::new(t, config),
        profile.is_some_and(|p| p.production),
        login.map(|l| l.name.clone()),
    )
}

pub(super) enum EditOp {
    Add(String, serde_json::Map<String, Value>),
    Edit(String, serde_json::Map<String, Value>, Vec<String>),
    Remove(String),
    EditEntry(String, String, serde_json::Map<String, Value>, Vec<String>),
    RemoveEntry(String, String),
    AddEntry(String, String, serde_json::Map<String, Value>),
}

/// Applies a tool edit (design 3.3): reload hand edits first, edit the text,
/// validate it, write it atomically, then switch to it.
pub(super) async fn edit_config(ctx: &Ctx, op: EditOp) -> Result<Value, RpcError> {
    use crate::config::edit;
    let mut loaded = ctx.edits.lock().await;
    let current = read_config(&ctx.config_path).map_err(|e| {
        RpcError::app(
            "io",
            format!("cannot read {}: {e}", ctx.config_path.display()),
            None,
        )
    })?;
    if current != loaded.text {
        reload(ctx, &mut loaded, current.clone()).await;
    }
    let errors = ctx.errors();
    if !errors.is_empty() && current.is_some() {
        return Err(RpcError::app(
            "invalid_config",
            format!(
                "the config file has problems, so it cannot be edited:\n{}",
                errors.join("\n")
            ),
            Some(format!("fix {} first", ctx.config_path.display())),
        ));
    }
    let text = current.clone().unwrap_or_else(|| edit::NEW_FILE.to_owned());
    let mut doc =
        edit::parse(&text).map_err(|e| RpcError::app("invalid_config", e.to_string(), None))?;
    let (name, verb) = match &op {
        EditOp::Add(name, fields) => {
            edit::add_tunnel(&mut doc, name, fields).map_err(edit_error)?;
            (name.clone(), "added")
        }
        EditOp::Edit(name, set, unset) => {
            edit::edit_tunnel(&mut doc, name, set, unset).map_err(edit_error)?;
            (name.clone(), "updated")
        }
        EditOp::Remove(name) => {
            edit::remove_tunnel(&mut doc, name).map_err(edit_error)?;
            (name.clone(), "removed")
        }
        EditOp::AddEntry(table, name, fields) => {
            edit::add_entry(&mut doc, table, name, fields).map_err(edit_error)?;
            (name.clone(), "added")
        }
        EditOp::EditEntry(table, name, set, unset) => {
            edit::edit_entry(&mut doc, table, name, set, unset).map_err(edit_error)?;
            (name.clone(), "updated")
        }
        EditOp::RemoveEntry(table, name) => {
            edit::remove_entry(&mut doc, table, name).map_err(edit_error)?;
            (name.clone(), "removed")
        }
    };
    let new_text = doc.to_string();
    let new =
        config::parse(&new_text, &ctx.config_path, &crate::paths::SystemEnv).map_err(|errors| {
            RpcError::app(
                "invalid_config",
                format!(
                    "the change would make the config invalid, so nothing was written:\n{}",
                    errors
                        .0
                        .iter()
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                None,
            )
        })?;
    if let Some(dir) = ctx.config_path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| {
            RpcError::app("io", format!("cannot create {}: {e}", dir.display()), None)
        })?;
    }
    crate::fsutil::write_atomic(&ctx.config_path, new_text.as_bytes()).map_err(|e| {
        RpcError::app(
            "io",
            format!("cannot write {}: {e}", ctx.config_path.display()),
            None,
        )
    })?;
    loaded.text = Some(new_text);
    loaded.stamp = stamp(&ctx.config_path);
    apply_config(ctx, new).await;

    // The supervisor gets the new settings asynchronously, so decide from
    // the state: an updated tunnel that is running needs a restart.
    let running = ctx
        .tunnels()
        .get(&name)
        .is_some_and(|e| is_active(e.supervisor.status().state));
    to_value(ConfigEditResult {
        tunnel: name,
        change: verb.to_owned(),
        config_path: ctx.config_path.display().to_string(),
        restart_to_apply: verb == "updated" && running,
    })
}

/// Only `[[logins]]` and `[[profiles]]` are edited as entries.
pub(super) fn entry_table(table: &str) -> Result<(), RpcError> {
    if matches!(table, "logins" | "profiles") {
        Ok(())
    } else {
        Err(RpcError::app(
            "invalid_edit",
            format!("cannot edit `{table}` entries; use logins or profiles"),
            None,
        ))
    }
}

pub(super) fn edit_error(e: crate::config::edit::EditError) -> RpcError {
    use crate::config::edit::EditError;
    let code = match e {
        EditError::UnknownTunnel(_) => "unknown_tunnel",
        EditError::Unknown("profile", _) => "unknown_profile",
        EditError::Unknown(..) => "unknown_login",
        EditError::InUse(..) => "in_use",
        EditError::Exists(..) => "already_exists",
        _ => "invalid_edit",
    };
    RpcError::app(code, e.to_string(), None)
}
