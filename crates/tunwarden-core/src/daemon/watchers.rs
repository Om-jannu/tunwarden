//! Part of the daemon: see `mod.rs`.

use super::*;

/// How often the config file is checked for hand edits.
pub(super) const CONFIG_POLL: Duration = Duration::from_millis(500);

/// The config text the daemon last loaded, and the file's size and
/// modification time when it was read.
pub(super) struct Loaded {
    pub(super) text: Option<String>,
    pub(super) stamp: Option<(SystemTime, u64)>,
}

impl Loaded {
    pub(super) fn new(text: Option<String>, path: &Path) -> Loaded {
        Loaded {
            text,
            stamp: stamp(path),
        }
    }
}

pub(super) fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

pub(super) fn read_config(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Reloads after a hand edit. Called with the edit lock held. An invalid file
/// keeps the current config and is reported in `status` (FR-5).
pub(super) async fn reload(ctx: &Ctx, loaded: &mut Loaded, text: Option<String>) {
    loaded.stamp = stamp(&ctx.config_path);
    if text == loaded.text {
        return;
    }
    loaded.text = text.clone();
    let Some(text) = text else {
        ctx.errors_set(vec![format!(
            "the config file {} was removed; the daemon keeps the last valid config",
            ctx.config_path.display()
        )]);
        return;
    };
    match config::parse(&text, &ctx.config_path, &crate::paths::SystemEnv) {
        Ok(new) => apply_config(ctx, new).await,
        Err(errors) => {
            diag("the edited config file is invalid; keeping the last valid config");
            ctx.errors_set(errors.0.iter().map(|e| e.to_string()).collect());
        }
    }
}

/// Watches the config file for hand edits.
pub(super) async fn config_watcher(ctx: Arc<Ctx>) {
    let mut tick = tokio::time::interval(CONFIG_POLL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let now = stamp(&ctx.config_path);
        let mut loaded = ctx.edits.lock().await;
        if now == loaded.stamp {
            continue;
        }
        match read_config(&ctx.config_path) {
            Ok(text) => reload(&ctx, &mut loaded, text).await,
            Err(e) => diag(&format!("cannot read {}: {e}", ctx.config_path.display())),
        }
    }
}

/// Checks logins that have a `check` command and active tunnels on a
/// schedule, and right away when a tunnel fails because its login expired,
/// so the other tunnels sharing that login are caught too.
/// Passes wake-ups and network changes to every tunnel (FR-19): failed
/// tunnels get fresh retries, reconnecting ones skip their backoff, and
/// running ones are checked now. After a wake, the logins in use are checked
/// right away too, because a long sleep is when a login usually expires.
pub(super) async fn system_watcher(
    ctx: Arc<Ctx>,
    mut events: mpsc::UnboundedReceiver<SystemEvent>,
) {
    while let Some(event) = events.recv().await {
        diag(&event.describe());
        for e in ctx.tunnels().values() {
            e.supervisor.send(Event::Wake);
        }
        if matches!(event, SystemEvent::Woke { .. }) {
            let due: Vec<String> = ctx
                .config()
                .logins
                .iter()
                .filter(|l| l.check.is_some() && !active_in(&ctx, &l.name).is_empty())
                .map(|l| l.name.clone())
                .collect();
            for name in due {
                check_login(&ctx, &name).await;
            }
        }
    }
}

pub(super) async fn auth_watcher(ctx: Arc<Ctx>, interval: Duration) {
    const MIN_GAP: Duration = Duration::from_secs(10);
    let mut notices = ctx.hub.tx.subscribe();
    let mut tick = tokio::time::interval(interval);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await; // the first tick is immediate; nothing is running yet
    loop {
        let due: Vec<String> = tokio::select! {
            _ = tick.tick() => {
                let config = ctx.config();
                config
                    .logins
                    .iter()
                    .filter(|l| l.check.is_some() && !active_in(&ctx, &l.name).is_empty())
                    .map(|l| l.name.clone())
                    .collect()
            }
            notice = notices.recv() => match notice {
                Ok(Notice::State(s)) if s.state == State::Failed && s.reason == Some(FailureReason::AuthExpired) => {
                    let login = ctx.tunnels().get(&s.name).and_then(|e| e.login.clone());
                    let Some(login) = login else { continue };
                    let recent = ctx
                        .auth
                        .lock()
                        .await
                        .get(&login)
                        .and_then(|st| st.last.as_ref())
                        .is_some_and(|(_, _, at)| at.elapsed() < MIN_GAP);
                    let checkable = ctx.config().login(&login).is_some_and(|l| l.check.is_some());
                    if recent || !checkable { continue }
                    vec![login]
                }
                Err(broadcast::error::RecvError::Closed) => return,
                _ => continue,
            },
        };
        for name in due {
            check_login(&ctx, &name).await;
        }
    }
}
