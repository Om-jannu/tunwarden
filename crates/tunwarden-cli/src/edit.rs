//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::println;

#[derive(Args)]
pub(super) struct Fields {
    /// Tunnel type: command (the default), ssh-local, ssh-remote or ssh-dynamic
    #[arg(long = "type", value_name = "TYPE")]
    kind: Option<String>,
    /// Profile: shared environment, production flag and login
    #[arg(long, add = ArgValueCandidates::new(complete_profiles))]
    profile: Option<String>,
    /// Group; repeat for several. Replaces the current groups when editing
    #[arg(long = "group", value_name = "GROUP")]
    groups: Vec<String>,
    /// Forward: LOCAL, LOCAL:REMOTE_PORT, LOCAL:HOST:REMOTE_PORT, or KEY=VALUE,...
    /// Repeat for several. Replaces the current forwards when editing
    #[arg(long = "forward", value_name = "SPEC")]
    forwards: Vec<String>,
    /// The command line of a command tunnel
    #[arg(long)]
    command: Option<String>,
    /// Any other field, for example host=bastion or 'jump=["j1","j2"]'
    #[arg(long = "set", value_name = "KEY=VALUE")]
    set: Vec<String>,
}

impl Fields {
    pub(super) fn to_map(&self) -> Result<serde_json::Map<String, Value>, Failure> {
        let mut m = serde_json::Map::new();
        if let Some(k) = &self.kind {
            m.insert("type".into(), Value::String(k.clone()));
        }
        if let Some(p) = &self.profile {
            m.insert("profile".into(), Value::String(p.clone()));
        }
        if !self.groups.is_empty() {
            m.insert("groups".into(), Value::from(self.groups.clone()));
        }
        if let Some(c) = &self.command {
            m.insert("command".into(), Value::String(c.clone()));
        }
        if !self.forwards.is_empty() {
            let list: Result<Vec<Value>, Failure> =
                self.forwards.iter().map(|f| forward(f)).collect();
            m.insert("forwards".into(), Value::Array(list?));
        }
        for item in &self.set {
            let (key, value) = item.split_once('=').ok_or_else(|| Failure {
                message: format!("--set {item}: expected KEY=VALUE"),
                hint: Some("for example --set host=bastion".into()),
            })?;
            m.insert(key.trim().to_owned(), value_of(value));
        }
        Ok(m)
    }
}

/// A TOML value if `text` is one (`22`, `true`, `["a", "b"]`), else a string.
pub(super) fn value_of(text: &str) -> Value {
    toml::from_str::<toml::Table>(&format!("v = {text}"))
        .ok()
        .and_then(|t| t.get("v").cloned())
        .and_then(|v| serde_json::to_value(v).ok())
        .unwrap_or_else(|| Value::String(text.to_owned()))
}

/// Parses a `--forward` spec into a forward table.
pub(super) fn forward(spec: &str) -> Result<Value, Failure> {
    let bad = || {
        Failure {
        message: format!("--forward {spec}: not a forward"),
        hint: Some("use LOCAL, LOCAL:REMOTE_PORT, LOCAL:HOST:REMOTE_PORT, or local_port=5433,remote_port=5432".into()),
    }
    };
    let mut m = serde_json::Map::new();
    if spec.contains('=') {
        for part in spec.split(',') {
            let (k, v) = part.split_once('=').ok_or_else(bad)?;
            m.insert(k.trim().to_owned(), value_of(v.trim()));
        }
        return Ok(Value::Object(m));
    }
    let port = |s: &str| s.parse::<u16>().map(Value::from).map_err(|_| bad());
    let parts: Vec<&str> = spec.split(':').collect();
    match parts[..] {
        [local] => {
            m.insert("local_port".into(), port(local)?);
        }
        [local, remote] => {
            m.insert("local_port".into(), port(local)?);
            m.insert("remote_port".into(), port(remote)?);
        }
        [local, host, remote] => {
            m.insert("local_port".into(), port(local)?);
            m.insert("remote_host".into(), Value::String(host.into()));
            m.insert("remote_port".into(), port(remote)?);
        }
        _ => return Err(bad()),
    }
    Ok(Value::Object(m))
}

