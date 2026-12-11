//! Part of the daemon: see `mod.rs`.

use super::*;

pub(super) async fn serve(stream: Box<dyn Stream>, ctx: Arc<Ctx>) {
    let (read, mut write) = tokio::io::split(stream);
    let (out, mut out_rx) = mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        while let Some(line) = out_rx.recv().await {
            if write.write_all(line.as_bytes()).await.is_err()
                || write.write_all(b"\n").await.is_err()
            {
                break;
            }
        }
        let _ = write.shutdown().await;
    });

    let mut reader = BufReader::new(read);
    let mut greeted = false;
    let mut subscriptions: Vec<JoinHandle<()>> = Vec::new();
    loop {
        let line = match read_line(&mut reader).await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(message) => {
                send(
                    &out,
                    &Response::err(
                        None,
                        RpcError {
                            code: RPC_PARSE_ERROR,
                            message,
                            data: None,
                        },
                    ),
                );
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Request>(&line) {
            Err(e) => Response::err(
                None,
                RpcError {
                    code: RPC_PARSE_ERROR,
                    message: format!("not a valid request: {e}"),
                    data: None,
                },
            ),
            Ok(req) if !greeted && req.method != method::HELLO => Response::err(
                Some(req.id),
                RpcError::app(
                    "handshake_required",
                    "the first request must be `hello`",
                    None,
                ),
            ),
            Ok(req) => match handle(&ctx, &req, &out, &mut subscriptions).await {
                Ok(result) => {
                    greeted |= req.method == method::HELLO;
                    Response::ok(req.id, result)
                }
                Err(e) => Response::err(Some(req.id), e),
            },
        };
        send(&out, &response);
    }
    for s in subscriptions {
        s.abort();
    }
    drop(out);
    let _ = writer.await;
}

/// One line, at most [`proto::MAX_LINE`] bytes. `Ok(None)` at end of stream.
pub(super) async fn read_line<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<Option<String>, String> {
    let mut buf = Vec::new();
    let read = (&mut *reader)
        .take(proto::MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut buf)
        .await
        .map_err(|e| e.to_string())?;
    if read == 0 {
        return Ok(None);
    }
    if buf.len() > proto::MAX_LINE {
        return Err(format!("message longer than {} bytes", proto::MAX_LINE));
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| "message is not UTF-8".to_owned())
}

pub(super) fn send(out: &mpsc::UnboundedSender<String>, value: &impl serde::Serialize) {
    if let Ok(line) = serde_json::to_string(value) {
        let _ = out.send(line);
    }
}

pub(super) fn params<T: DeserializeOwned>(req: &Request) -> Result<T, RpcError> {
    let value = if req.params.is_null() {
        json!({})
    } else {
        req.params.clone()
    };
    serde_json::from_value(value).map_err(|e| RpcError {
        code: RPC_INVALID_PARAMS,
        message: format!("invalid parameters for `{}`: {e}", req.method),
        data: None,
    })
}

pub(super) fn to_value(v: impl serde::Serialize) -> Result<Value, RpcError> {
    serde_json::to_value(v).map_err(|e| RpcError::app("internal", e.to_string(), None))
}

