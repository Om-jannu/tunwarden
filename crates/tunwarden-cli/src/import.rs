//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::{eprintln, print, println};

pub(super) async fn import_cmd(ctx: &Ctx, file: Option<PathBuf>, write: bool) -> Outcome {
    let text = match &file {
        Some(path) if path.as_os_str() != "-" => std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?,
        _ => {
            if std::io::stdin().is_terminal() {
                eprintln!("Paste tunnel commands or alias lines, then press Ctrl-D:");
            }
            let mut text = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
                .map_err(|e| format!("cannot read input: {e}"))?;
            text
        }
    };
    let config = match config::load(&ctx.config) {
        Ok(c) => c,
        Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            config::parse(
                tunwarden_core::config::edit::NEW_FILE,
                &ctx.config,
                &SystemEnv,
            )
            .map_err(|e| e.to_string())?
        }
        Err(e) => return Err(load_error(ctx, e)),
    };
    let imported = tunwarden_core::import::import(&text, &config);
    for w in &imported.warnings {
        eprintln!("warning: {w}");
    }
    if imported.tunnels.is_empty() {
        return Err("no tunnel commands found in the input".to_owned().into());
    }
    if !write {
        print!("{}", imported.to_toml());
        eprintln!(
            "\nReview the entries above, then run the same command with --write to add them to {}.",
            ctx.config.display()
        );
        return Ok(ExitCode::SUCCESS);
    }
    // From a file on a terminal: choose which entries to add.
    let mut tunnels: Vec<_> = imported.tunnels.iter().collect();
    let from_file = file.as_ref().is_some_and(|f| f.as_os_str() != "-");
    if from_file && ui::interactive() {
        let width = tunnels.iter().map(|t| t.name.len()).max().unwrap_or(0);
        let items: Vec<String> = tunnels
            .iter()
            .map(|t| {
                let what = t
                    .fields
                    .get("command")
                    .or_else(|| t.fields.get("host"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let short: String = what.chars().take(60).collect();
                format!("{:<width$}  {}", t.name, ui::paint(ui::DIM, short))
            })
            .collect();
        let picked = ui::multi_select("Add which tunnels?", &items, &vec![true; items.len()])?;
        if picked.is_empty() {
            println!("nothing added");
            return Ok(ExitCode::SUCCESS);
        }
        tunnels = picked.into_iter().map(|i| tunnels[i]).collect();
    }
    let used: Vec<&str> = tunnels
        .iter()
        .filter_map(|t| t.fields.get("profile").and_then(Value::as_str))
        .collect();
    let mut client = connect_or_start(ctx).await?;
    for p in imported
        .profiles
        .iter()
        .filter(|p| used.contains(&p.name.as_str()))
    {
        let _: ConfigEditResult = client
            .call(
                method::CONFIG_ADD_ENTRY,
                ConfigAddEntryParams {
                    table: "profiles".into(),
                    name: p.name.clone(),
                    fields: p.fields.clone(),
                },
            )
            .await?;
        println!("added profile {}", p.name);
    }
    for t in tunnels {
        let _: ConfigEditResult = client
            .call(
                method::CONFIG_ADD,
                ConfigAddParams {
                    name: t.name.clone(),
                    fields: t.fields.clone(),
                },
            )
            .await?;
        println!("added tunnel {}", t.name);
    }
    Ok(ExitCode::SUCCESS)
}

pub(super) fn load_error(ctx: &Ctx, e: LoadError) -> Failure {
    match e {
        LoadError::Invalid(errors) => Failure {
            message: config_errors_message(&ctx.config, &errors),
            hint: Some(format!("fix {} first", ctx.config.display())),
        },
        other => other.to_string().into(),
    }
}
