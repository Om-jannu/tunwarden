//! System tests for the daemon, the protocol and the client (design 5,
//! PRD FR-37, FR-38, FR-52, FR-53, FR-15, AC-6).

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tunwarden_core::client::{Client, ClientError, Launcher};
use tunwarden_core::daemon::{self, DaemonError};
use tunwarden_core::ipc;
use tunwarden_core::proto::*;
use tunwarden_core::state::Desired;
use tunwarden_core::supervisor::State;

const FAKE: &str = env!("CARGO_BIN_EXE_fake-tunnel");
const TEST_DAEMON: &str = env!("CARGO_BIN_EXE_tw-test-daemon");

/// Port tests take turns, so a port freed by one test is not grabbed by another.
static PORTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Setup {
    _dir: tempfile::TempDir,
    config: PathBuf,
    state: PathBuf,
}

/// `N` different free ports. All listeners stay open until every port is
/// picked: Windows hands a just-closed port out again at once.
fn free_ports<const N: usize>() -> [u16; N] {
    let held: Vec<TcpListener> = (0..N)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    std::array::from_fn(|i| held[i].local_addr().unwrap().port())
}

/// A config with two listening fake tunnels, `a` (group `daily`) and `b`.
fn setup(extra_args: &str) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let [pa, pb] = free_ports();
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "version = 1\n\
             [[tunnels]]\nname = \"a\"\ngroups = [\"daily\"]\ncommand = ''''{FAKE}' --listen 127.0.0.1:{pa} {extra_args}'''\nforwards = [{{ local_port = {pa} }}]\n\
             [[tunnels]]\nname = \"b\"\ncommand = ''''{FAKE}' --listen 127.0.0.1:{pb} {extra_args}'''\nforwards = [{{ local_port = {pb} }}]\n"
        ),
    )
    .unwrap();
    let state = dir.path().join("state");
    Setup {
        _dir: dir,
        config,
        state,
    }
}

fn in_process(s: &Setup) -> tokio::task::JoinHandle<Result<(), DaemonError>> {
    let opts = daemon::Options {
        config_path: s.config.clone(),
        state_dir: s.state.clone(),
        handle_signals: false,
        auth_interval: None,
        require_token: None,
        system_events: None,
    };
    tokio::spawn(daemon::run(opts))
}

async fn connect(state: &Path) -> Client {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match Client::connect(state, "test").await {
            Ok(c) => return c,
            Err(ClientError::NotRunning) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(e) => panic!("cannot connect: {e}"),
        }
    }
}

async fn status(c: &mut Client) -> StatusResult {
    c.call(method::STATUS, json!({})).await.unwrap()
}

