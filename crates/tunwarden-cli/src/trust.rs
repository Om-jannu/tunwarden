//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::{eprintln, println};

/// Lets ssh ask the user to accept a host key, in this terminal. Tunwarden
/// never edits `known_hosts` itself.
pub(super) fn trust(ctx: &Ctx, target: &str) -> Outcome {
    use tunwarden_core::types::SshTarget;
    let config = config::load(&ctx.config).ok();
    let tool_paths = config.as_ref().map(|c| c.tools.clone()).unwrap_or_default();
    let ssh_target: SshTarget = match config
        .as_ref()
        .and_then(|c| c.tunnels.iter().find(|t| t.name == target))
    {
        Some(t) => match t.type_settings.ssh_target() {
            Some(s) => s.clone(),
            None => {
                return Err(Failure {
                    message: format!("{target} is a {} tunnel, not an SSH tunnel", t.kind),
                    hint: Some("pass an SSH tunnel's name or a host".into()),
                });
            }
        },
        None => SshTarget {
            host: target.to_owned(),
            user: None,
            port: None,
            jump: Vec::new(),
        },
    };
    let ssh = tunwarden_core::tools::resolve(
        &tunwarden_core::types::Program::Tool(tunwarden_core::types::Tool::Ssh),
        &tool_paths,
        &SystemEnv,
        Os::current(),
    )
    .map_err(|e| e.to_string())?
    .path;

    eprintln!(
        "Connecting to {} to check its host key. ssh asks before trusting a new key.",
        ssh_target.host
    );
    // No authentication is attempted, so no password or passphrase is asked for.
    // ssh asks its yes/no question on the terminal itself; only its error
    // output is filtered, to hide the expected "Permission denied".
    let asked = std::process::Command::new(&ssh)
        .args(trust_args(&ssh_target, "ask"))
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", ssh.display()))?;
    for line in String::from_utf8_lossy(&asked.stderr).lines() {
        if !line.contains("Permission denied") {
            eprintln!("{line}");
        }
    }

    let check = std::process::Command::new(&ssh)
        .args(trust_args(&ssh_target, "yes"))
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", ssh.display()))?;
    let err = String::from_utf8_lossy(&check.stderr);
    if err.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        return Err(Failure {
            message: format!(
                "the host key of {} has changed since it was trusted",
                ssh_target.host
            ),
            hint: Some(format!(
                "if you know why it changed, remove the old key with `ssh-keygen -R {}` and run this again",
                ssh_target.host
            )),
        });
    }
    if err.contains("Host key verification failed") {
        return Err(Failure {
            message: format!("the host key of {} is still not trusted", ssh_target.host),
            hint: Some("answer `yes` when ssh asks, after checking the fingerprint".into()),
        });
    }
    if err.contains("Could not resolve hostname")
        || err.contains("Connection refused")
        || err.contains("timed out")
    {
        let line = err
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned();
        return Err(format!("cannot reach {}: {line}", ssh_target.host).into());
    }
    println!("the host key of {} is trusted", ssh_target.host);
    Ok(ExitCode::SUCCESS)
}

/// ssh arguments that check only the host key: no authentication methods, so
/// the connection ends with "Permission denied" once the key is accepted.
pub(super) fn trust_args(t: &tunwarden_core::types::SshTarget, strict: &str) -> Vec<String> {
    let mut args = vec![
        "-o".to_owned(),
        format!("StrictHostKeyChecking={strict}"),
        "-o".into(),
        format!("BatchMode={}", if strict == "ask" { "no" } else { "yes" }),
        "-o".into(),
        "PreferredAuthentications=none".into(),
        "-o".into(),
        "ControlMaster=no".into(),
        "-o".into(),
        "ControlPath=none".into(),
        "-o".into(),
        "ConnectTimeout=15".into(),
    ];
    if let Some(p) = t.port {
        args.push("-p".into());
        args.push(p.to_string());
    }
    if let Some(u) = &t.user {
        args.push("-l".into());
        args.push(u.clone());
    }
    if !t.jump.is_empty() {
        args.push("-J".into());
        args.push(t.jump.join(","));
    }
    args.push(t.host.clone());
    args.push("true".into());
    args
}