pub(super) async fn add(ctx: &Ctx, name: Option<String>, fields: Fields) -> Outcome {
    let mut fields = fields.to_map()?;
    let name = match name {
        Some(n) => n,
        None if ui::interactive() => ui::input("Tunnel name", false)?.trim().to_owned(),
        None => {
            return Err(Failure {
                message: "name the new tunnel".into(),
                hint: Some("for example `tunwarden add grafana --command \"...\" --forward 3000`, or run it in a terminal to be asked".into()),
            });
        }
    };
    if fields.is_empty() && ui::interactive() {
        fields = ask_fields(ctx)?;
    }
    let mut client = connect_or_start(ctx).await?;
    let r: ConfigEditResult = client
        .call(method::CONFIG_ADD, ConfigAddParams { name, fields })
        .await?;
    println!("added {} to {}", r.tunnel, r.config_path);
    println!("start it with `tunwarden start {}`", r.tunnel);
    Ok(ExitCode::SUCCESS)
}

pub(super) async fn edit(ctx: &Ctx, name: String, fields: Fields, unset: Vec<String>) -> Outcome {
    let set = fields.to_map()?;
    if set.is_empty() && unset.is_empty() {
        return Err(Failure {
            message: "nothing to change".into(),
            hint: Some(
                "pass fields such as --set host=bastion, --forward 5433:5432 or --unset jump"
                    .into(),
            ),
        });
    }
    let mut client = connect_or_start(ctx).await?;
    let r: ConfigEditResult = client
        .call(method::CONFIG_EDIT, ConfigEditParams { name, set, unset })
        .await?;
    println!("updated {} in {}", r.tunnel, r.config_path);
    if r.restart_to_apply {
        println!(
            "it is running with its old settings; run `tunwarden restart {}` to apply",
            r.tunnel
        );
    }
    Ok(ExitCode::SUCCESS)
}

pub(super) async fn remove(ctx: &Ctx, name: String) -> Outcome {
    let mut client = connect_or_start(ctx).await?;
    let r: ConfigEditResult = client
        .call(method::CONFIG_REMOVE, ConfigRemoveParams { name })
        .await?;
    println!("removed {} from {}", r.tunnel, r.config_path);
    Ok(ExitCode::SUCCESS)
}

/// Asks for a new tunnel's fields, one at a time (`tunwarden add` on a terminal).
pub(super) fn ask_fields(ctx: &Ctx) -> Result<serde_json::Map<String, Value>, Failure> {
    let mut m = serde_json::Map::new();
    let kinds = [
        ("command", "any command that opens a local port"),
        ("ssh-local", "SSH local forward (ssh -L)"),
        ("ssh-remote", "SSH remote forward (ssh -R)"),
        ("ssh-dynamic", "SOCKS proxy over SSH (ssh -D)"),
    ];
    let items: Vec<String> = kinds
        .iter()
        .map(|(k, d)| format!("{k:<12} {}", ui::paint(ui::DIM, d)))
        .collect();
    let kind = kinds[ui::select("Type", &items)?].0;
    if kind != "command" {
        m.insert("type".into(), Value::String(kind.into()));
    }
    let list = |text: &str| -> Vec<String> {
        text.split([',', ' '])
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let forwards_prompt = match kind {
        "command" => "Local ports it opens (comma separated; empty: ready while it runs)",
        "ssh-local" => "Forwards as LOCAL:HOST:REMOTE_PORT (comma separated)",
        "ssh-remote" => "Forwards as LOCAL:REMOTE_PORT (comma separated)",
        _ => "Local SOCKS port",
    };
    match kind {
        "command" => {
            let command = ui::input("Command line", false)?;
            m.insert("command".into(), Value::String(command));
        }
        _ => {
            let host = ui::input("SSH host or alias from ~/.ssh/config", false)?;
            m.insert("host".into(), Value::String(host.trim().into()));
            let jump = list(&ui::input("Jump hosts (comma separated, optional)", true)?);
            if !jump.is_empty() {
                m.insert("jump".into(), Value::from(jump));
            }
        }
    }
    let specs = list(&ui::input(forwards_prompt, kind == "command")?);
    if !specs.is_empty() {
        let forwards: Result<Vec<Value>, Failure> = specs.iter().map(|f| forward(f)).collect();
        m.insert("forwards".into(), Value::Array(forwards?));
    }
    if let Ok(config) = config::load(&ctx.config)
        && !config.profiles.is_empty()
    {
        let mut items = vec![ui::paint(ui::DIM, "(no profile)")];
        items.extend(config.profiles.iter().map(|p| {
            let prod = if p.production {
                ui::paint(ui::YELLOW, " production")
            } else {
                String::new()
            };
            format!("{}{prod}", p.name)
        }));
        let i = ui::select("Profile", &items)?;
        if i > 0 {
            m.insert(
                "profile".into(),
                Value::String(config.profiles[i - 1].name.clone()),
            );
        }
    }
    let groups = list(&ui::input("Groups (comma separated, optional)", true)?);
    if !groups.is_empty() {
        m.insert("groups".into(), Value::from(groups));
    }
    Ok(m)
}