pub(super) async fn handle(
    ctx: &Arc<Ctx>,
    req: &Request,
    out: &mpsc::UnboundedSender<String>,
    subscriptions: &mut Vec<JoinHandle<()>>,
) -> Result<Value, RpcError> {
    match req.method.as_str() {
        method::AUTH_STATUS => {
            let p: AuthParams = params(req)?;
            let names = login_names(ctx, p.name.as_deref()).await?;
            to_value(AuthResult {
                logins: login_views(ctx, &names).await,
            })
        }
        method::AUTH_CHECK => {
            let p: AuthParams = params(req)?;
            let names = login_names(ctx, p.name.as_deref()).await?;
            for name in &names {
                check_login(ctx, name).await;
            }
            to_value(AuthResult {
                logins: login_views(ctx, &names).await,
            })
        }
        method::AUTH_RECOVERED => {
            let p: RecoveredParams = params(req)?;
            let names = login_names(ctx, Some(&p.login)).await?;
            let name = &names[0];
            let outcome = check_login(ctx, name).await;
            if !matches!(outcome, Outcome::Ok) {
                return Err(RpcError::app(
                    "still_expired",
                    format!(
                        "the {name} login still fails its check: {}",
                        outcome.detail().unwrap_or_default()
                    ),
                    Some(format!("run `tunwarden login {name}` again")),
                ));
            }
            let tunnels = ctx.tunnels();
            let mut restarted = Vec::new();
            for e in tunnels.values().filter(|e| e.login.as_ref() == Some(name)) {
                let s = e.supervisor.status();
                if s.state == State::Failed && s.reason == Some(FailureReason::AuthExpired) {
                    restarted.push(e.config.name.clone());
                }
                e.supervisor.send(Event::AuthRecovered);
            }
            to_value(RecoveredResult { restarted })
        }
        method::HELLO => {
            let hello: Hello = params(req)?;
            if hello.protocol != PROTOCOL {
                return Err(RpcError {
                    code: RPC_PROTOCOL_MISMATCH,
                    message: format!(
                        "the running daemon (Tunwarden {}) speaks protocol {PROTOCOL}, but this {} (Tunwarden {}) speaks protocol {}",
                        crate::VERSION,
                        hello.client,
                        hello.version,
                        hello.protocol
                    ),
                    data: Some(ErrorData {
                        code: "protocol_mismatch".into(),
                        hint: Some(
                            "run `tunwarden daemon restart` to start the installed version".into(),
                        ),
                    }),
                });
            }
            // After the version check: a client from another version may not
            // send a token, and "restart the daemon" is the message it needs. The
            // mismatch reply tells nothing a token protects.
            if let Some(expected) = &ctx.token
                && !ipc::token_matches(expected, hello.token.as_deref())
            {
                return Err(RpcError::app(
                    "unauthorized",
                    "this connection does not carry the daemon's token",
                    Some("run the command as the user who started the daemon".into()),
                ));
            }
            to_value(HelloResult {
                protocol: PROTOCOL,
                daemon_version: crate::VERSION.into(),
                pid: std::process::id(),
                config_path: ctx.config_path.display().to_string(),
                state_dir: ctx.state_dir.display().to_string(),
            })
        }
        method::STATUS => {
            let p: StatusParams = params(req)?;
            let tunnels = ctx.tunnels();
            for name in &p.names {
                check_name(&tunnels, name)?;
            }
            let views = tunnels
                .values()
                .filter(|e| p.names.is_empty() || p.names.contains(&e.config.name))
                .map(|e| view(e, &e.supervisor.status()))
                .collect();
            to_value(StatusResult {
                tunnels: views,
                config_errors: ctx.errors(),
                notes: ctx.notes.clone(),
            })
        }
        method::LIST => {
            let config = ctx.config();
            let list = ctx
                .tunnels()
                .values()
                .map(|e| tunnel_info(&config, &e.config))
                .collect();
            to_value(ListResult { tunnels: list })
        }
        method::START | method::STOP | method::RESTART => {
            let selector: Selector = params(req)?;
            let names = select(ctx, &selector)?;
            let event = match req.method.as_str() {
                method::START => Event::Start,
                method::STOP => Event::Stop,
                _ => Event::Restart,
            };
            let tunnels = ctx.tunnels();
            if !selector.dry_run {
                for name in &names {
                    if let Some(e) = tunnels.get(name) {
                        e.supervisor.send(event.clone());
                    }
                }
            }
            to_value(ActionResult { tunnels: names })
        }
        method::LOGS_TAIL => {
            let p: LogsParams = params(req)?;
            check_name(&ctx.tunnels(), &p.name)?;
            let lines = ctx
                .hub
                .persister
                .logs
                .tail(&p.name, p.lines.min(100_000))
                .map_err(|e| {
                    RpcError::app(
                        "io",
                        format!("cannot read the log of {}: {e}", p.name),
                        None,
                    )
                })?;
            to_value(LogsResult { lines })
        }
        method::ACTIVITY => {
            let p: ActivityParams = params(req)?;
            to_value(ActivityResult {
                events: ctx.hub.persister.activity.recent(p.limit),
            })
        }
        method::SUBSCRIBE => {
            let p: SubscribeParams = params(req)?;
            let mut logs = Vec::new();
            let (mut tunnels, mut activity) = (false, false);
            for topic in &p.topics {
                match topic.as_str() {
                    "tunnels" => tunnels = true,
                    "activity" => activity = true,
                    t => match t.strip_prefix("log:") {
                        Some(name) => {
                            check_name(&ctx.tunnels(), name)?;
                            logs.push(name.to_owned());
                        }
                        None => {
                            return Err(RpcError::app(
                                "unknown_topic",
                                format!("unknown topic `{t}`"),
                                Some("use `tunnels`, `activity` or `log:<tunnel>`".into()),
                            ));
                        }
                    },
                }
            }
            subscriptions.push(tokio::spawn(forward(
                ctx.clone(),
                out.clone(),
                tunnels,
                activity,
                logs,
            )));
            Ok(json!({}))
        }
        method::CONFIG_ADD => {
            let p: ConfigAddParams = params(req)?;
            edit_config(ctx, EditOp::Add(p.name, p.fields)).await
        }
        method::CONFIG_EDIT => {
            let p: ConfigEditParams = params(req)?;
            edit_config(ctx, EditOp::Edit(p.name, p.set, p.unset)).await
        }
        method::CONFIG_ADD_ENTRY => {
            let p: ConfigAddEntryParams = params(req)?;
            entry_table(&p.table)?;
            edit_config(ctx, EditOp::AddEntry(p.table, p.name, p.fields)).await
        }
        method::CONFIG_EDIT_ENTRY => {
            let p: ConfigEditEntryParams = params(req)?;
            entry_table(&p.table)?;
            edit_config(ctx, EditOp::EditEntry(p.table, p.name, p.set, p.unset)).await
        }
        method::CONFIG_REMOVE_ENTRY => {
            let p: ConfigRemoveEntryParams = params(req)?;
            entry_table(&p.table)?;
            edit_config(ctx, EditOp::RemoveEntry(p.table, p.name)).await
        }
        method::DOCTOR => {
            let config = ctx.config();
            to_value(DoctorResult {
                tools: crate::tools::check_all(&config).await,
                write_error: ctx.hub.persister.last_error(),
            })
        }
        method::CONFIG_REMOVE => {
            let p: ConfigRemoveParams = params(req)?;
            edit_config(ctx, EditOp::Remove(p.name)).await
        }
        method::SHUTDOWN => {
            let p: ShutdownParams = params(req)?;
            let _ = ctx.shutdown.send(Some(p.keep));
            Ok(json!({}))
        }
        other => Err(RpcError {
            code: RPC_UNKNOWN_METHOD,
            message: format!("unknown method `{other}`"),
            data: None,
        }),
    }
}

