//! Part of the command line: see `lib.rs`.

use super::*;
use anstream::{eprintln, println};

/// What `tunwarden logs --grep/--since` keeps.
pub(super) struct LogFilter {
    grep: Option<String>,
    since: Option<SystemTime>,
}

/// How many lines to read when filtering, so a filter looks past the last few.
pub(super) const FILTER_WINDOW: usize = 100_000;

impl LogFilter {
    pub(super) fn new(grep: Option<String>, since: Option<&str>) -> Result<LogFilter, Failure> {
        let since = since
            .map(|s| {
                parse_since(s, SystemTime::now()).ok_or_else(|| Failure {
                    message: format!("--since {s}: not a time"),
                    hint: Some(
                        "use 30s, 10m, 2h, 1d or an RFC 3339 time such as 2025-01-31T09:00:00Z"
                            .into(),
                    ),
                })
            })
            .transpose()?;
        Ok(LogFilter {
            grep: grep.map(|g| g.to_lowercase()),
            since,
        })
    }

    pub(super) fn active(&self) -> bool {
        self.grep.is_some() || self.since.is_some()
    }

    /// How many lines to ask for to end up with `lines` matches.
    pub(super) fn window(&self, lines: usize) -> usize {
        if self.active() { FILTER_WINDOW } else { lines }
    }

    pub(super) fn keep(&self, line: &str) -> bool {
        if let Some(g) = &self.grep
            && !line.to_lowercase().contains(g)
        {
            return false;
        }
        if let Some(since) = self.since {
            // A line without a readable time (a wrapped continuation) goes with its neighbours.
            if let Some(t) = line.get(..24).and_then(parse_timestamp) {
                return t >= since;
            }
        }
        true
    }

    /// The last `n` lines that pass.
    pub(super) fn last(&self, lines: Vec<String>, n: usize) -> Vec<String> {
        let mut kept: Vec<String> = lines.into_iter().filter(|l| self.keep(l)).collect();
        let skip = kept.len().saturating_sub(n);
        kept.drain(..skip);
        kept
    }
}

/// `30s`, `10m`, `2h`, `1d` before `now`, or an RFC 3339 time.
pub(super) fn parse_since(text: &str, now: SystemTime) -> Option<SystemTime> {
    let text = text.trim();
    if let Some(t) = parse_timestamp(text) {
        return Some(t);
    }
    let unit = text.chars().last()?;
    let secs: u64 = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86_400,
        _ => return None,
    };
    let n: u64 = text[..text.len() - 1].parse().ok()?;
    now.checked_sub(Duration::from_secs(n.checked_mul(secs)?))
}

pub(super) async fn logs(
    ctx: &Ctx,
    name: &str,
    lines: usize,
    follow: bool,
    filter: &LogFilter,
) -> Outcome {
    let mut client = match Client::connect(&ctx.state_dir, "cli").await {
        Ok(c) => c,
        Err(ClientError::NotRunning) => {
            // The log file is still there without a daemon.
            let path = ctx.state_dir.join("logs").join(format!("{name}.log"));
            let config = load(ctx)?;
            if !config.tunnels.iter().any(|t| t.name == name) {
                return Err(unknown_tunnel(&config, name));
            }
            let pretty = std::io::stdout().is_terminal();
            let all = tunwarden_core::logs::tail(&path, filter.window(lines))
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            for line in filter.last(all, lines) {
                println!("{}", log_line(&line, pretty));
            }
            if follow {
                eprintln!("note: the daemon is not running, so no new lines will appear");
            }
            return Ok(ExitCode::SUCCESS);
        }
        Err(e) => return Err(e.into()),
    };
    if follow {
        let _: Value = client
            .call(
                method::SUBSCRIBE,
                SubscribeParams {
                    topics: vec![format!("log:{name}")],
                },
            )
            .await?;
    }
    let past: LogsResult = client
        .call(
            method::LOGS_TAIL,
            LogsParams {
                name: name.into(),
                lines: filter.window(lines),
            },
        )
        .await?;
    let pretty = std::io::stdout().is_terminal();
    for line in filter.last(past.lines.clone(), lines) {
        println!("{}", log_line(&line, pretty));
    }
    if !follow {
        return Ok(ExitCode::SUCCESS);
    }
    // Lines written between subscribing and reading the tail arrive twice.
    // Lines start with a fixed-width timestamp, so text order is time order.
    let shown: std::collections::HashSet<String> = past.lines.iter().cloned().collect();
    let newest = past
        .lines
        .last()
        .map(|l| l.get(..24).unwrap_or(l).to_owned());
    loop {
        let n = client.next_notification().await?;
        if n.method != notice::LOG {
            continue;
        }
        let Ok(l) = serde_json::from_value::<LogNotice>(n.params) else {
            continue;
        };
        let older = newest
            .as_deref()
            .is_some_and(|n| l.line.get(..24).unwrap_or(&l.line) < n);
        if older || shown.contains(&l.line) || !filter.keep(&l.line) {
            continue;
        }
        println!("{}", log_line(&l.line, pretty));
        let _ = std::io::stdout().flush();
    }
}

/// A stored log line (`<RFC 3339 UTC> <source> <text>`), for a terminal: the
/// time in the local time zone and the source coloured. Unchanged otherwise,
/// so pipes get the exact stored lines.
pub(super) fn log_line(line: &str, pretty: bool) -> String {
    if !pretty {
        return line.to_owned();
    }
    let mut parts = line.splitn(3, ' ');
    let (Some(ts), Some(source), rest) = (parts.next(), parts.next(), parts.next()) else {
        return line.to_owned();
    };
    let Ok(t) = ts.parse::<jiff::Timestamp>() else {
        return line.to_owned();
    };
    let local = t.to_zoned_datetime(jiff::tz::TimeZone::system());
    let time = local.strftime("%m-%d %H:%M:%S%.3f").to_string();
    let style = match source {
        "err" => ui::YELLOW,
        "tw" => ui::CYAN,
        _ => anstyle::Style::new(),
    };
    format!(
        "{} {} {}",
        ui::paint(ui::DIM, time),
        ui::paint(style, format!("{source:<3}")),
        rest.unwrap_or_default()
    )
}
