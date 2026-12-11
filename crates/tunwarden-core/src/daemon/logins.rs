//! Part of the daemon: see `mod.rs`.

use super::*;

/// The login named `name` (or used by the profile named `name`), or all logins.
pub(super) async fn login_names(ctx: &Ctx, name: Option<&str>) -> Result<Vec<String>, RpcError> {
    let config = ctx.config();
    let Some(name) = name else {
        return Ok(config.logins.iter().map(|l| l.name.clone()).collect());
    };
    if config.login(name).is_some() {
        return Ok(vec![name.to_owned()]);
    }
    if let Some(profile) = config.profile(name) {
        return match &profile.login {
            Some(login) => Ok(vec![login.clone()]),
            None => Err(RpcError::app(
                "no_login",
                format!("profile \"{name}\" has no login"),
                Some("set `login = \"NAME\"` in the profile to use one".into()),
            )),
        };
    }
    let known: Vec<&str> = config.logins.iter().map(|l| l.name.as_str()).collect();
    Err(RpcError::app(
        "unknown_login",
        format!("no login or profile named \"{name}\""),
        Some(if known.is_empty() {
            "no logins are configured; add a [[logins]] entry".into()
        } else {
            format!("configured logins: {}", known.join(", "))
        }),
    ))
}

pub(super) fn is_active(state: State) -> bool {
    matches!(
        state,
        State::Starting | State::Running | State::Unhealthy | State::Reconnecting
    )
}

/// Active tunnels that use the login `name`.
pub(super) fn active_in(ctx: &Ctx, name: &str) -> Vec<String> {
    ctx.tunnels()
        .values()
        .filter(|e| e.login.as_deref() == Some(name) && is_active(e.supervisor.status().state))
        .map(|e| e.config.name.clone())
        .collect()
}

/// Checks one login now. If it has expired, its active tunnels fail with
/// `auth expired`. An unknown result changes nothing (FR-22).
pub(super) async fn check_login(ctx: &Ctx, name: &str) -> Outcome {
    let config = ctx.config();
    let Some(login) = config.login(name) else {
        return Outcome::Unknown {
            detail: format!("no login named {name}"),
        };
    };
    let outcome = auth::check(login, &config.tools).await;
    if login.check.is_some()
        && let Some(state) = ctx.auth.lock().await.get_mut(name)
    {
        state.last = Some((outcome.clone(), now(), Instant::now()));
    }
    match &outcome {
        Outcome::Expired { .. } => {
            let tunnels = ctx.tunnels();
            for e in tunnels
                .values()
                .filter(|e| e.login.as_deref() == Some(name))
            {
                e.supervisor.send(Event::AuthExpired(format!(
                    "the {name} login has expired; run `tunwarden login {name}`"
                )));
            }
            diag(&format!("the {name} login has expired"));
        }
        Outcome::Unknown { detail } => {
            diag(&format!(
                "the check of the {name} login was inconclusive: {detail}"
            ));
        }
        Outcome::Ok => {}
    }
    outcome
}

pub(super) async fn login_views(ctx: &Ctx, names: &[String]) -> Vec<LoginView> {
    let config = ctx.config();
    let states = ctx.auth.lock().await;
    names
        .iter()
        .filter_map(|name| {
            let s = states.get(name)?;
            Some(LoginView {
                name: name.clone(),
                profiles: s.profiles.clone(),
                checkable: config.login(name).is_some_and(|l| l.check.is_some()),
                result: s
                    .last
                    .as_ref()
                    .map_or("not checked", |(o, _, _)| o.name())
                    .to_owned(),
                detail: s.last.as_ref().and_then(|(o, _, _)| o.detail()),
                checked_at: s.last.as_ref().map(|(_, at, _)| at.clone()),
                active_tunnels: active_in(ctx, name),
            })
        })
        .collect()
}
