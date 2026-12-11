//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::println;

/// The doctor report and the end of each tunnel's log, as one text file.
pub(super) fn write_bundle(
    ctx: &Ctx,
    report: &tunwarden_core::doctor::Report,
    path: &std::path::Path,
) -> Result<(), Failure> {
    let mut out = format!(
        "tunwarden {} on {}\nconfig: {}\n\n== doctor ==\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        ctx.config.display()
    );
    for row in &report.rows {
        out.push_str(&format!(
            "{:?} [{}] {}: {}\n",
            row.mark, row.section, row.item, row.detail
        ));
    }
    if let Ok(config) = config::load(&ctx.config) {
        for t in &config.tunnels {
            let log = ctx.state_dir.join("logs").join(format!("{}.log", t.name));
            out.push_str(&format!("\n== log: {} (last 200 lines) ==\n", t.name));
            match tunwarden_core::logs::tail(&log, 200) {
                Ok(lines) => {
                    for l in lines {
                        out.push_str(&l);
                        out.push('\n');
                    }
                }
                Err(e) => out.push_str(&format!("cannot read the log: {e}\n")),
            }
        }
    }
    std::fs::write(path, out)
        .map_err(|e| Failure::from(format!("cannot write {}: {e}", path.display())))
}

pub(super) fn print_report(report: &tunwarden_core::doctor::Report) -> bool {
    let mut section = "";
    for row in &report.rows {
        if row.section != section {
            if !section.is_empty() {
                println!();
            }
            println!("{}", ui::paint(ui::BOLD, &row.section));
            section = &row.section;
        }
        let (label, style) = match row.mark {
            Mark::Ok => ("ok", ui::GREEN),
            Mark::Warning => ("warning", ui::YELLOW),
            Mark::Problem => ("problem", ui::RED),
        };
        let line = format!(
            "  {} {:<24} {}",
            ui::paint(style, format!("{label:<8}")),
            row.item,
            row.detail
        );
        println!("{}", line.trim_end());
    }
    report.has_problems()
}

pub(super) async fn doctor(ctx: &Ctx, bundle: Option<PathBuf>) -> Outcome {
    let exe = std::env::current_exe().ok();
    let report =
        tunwarden_core::doctor::run(&ctx.config, &ctx.state_dir, "cli", exe.as_deref()).await;
    let problems = print_report(&report);
    println!();
    if let Some(path) = bundle {
        write_bundle(ctx, &report, &path)?;
        println!(
            "wrote {}; it is not redacted, so read it before you share it",
            path.display()
        );
        println!();
    }
    if problems {
        println!("Something needs fixing: see the problems above.");
        Ok(ExitCode::FAILURE)
    } else {
        println!("All clear.");
        Ok(ExitCode::SUCCESS)
    }
}