async fn wait_states(
    c: &mut Client,
    what: &str,
    f: impl Fn(&[TunnelView]) -> bool,
) -> Vec<TunnelView> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let s = status(c).await;
        if f(&s.tunnels) {
            return s.tunnels;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: {:#?}",
            s.tunnels
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn all_in(state: State) -> impl Fn(&[TunnelView]) -> bool {
    move |ts| ts.iter().all(|t| t.state == state)
}

async fn shutdown(c: &mut Client, keep: bool) {
    let _: Value = c
        .call(method::SHUTDOWN, ShutdownParams { keep })
        .await
        .unwrap();
}

#[tokio::test]
async fn lifecycle_over_the_protocol() {
    let _turn = PORTS.lock().await;
    let s = setup("");
    let daemon = in_process(&s);
    let mut c = connect(&s.state).await;

    let hello = c.hello().clone();
    assert_eq!(hello.protocol, PROTOCOL);
    assert_eq!(hello.pid, std::process::id(), "in-process daemon");
    assert_eq!(hello.config_path, s.config.display().to_string());

    let st = status(&mut c).await;
    assert!(st.config_errors.is_empty() && st.notes.is_empty(), "{st:?}");
    assert_eq!(
        st.tunnels
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert!(
        st.tunnels
            .iter()
            .all(|t| t.state == State::Stopped && t.desired == Desired::Stopped)
    );

    let list: ListResult = c.call(method::LIST, json!({})).await.unwrap();
    assert!(
        list.tunnels[0].command.contains("--listen 127.0.0.1:"),
        "{:?}",
        list.tunnels[0]
    );

    // AC-1: one command starts everything.
    let started: ActionResult = c
        .call(
            method::START,
            Selector {
                all: true,
                ..Selector::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(started.tunnels, ["a", "b"]);
    let running = wait_states(&mut c, "both running", all_in(State::Running)).await;
    assert!(
        running
            .iter()
            .all(|t| t.pid.is_some() && t.desired == Desired::Running)
    );

    // Selectors.
    let stopped: ActionResult = c
        .call(
            method::STOP,
            Selector {
                group: Some("daily".into()),
                ..Selector::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(stopped.tunnels, ["a"]);
    wait_states(&mut c, "a stopped", |ts| {
        ts[0].state == State::Stopped && ts[1].state == State::Running
    })
    .await;

    let logs: LogsResult = c
        .call(
            method::LOGS_TAIL,
            LogsParams {
                name: "a".into(),
                lines: 50,
            },
        )
        .await
        .unwrap();
    assert!(
        logs.lines.iter().any(|l| l.contains(" tw started PID ")),
        "{:?}",
        logs.lines
    );
    let activity: ActivityResult = c
        .call(method::ACTIVITY, ActivityParams { limit: 50 })
        .await
        .unwrap();
    assert!(
        activity
            .events
            .iter()
            .any(|e| e.tunnel == "a" && e.to == State::Stopped)
    );

    // Errors carry a stable code and a hint.
    let e = c
        .call::<_, ActionResult>(
            method::START,
            Selector {
                names: vec!["nope".into()],
                ..Selector::default()
            },
        )
        .await
        .unwrap_err();
    let ClientError::Rpc(e) = e else {
        panic!("{e}")
    };
    assert_eq!(e.kind(), Some("unknown_tunnel"));
    assert_eq!(e.hint(), Some("configured tunnels: a, b"));
    let e = c
        .call::<_, ActionResult>(method::START, Selector::default())
        .await
        .unwrap_err();
    assert!(
        matches!(e, ClientError::Rpc(ref r) if r.kind() == Some("no_selection")),
        "{e}"
    );
    let e = c
        .call::<_, Value>("no.such.method", json!({}))
        .await
        .unwrap_err();
    assert!(
        matches!(e, ClientError::Rpc(ref r) if r.code == RPC_UNKNOWN_METHOD),
        "{e}"
    );

    shutdown(&mut c, false).await;
    daemon.await.unwrap().unwrap();

    // A clean stop without --keep records nothing to restore.
    let saved: Value =
        serde_json::from_slice(&std::fs::read(s.state.join("state.json")).unwrap()).unwrap();
    assert_eq!(saved["daemon"], Value::Null);
    assert_eq!(saved["tunnels"]["b"]["desired"], "stopped");
    assert_eq!(saved["tunnels"]["b"]["state"], "stopped");
    assert!(matches!(
        Client::connect(&s.state, "test").await,
        Err(ClientError::NotRunning)
    ));
}

#[tokio::test]
async fn subscribers_get_state_changes_and_log_lines() {
    let _turn = PORTS.lock().await;
    let s = setup("--print-stdout hello-from-a");
    let daemon = in_process(&s);
    let mut watcher = connect(&s.state).await;
    let _: Value = watcher
        .call(
            method::SUBSCRIBE,
            SubscribeParams {
                topics: vec!["tunnels".into(), "activity".into(), "log:a".into()],
            },
        )
        .await
        .unwrap();
    let mut control = connect(&s.state).await;
    let _: ActionResult = control
        .call(
            method::START,
            Selector {
                names: vec!["a".into()],
                ..Selector::default()
            },
        )
        .await
        .unwrap();

    let (mut saw_running, mut saw_activity, mut saw_log) = (false, false, false);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !(saw_running && saw_activity && saw_log) {
        assert!(
            Instant::now() < deadline,
            "running {saw_running}, activity {saw_activity}, log {saw_log}"
        );
        let n = tokio::time::timeout(Duration::from_secs(10), watcher.next_notification())
            .await
            .unwrap()
            .unwrap();
        match n.method.as_str() {
            notice::TUNNEL_STATE => {
                let v: TunnelView = serde_json::from_value(n.params).unwrap();
                assert_eq!(v.name, "a", "b was not started");
                saw_running |= v.state == State::Running;
            }
            notice::ACTIVITY => saw_activity = true,
            notice::LOG => {
                let l: LogNotice = serde_json::from_value(n.params).unwrap();
                saw_log |= l.line.ends_with(" out hello-from-a");
            }
            other => panic!("unexpected notification {other}"),
        }
    }
    shutdown(&mut control, false).await;
    daemon.await.unwrap().unwrap();
}

#[tokio::test]
async fn handshake_and_version_mismatch() {
    // FR-53
    let s = setup("");
    let daemon = in_process(&s);
    let mut c = connect(&s.state).await; // waits until it listens

    let raw = ipc::connect(&ipc::endpoint(&s.state)).await.unwrap();
    let (read, mut write) = tokio::io::split(raw);
    let mut lines = BufReader::new(read).lines();
    let mut ask = async |req: Value| -> Value {
        write
            .write_all(format!("{req}\n").as_bytes())
            .await
            .unwrap();
        serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap()
    };

    let r = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "status"})).await;
    assert_eq!(r["error"]["data"]["code"], "handshake_required");

    let r = ask(json!({"jsonrpc": "2.0", "id": 2, "method": "hello", "params": {"protocol": 99, "client": "app", "version": "9.0.0"}})).await;
    assert_eq!(r["error"]["code"], RPC_PROTOCOL_MISMATCH);
    assert_eq!(r["error"]["data"]["code"], "protocol_mismatch");
    assert_eq!(
        r["error"]["data"]["hint"],
        "run `tunwarden daemon restart` to start the installed version"
    );
    assert!(r["error"]["message"].as_str().unwrap().contains(&format!(
        "speaks protocol {PROTOCOL}, but this app (Tunwarden 9.0.0) speaks protocol 99"
    )));

    let r = ask(json!("not a request")).await;
    assert_eq!(r["error"]["code"], RPC_PARSE_ERROR);

    shutdown(&mut c, false).await;
    daemon.await.unwrap().unwrap();
}

#[tokio::test]
async fn only_one_daemon_per_state_dir() {
    let s = setup("");
    let first = in_process(&s);
    let mut c = connect(&s.state).await;
    let second = in_process(&s).await.unwrap();
    assert!(
        matches!(second, Err(DaemonError::AlreadyRunning(_))),
        "{second:?}"
    );
    shutdown(&mut c, false).await;
    first.await.unwrap().unwrap();
}

#[tokio::test]
async fn an_invalid_config_is_reported_not_fatal() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        "version = 1\n[[tunnels]]\nname = \"bad name\"\ncommand = \"x\"\n",
    )
    .unwrap();
    let s = Setup {
        config,
        state: dir.path().join("state"),
        _dir: dir,
    };
    let daemon = in_process(&s);
    let mut c = connect(&s.state).await;
    let st = status(&mut c).await;
    assert!(st.tunnels.is_empty());
    assert_eq!(st.config_errors.len(), 1);
    assert!(
        st.config_errors[0].contains("tunnels[0].name: tunnel name \"bad name\" contains ' '"),
        "{:?}",
        st.config_errors
    );
    shutdown(&mut c, false).await;
    daemon.await.unwrap().unwrap();

    std::fs::remove_file(&s.config).unwrap();
    let daemon = in_process(&s);
    let mut c = connect(&s.state).await;
    let st = status(&mut c).await;
    assert!(
        st.config_errors[0].contains("run `tunwarden init`"),
        "{:?}",
        st.config_errors
    );
    shutdown(&mut c, false).await;
    daemon.await.unwrap().unwrap();
}

fn launcher(s: &Setup) -> Launcher {
    Launcher {
        program: TEST_DAEMON.into(),
        args: vec!["--config".into(), s.config.clone().into_os_string()],
    }
}

#[tokio::test]
async fn starts_on_demand_and_keep_restores_tunnels() {
    // FR-15: `stop --keep` restores, a plain stop does not.
    let _turn = PORTS.lock().await;
    let s = setup("");
    let mut c = Client::connect_or_start(&s.state, "test", &launcher(&s))
        .await
        .unwrap();
    let first_pid = c.hello().pid;
    assert_ne!(first_pid, std::process::id(), "a separate daemon process");
    let _: ActionResult = c
        .call(
            method::START,
            Selector {
                names: vec!["a".into()],
                ..Selector::default()
            },
        )
        .await
        .unwrap();
    wait_states(&mut c, "a running", |ts| ts[0].state == State::Running).await;

    shutdown(&mut c, true).await;
    drop(c);
    let mut c = start_again(&s).await;
    let ts = wait_states(&mut c, "a restored", |ts| ts[0].state == State::Running).await;
    assert_eq!(ts[1].state, State::Stopped, "b was never started");
    assert_eq!(ts[0].note, None, "a clean --keep restart needs no note");

    shutdown(&mut c, false).await;
    drop(c);
    let mut c = start_again(&s).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        all_in(State::Stopped)(&status(&mut c).await.tunnels),
        "nothing restored after a plain stop"
    );
    shutdown(&mut c, false).await;
    assert!(
        std::fs::read_to_string(s.state.join("daemon.log"))
            .unwrap()
            .contains("listening on")
    );
}

/// Waits for the old daemon to exit, then starts a new one.
async fn start_again(s: &Setup) -> Client {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match Client::connect(&s.state, "test").await {
            Err(ClientError::NotRunning) => break,
            _ => {
                assert!(Instant::now() < deadline, "the old daemon did not exit");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
    Client::connect_or_start(&s.state, "test", &launcher(s))
        .await
        .unwrap()
}

#[cfg(unix)]
#[tokio::test]
async fn a_crashed_daemon_is_cleaned_up_and_restored() {
    // AC-6 and FR-52: kill -9 the daemon; its tunnels keep running, so the next
    // daemon must remove them and start fresh ones.
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    let _turn = PORTS.lock().await;
    let s = setup("--spawn-child");
    let mut c = Client::connect_or_start(&s.state, "test", &launcher(&s))
        .await
        .unwrap();
    let daemon_pid = c.hello().pid;
    let _: ActionResult = c
        .call(
            method::START,
            Selector {
                all: true,
                ..Selector::default()
            },
        )
        .await
        .unwrap();
    let before = wait_states(&mut c, "running", all_in(State::Running)).await;
    let old: Vec<u32> = before.iter().map(|t| t.pid.unwrap()).collect();
    let logs: LogsResult = c
        .call(
            method::LOGS_TAIL,
            LogsParams {
                name: "a".into(),
                lines: 50,
            },
        )
        .await
        .unwrap();
    let child: i32 = logs
        .lines
        .iter()
        .find_map(|l| l.split(" out child ").nth(1))
        .expect("fake-tunnel prints its child PID")
        .parse()
        .unwrap();
    drop(c);

    kill(Pid::from_raw(daemon_pid as i32), Signal::SIGKILL).unwrap();
    let alive = |pid: i32| {
        kill(Pid::from_raw(pid), None).is_ok()
            && tunwarden_core::process::start_time(pid as u32).is_some()
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        old.iter().all(|p| alive(*p as i32)) && alive(child),
        "tunnels outlive a killed daemon"
    );

    let mut c = start_again(&s).await;
    let after = wait_states(&mut c, "restored", all_in(State::Running)).await;
    for (t, old_pid) in after.iter().zip(&old) {
        assert_ne!(t.pid, Some(*old_pid), "a fresh process for {}", t.name);
        assert_eq!(
            t.note.as_deref(),
            Some("restored after the previous daemon stopped unexpectedly")
        );
    }
    let st = status(&mut c).await;
    assert!(
        st.notes.iter().any(|n| n.contains("stopped unexpectedly")),
        "{:?}",
        st.notes
    );
    assert!(
        old.iter().all(|p| !alive(*p as i32)),
        "old tunnel processes were swept"
    );
    assert!(!alive(child), "the old grandchild was swept too");
    let logs: LogsResult = c
        .call(
            method::LOGS_TAIL,
            LogsParams {
                name: "a".into(),
                lines: 100,
            },
        )
        .await
        .unwrap();
    assert!(
        logs.lines
            .iter()
            .any(|l| l.contains("removed processes left by the previous daemon"))
    );

    shutdown(&mut c, false).await;
}

#[tokio::test]
async fn no_daemon_means_not_running() {
    let s = setup("");
    let e = Client::connect(&s.state, "test").await.err().unwrap();
    assert!(matches!(e, ClientError::NotRunning));
    assert_eq!(e.hint(), Some("start it with `tunwarden daemon start`"));
}

/// The daemon's PID, and the tunnel PIDs once `names` are running.
#[cfg(unix)]
async fn run_tunnels(s: &Setup, names: &[&str]) -> (u32, Vec<u32>) {
    let mut c = Client::connect_or_start(&s.state, "test", &launcher(s))
        .await
        .unwrap();
    let daemon_pid = c.hello().pid;
    let _: ActionResult = c
        .call(
            method::START,
            Selector {
                names: names.iter().map(|n| n.to_string()).collect(),
                ..Selector::default()
            },
        )
        .await
        .unwrap();
    let ts = wait_states(&mut c, "started", |ts| {
        ts.iter()
            .filter(|t| names.contains(&t.name.as_str()))
            .all(|t| t.state == State::Running)
    })
    .await;
    let pids = ts.iter().filter_map(|t| t.pid).collect();
    (daemon_pid, pids)
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid as i32), None).is_ok()
        && tunwarden_core::process::start_time(pid).is_some()
}

#[cfg(unix)]
async fn wait_gone(pid: u32, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while alive(pid) {
        assert!(Instant::now() < deadline, "{what} (PID {pid}) did not exit");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[cfg(unix)]
#[tokio::test]
async fn logout_or_shutdown_keeps_running_tunnels_for_the_next_login() {
    // FR-15, AC-7: at logout or shutdown, launchd and systemd send SIGTERM.
    // The daemon stops its tunnels and keeps them marked for restore, so the
    // daemon autostart runs at the next login brings them back.
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    let _turn = PORTS.lock().await;
    let s = setup("");
    let (daemon_pid, pids) = run_tunnels(&s, &["a"]).await;

    kill(Pid::from_raw(daemon_pid as i32), Signal::SIGTERM).unwrap();
    wait_gone(daemon_pid, "the daemon").await;
    for p in &pids {
        assert!(!alive(*p), "the daemon stopped its tunnels before exiting");
    }
    let state: Value =
        serde_json::from_str(&std::fs::read_to_string(s.state.join("state.json")).unwrap())
            .unwrap();
    assert_eq!(state["daemon"], Value::Null, "a clean stop");
    assert_eq!(state["tunnels"]["a"]["desired"], "running");
    assert_ne!(
        state["tunnels"]["b"]["desired"], "running",
        "b was never started"
    );
    assert!(
        std::fs::read_to_string(s.state.join("daemon.log"))
            .unwrap()
            .contains("received a stop signal; stopping tunnels and keeping them")
    );

    // The next login.
    let mut c = start_again(&s).await;
    let ts = wait_states(&mut c, "a restored", |ts| ts[0].state == State::Running).await;
    assert_eq!(ts[1].state, State::Stopped);
    assert_eq!(ts[0].note, None, "not a crash");
    assert!(status(&mut c).await.notes.is_empty());
    shutdown(&mut c, false).await;
}

#[cfg(unix)]
#[tokio::test]
async fn power_loss_restores_tunnels_unless_restore_on_start_is_off() {
    // FR-15: a power cut kills the daemon and every tunnel at once and leaves
    // state.json saying the daemon runs. There is nothing to sweep.
    use nix::sys::signal::{Signal, kill, killpg};
    use nix::unistd::Pid;
    let _turn = PORTS.lock().await;
    let s = setup("--spawn-child");
    let cut = |daemon: u32, tunnels: &[u32]| {
        kill(Pid::from_raw(daemon as i32), Signal::SIGKILL).unwrap();
        for p in tunnels {
            let _ = killpg(Pid::from_raw(*p as i32), Signal::SIGKILL);
        }
    };

    let (daemon_pid, pids) = run_tunnels(&s, &["a", "b"]).await;
    cut(daemon_pid, &pids);
    wait_gone(daemon_pid, "the daemon").await;
    let mut c = start_again(&s).await;
    let ts = wait_states(&mut c, "restored", all_in(State::Running)).await;
    for t in &ts {
        assert_eq!(
            t.note.as_deref(),
            Some("restored after the previous daemon stopped unexpectedly"),
            "{}",
            t.name
        );
    }
    let logs: LogsResult = c
        .call(
            method::LOGS_TAIL,
            LogsParams {
                name: "a".into(),
                lines: 100,
            },
        )
        .await
        .unwrap();
    assert!(
        !logs.lines.iter().any(|l| l.contains("removed processes")),
        "nothing was left to sweep"
    );
    let pids: Vec<u32> = ts.iter().filter_map(|t| t.pid).collect();
    let daemon_pid = c.hello().pid;
    drop(c);

    // The same with restore_on_start off: nothing starts, and each tunnel says why.
    let text = std::fs::read_to_string(&s.config).unwrap();
    std::fs::write(
        &s.config,
        text.replacen(
            "version = 1\n",
            "version = 1\n[settings]\nrestore_on_start = false\n",
            1,
        ),
    )
    .unwrap();
    cut(daemon_pid, &pids);
    wait_gone(daemon_pid, "the daemon").await;
    let mut c = start_again(&s).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let ts = status(&mut c).await.tunnels;
    for t in &ts {
        assert_eq!(t.state, State::Stopped, "{}", t.name);
        assert_eq!(
            t.note.as_deref(),
            Some(
                "was running when the previous daemon stopped unexpectedly; not restored because restore_on_start is off"
            )
        );
    }
    shutdown(&mut c, false).await;
}

#[tokio::test]
async fn a_required_token_keeps_out_clients_without_it() {
    let _turn = PORTS.lock().await;
    let s = setup("");
    let opts = daemon::Options {
        config_path: s.config.clone(),
        state_dir: s.state.clone(),
        handle_signals: false,
        auth_interval: None,
        require_token: Some(true),
        system_events: None,
    };
    let daemon = tokio::spawn(daemon::run(opts));
    // The client reads the token file, so it gets in.
    let mut c = connect(&s.state).await;
    let token = ipc::read_token(&s.state).expect("the daemon wrote a token");
    assert_eq!(token.len(), 64);
    assert!(status(&mut c).await.tunnels.len() == 2);

    // Without the file the hello carries no token and is refused.
    let saved = s.state.join("ipc.token");
    let kept = std::fs::read(&saved).unwrap();
    std::fs::remove_file(&saved).unwrap();
    match Client::connect(&s.state, "intruder").await {
        Err(e) => assert!(e.to_string().contains("token"), "{e}"),
        Ok(_) => panic!("a client without the token was let in"),
    }
    // A wrong token is refused too.
    std::fs::write(&saved, "00".repeat(32)).unwrap();
    assert!(Client::connect(&s.state, "intruder").await.is_err());
    std::fs::write(&saved, kept).unwrap();

    // A client of another version may not know about tokens; it still hears
    // that the versions differ, which is what it needs to fix.
    let raw = ipc::connect(&ipc::endpoint(&s.state)).await.unwrap();
    let (read, mut write) = tokio::io::split(raw);
    let mut lines = BufReader::new(read).lines();
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": {"protocol": 99, "client": "app", "version": "9.0.0"}});
    write
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .unwrap();
    let r: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(r["error"]["code"], RPC_PROTOCOL_MISMATCH, "{r}");

    shutdown(&mut c, false).await;
    daemon.await.unwrap().unwrap();
    assert_eq!(ipc::read_token(&s.state), None, "removed on shutdown");
}

#[tokio::test]
async fn no_token_is_needed_where_the_socket_is_private() {
    let _turn = PORTS.lock().await;
    let s = setup("");
    let daemon = in_process(&s);
    let mut c = connect(&s.state).await;
    if cfg!(unix) {
        assert_eq!(ipc::read_token(&s.state), None);
    }
    shutdown(&mut c, false).await;
    daemon.await.unwrap().unwrap();
}

/// A stand-in for a daemon from an older release: it greets only protocol 1,
/// answers `daemon.shutdown`, then goes away. Returns what it was sent, as
/// `hello 2`, `hello 1`, `shutdown`.
fn fake_old_daemon(state: &Path) -> tokio::task::JoinHandle<Vec<String>> {
    let mut listener = ipc::Listener::bind(&ipc::endpoint(state)).unwrap();
    tokio::spawn(async move {
        let mut seen = Vec::new();
        loop {
            let stream = listener.accept().await.unwrap();
            let (read, mut write) = tokio::io::split(stream);
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let req: Value = serde_json::from_str(&line).unwrap();
                let id = req["id"].clone();
                let reply = match req["method"].as_str().unwrap() {
                    "hello" => {
                        let protocol = req["params"]["protocol"].as_u64().unwrap();
                        seen.push(format!("hello {protocol}"));
                        if protocol == 1 {
                            json!({"jsonrpc": "2.0", "id": id, "result": {"protocol": 1, "daemon_version": "0.1.0", "pid": 1, "config_path": "", "state_dir": ""}})
                        } else {
                            json!({"jsonrpc": "2.0", "id": id, "error": {"code": RPC_PROTOCOL_MISMATCH, "message": "the running daemon speaks protocol 1", "data": {"code": "protocol_mismatch", "hint": "run `tunwarden daemon restart`"}}})
                        }
                    }
                    "daemon.shutdown" => {
                        seen.push("shutdown".into());
                        write
                            .write_all(
                                format!("{}\n", json!({"jsonrpc": "2.0", "id": id, "result": {}}))
                                    .as_bytes(),
                            )
                            .await
                            .unwrap();
                        listener.cleanup();
                        return seen;
                    }
                    other => panic!("an older daemon was sent {other}"),
                };
                write
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .unwrap();
            }
        }
    })
}

#[tokio::test]
async fn an_older_daemon_is_refused_by_connect_but_can_still_be_stopped() {
    let s = setup("");
    let old = fake_old_daemon(&s.state);

    // Everyday commands are refused, with the message that says what to do.
    let refused = Client::connect(&s.state, "test")
        .await
        .err()
        .expect("refused");
    assert!(refused.is_protocol_mismatch(), "{refused}");
    assert!(
        refused.hint().unwrap_or("").contains("daemon restart"),
        "{refused}"
    );

    // Stopping it works, by greeting it in its own protocol.
    let mut c = Client::connect_any_version(&s.state, "test").await.unwrap();
    assert_eq!(c.hello().protocol, 1);
    let _: Value = c
        .call(method::SHUTDOWN, ShutdownParams { keep: true })
        .await
        .unwrap();
    assert_eq!(
        old.await.unwrap(),
        [
            format!("hello {PROTOCOL}"),
            format!("hello {PROTOCOL}"),
            "hello 1".into(),
            "shutdown".into()
        ]
    );
    // And afterwards nothing is running, so a new daemon can start.
    assert!(matches!(
        Client::connect_any_version(&s.state, "test").await,
        Err(ClientError::NotRunning)
    ));
}