/// Sends matching broadcasts to one connection until it closes.
pub(super) async fn forward(
    ctx: Arc<Ctx>,
    out: mpsc::UnboundedSender<String>,
    tunnels: bool,
    activity: bool,
    logs: Vec<String>,
) {
    let mut rx = ctx.hub.tx.subscribe();
    loop {
        let notice = match rx.recv().await {
            Ok(n) => n,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return,
        };
        let message = match notice {
            Notice::State(status) if tunnels => {
                let view = ctx.tunnels().get(&status.name).map(|e| view(e, &status));
                match view {
                    Some(v) => Notification::new(notice::TUNNEL_STATE, json!(v)),
                    None => continue,
                }
            }
            Notice::Activity(event) if activity => {
                Notification::new(notice::ACTIVITY, json!(event))
            }
            Notice::Log { tunnel, line } if logs.contains(&tunnel) => {
                Notification::new(notice::LOG, json!(LogNotice { tunnel, line }))
            }
            _ => continue,
        };
        if out.is_closed() {
            return;
        }
        send(&out, &message);
    }
}

pub(super) fn check_name(tunnels: &BTreeMap<String, Entry>, name: &str) -> Result<(), RpcError> {
    if tunnels.contains_key(name) {
        return Ok(());
    }
    let known: Vec<&str> = tunnels.keys().map(String::as_str).collect();
    let hint = if known.is_empty() {
        "no tunnels are configured".to_owned()
    } else {
        format!("configured tunnels: {}", known.join(", "))
    };
    Err(RpcError::app(
        "unknown_tunnel",
        format!("no tunnel named \"{name}\""),
        Some(hint),
    ))
}

/// Resolves a selector to tunnel names in config order (FR-9).
pub(super) fn select(ctx: &Ctx, s: &Selector) -> Result<Vec<String>, RpcError> {
    let tunnels = ctx.tunnels();
    if s.all {
        return Ok(tunnels.keys().cloned().collect());
    }
    if s.names.is_empty() && s.group.is_none() && s.profile.is_none() {
        return Err(RpcError::app(
            "no_selection",
            "no tunnels selected",
            Some("name one or more tunnels, or use --all, --group or --profile".into()),
        ));
    }
    let mut names: Vec<String> = Vec::new();
    for name in &s.names {
        check_name(&tunnels, name)?;
        names.push(name.clone());
    }
    if let Some(group) = &s.group {
        let members: Vec<String> = tunnels
            .values()
            .filter(|e| e.config.groups.contains(group))
            .map(|e| e.config.name.clone())
            .collect();
        if members.is_empty() {
            return Err(RpcError::app(
                "unknown_group",
                format!("no tunnel is in group \"{group}\""),
                None,
            ));
        }
        names.extend(members);
    }
    if let Some(profile) = &s.profile {
        if ctx.config().profile(profile).is_none() {
            return Err(RpcError::app(
                "unknown_profile",
                format!("no profile named \"{profile}\""),
                None,
            ));
        }
        names.extend(
            tunnels
                .values()
                .filter(|e| e.config.profile.as_ref() == Some(profile))
                .map(|e| e.config.name.clone()),
        );
    }
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.clone()));
    Ok(names)
}
