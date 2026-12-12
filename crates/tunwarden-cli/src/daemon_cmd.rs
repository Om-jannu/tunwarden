//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::{eprintln, println};

pub(super) fn autostart_command(ctx: &Ctx, cmd: AutostartCommand) -> Outcome {
    use tunwarden_core::autostart;
    match cmd {
        AutostartCommand::Enable => {
            let exe =
                std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
            let entry = autostart::Entry {
                exe,
                config: ctx.config.clone(),
                state_dir_override: std::env::var_os(paths::STATE_DIR_ENV)
                    .filter(|v| !v.is_empty())
                    .map(|_| ctx.state_dir.clone()),
                log: ctx.state_dir.join("daemon.log"),
                path: std::env::var_os("PATH").filter(|_| Os::current() != Os::Windows),
                app: false,
            };
            let done = autostart::enable(&entry, &SystemEnv).map_err(|e| e.to_string())?;
            println!("autostart enabled: {}", done.location);
            println!("at login it runs: {}", done.command);
            if entry.path.is_some() {
                println!("it uses the PATH of this shell, so the daemon finds the same tools");
            }
            for note in &done.notes {
                println!("note: {note}");
            }
            if let Some(w) = &done.warning {
                eprintln!("warning: {w}");
            }
            Ok(ExitCode::SUCCESS)
        }
        AutostartCommand::Disable => {
            match autostart::disable(&SystemEnv).map_err(|e| e.to_string())? {
                Some(location) => {
                    println!("autostart disabled; removed {location}");
                    println!("the daemon running now is not changed");
                }
                None => println!("autostart was not enabled"),
            }
            Ok(ExitCode::SUCCESS)
        }
        AutostartCommand::Status => {
            let s = autostart::status(&SystemEnv).map_err(|e| e.to_string())?;
            if !s.enabled {
                println!("autostart is not enabled");
                println!("hint: run `tunwarden autostart enable` to start the daemon at login");
                return Ok(ExitCode::from(EXIT_NOT_RUNNING));
            }
            println!("autostart is enabled: {}", s.location);
            if let Some(exe) = &s.exe {
                println!("it starts {}", exe.display());
            }
            match s.problem {
                Some(problem) => Err(problem.into()),
                None => Ok(ExitCode::SUCCESS),
            }
        }
    }
}

pub(super) async fn daemon_command(ctx: &Ctx, cmd: DaemonCommand) -> Outcome {
    match cmd {
        DaemonCommand::Run => {
            let opts = daemon::Options {
                config_path: ctx.config.clone(),
                state_dir: ctx.state_dir.clone(),
                handle_signals: true,
                auth_interval: None,
                require_token: None,
                system_events: None,
            };
            match daemon::run(opts).await {
                Ok(()) => Ok(ExitCode::SUCCESS),
                Err(e @ DaemonError::AlreadyRunning(_)) => Err(Failure {
                    message: e.to_string(),
                    hint: Some("use `tunwarden daemon status`".into()),
                }),
                Err(e) => Err(e.to_string().into()),
            }
        }
        DaemonCommand::Start => {
            let client = connect_or_start(ctx).await?;
            let h = client.hello();
            println!(
                "daemon running (PID {}, version {})",
                h.pid, h.daemon_version
            );
            Ok(ExitCode::SUCCESS)
        }
        DaemonCommand::Stop { keep } => {
            if stop_daemon(ctx, keep).await? {
                let extra = if keep {
                    "; running tunnels will be restored on the next start"
                } else {
                    ""
                };
                println!("daemon stopped{extra}");
            } else {
                println!("daemon is not running");
            }
            Ok(ExitCode::SUCCESS)
        }
        DaemonCommand::Restart => {
            stop_daemon(ctx, true).await?;
            let client = connect_or_start(ctx).await?;
            println!("daemon restarted (PID {})", client.hello().pid);
            Ok(ExitCode::SUCCESS)
        }
        DaemonCommand::Status => match Client::connect(&ctx.state_dir, "cli").await {
            Ok(client) => {
                let h = client.hello();
                println!("daemon running");
                println!("  PID:       {}", h.pid);
                println!(
                    "  version:   {} (protocol {})",
                    h.daemon_version, h.protocol
                );
                println!("  config:    {}", h.config_path);
                println!("  state dir: {}", h.state_dir);
                Ok(ExitCode::SUCCESS)
            }
            Err(ClientError::NotRunning) => {
                println!("daemon is not running");
                Ok(ExitCode::from(EXIT_NOT_RUNNING))
            }
            Err(e) => Err(e.into()),
        },
    }
}

/// Asks the daemon to stop and waits until it is gone. `false` if it was not running.
pub(super) async fn stop_daemon(ctx: &Ctx, keep: bool) -> Result<bool, Failure> {
    // An older daemon is the usual reason to stop one: reach it too.
    let mut client = match Client::connect_any_version(&ctx.state_dir, "cli").await {
        Ok(c) => c,
        Err(ClientError::NotRunning) => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let _: Value = client
        .call(method::SHUTDOWN, ShutdownParams { keep })
        .await?;
    drop(client);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match Client::connect_any_version(&ctx.state_dir, "cli").await {
            Err(ClientError::NotRunning) => return Ok(true),
            _ if Instant::now() > deadline => {
                return Err("the daemon did not stop within 30 seconds"
                    .to_owned()
                    .into());
            }
            _ => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}
