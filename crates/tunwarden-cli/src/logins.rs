//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::{eprintln, print, println};

/// The login named `name`, or the login of the profile named `name`.
pub(super) fn find_login<'c>(config: &'c Config, name: &str) -> Result<&'c Login, Failure> {
    gauth::find(config, name).map_err(|e| Failure {
        message: e.message,
        hint: e.hint,
    })
}

pub(super) fn login_view(
    config: &Config,
    login: &Login,
    outcome: Option<&AuthOutcome>,
) -> LoginView {
    gauth::view(config, login, outcome)
}

/// Checks logins directly, without a daemon.
pub(super) async fn check_logins(
    config: &Config,
    name: Option<&str>,
) -> Result<AuthResult, Failure> {
    match name {
        Some(n) => {
            let l = find_login(config, n)?;
            let outcome = l
                .check
                .is_some()
                .then_some(gauth::check(l, &config.tools).await);
            Ok(AuthResult {
                logins: vec![login_view(config, l, outcome.as_ref())],
            })
        }
        None => Ok(gauth::check_all(config).await),
    }
}

/// Checks logins through the daemon if it runs (so it acts on the result),
/// otherwise directly.
pub(super) async fn auth(ctx: &Ctx, name: Option<String>, json: bool) -> Outcome {
    let config = load(ctx)?;
    let result: AuthResult = match Client::connect(&ctx.state_dir, "cli").await {
        Ok(mut c) => c.call(method::AUTH_CHECK, AuthParams { name }).await?,
        Err(ClientError::NotRunning) => check_logins(&config, name.as_deref()).await?,
        Err(e) => return Err(e.into()),
    };
    if json {
        print_json(&result);
    } else if result.logins.is_empty() {
        println!("no logins are configured");
    } else {
        let mut table = Table::new(&["LOGIN", "PROFILES", "RESULT", "DETAIL"]);
        for l in &result.logins {
            let detail = match l.result.as_str() {
                "expired" => format!(
                    "{}; run `tunwarden login {}`",
                    l.detail.clone().unwrap_or_default(),
                    l.name
                ),
                _ if !l.checkable => "no check command".into(),
                _ => l.detail.clone().unwrap_or_default(),
            };
            let result = match l.result.as_str() {
                "ok" => ui::paint(ui::GREEN, "ok"),
                "expired" => ui::paint(ui::RED, "expired"),
                "unknown" => ui::paint(ui::YELLOW, "unknown"),
                other => ui::paint(ui::DIM, other),
            };
            let checked = l
                .checked_at
                .as_deref()
                .and_then(parse_timestamp)
                .and_then(|at| SystemTime::now().duration_since(at).ok())
                .map(|d| format!(" (checked {} ago)", human_duration(d)))
                .unwrap_or_default();
            table.row(vec![
                l.name.clone(),
                or_dash(l.profiles.join(", ")),
                result,
                format!("{detail}{}", ui::paint(ui::DIM, checked)),
            ]);
        }
        print!("{table}");
    }
    let expired = result.logins.iter().any(|l| l.result == "expired");
    Ok(if expired {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// Runs the login's `login` command here in the terminal, then lets the
/// daemon check it and restart the tunnels that were waiting for it (FR-25).
pub(super) async fn login(ctx: &Ctx, name: &str) -> Outcome {
    let config = load(ctx)?;
    let login = find_login(&config, name)?;
    let Some(words) = &login.login else {
        return Err(Failure {
            message: format!("the {} login has no `login` command", login.name),
            hint: Some(format!(
                "log in with your tool, then run `tunwarden auth {}`",
                login.name
            )),
        });
    };
    let program = tunwarden_core::tools::resolve(
        &tunwarden_core::types::Program::Command(words[0].clone()),
        &config.tools,
        &SystemEnv,
        Os::current(),
    )
    .map_err(|e| e.to_string())?
    .path;

    let view = login_view(&config, login, None);
    let used_by = if view.profiles.is_empty() {
        String::new()
    } else {
        format!(" (used by {})", view.profiles.join(", "))
    };
    eprintln!(
        "Running the {} login{used_by}: {}",
        login.name,
        shell_line(words)
    );
    let status = gauth::login_command(login, &program)
        .expect("checked above")
        .stdin(std::process::Stdio::inherit())
        .status()
        .map_err(|e| format!("cannot run {}: {e}", program.display()))?;
    if !status.success() {
        return Err(Failure {
            message: format!("the login command did not finish ({status})"),
            hint: Some(format!("run `tunwarden login {}` again", login.name)),
        });
    }

    match Client::connect(&ctx.state_dir, "cli").await {
        Ok(mut c) => {
            let result: RecoveredResult = c
                .call(
                    method::AUTH_RECOVERED,
                    RecoveredParams {
                        login: login.name.clone(),
                    },
                )
                .await?;
            if result.restarted.is_empty() {
                println!("logged in; no tunnels were waiting for this login");
            } else {
                println!("logged in; restarting {}", result.restarted.join(", "));
            }
        }
        Err(ClientError::NotRunning) => match gauth::check(login, &config.tools).await {
            AuthOutcome::Ok => println!("logged in"),
            other => {
                return Err(Failure {
                    message: format!(
                        "the {} login still fails its check: {}",
                        login.name,
                        other.detail().unwrap_or_default()
                    ),
                    hint: Some(format!("run `tunwarden login {}` again", login.name)),
                });
            }
        },
        Err(e) => return Err(e.into()),
    }
    Ok(ExitCode::SUCCESS)
}

pub(super) fn shell_line(words: &[String]) -> String {
    words
        .iter()
        .map(|w| tunwarden_core::types::quote(w))
        .collect::<Vec<_>>()
        .join(" ")
}
