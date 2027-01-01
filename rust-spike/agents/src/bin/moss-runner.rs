//! The runner process. Owns every account's agent; the app talks to it over a private socket.
//!
//!   moss-runner <config.json>
//!   moss-runner --instance <folder>
//!
//! The second form is the packaged service. The root is `<folder>/runner`, the tool gateway and
//! the confinement launcher sit beside this program, and the accounts come from
//! `<folder>/runner/accounts.json` (`{"accounts": {...}}`, same entries as below). The server
//! rewrites that file when a person saves a model. The runner picks up a change on the next
//! chat op and restarts the agent of any account whose entry changed. A missing file means no
//! accounts.
//!
//! Config: `{"root": DIR, "gateway_bin": PATH, "confine_bin": PATH|null,
//!           "accounts": {"<user-id>": {"kind": "claude", "program": PATH,
//!             "sign_in_home": DIR, "person_home": false, "model": null}}}`
//!
//! `person_home: true` allows the person's own home as the sign-in folder. The agent can then
//! write files that run at login, so confinement is no boundary; the runner logs a warning.
//!
//! Each configured account brings its own agent sign-in folder.
//!
//! The socket (`<root>/runner.sock`) and the secret (`<root>/runner.secret`) are owner-only.
//! Every connection opens with `{"op":"hello","secret":...}`; a wrong secret closes it.
//! Then, one line of JSON each way:
//!
//!   -> {"op":"chat","account":"<signed-in-user-id>","text":"...","tools":[...],"turn_id":"<uuid>"}
//!   <- {"event":"text","delta":"..."} | {"event":"tool_started",...} | {"event":"tool_finished",...}
//!   <- {"event":"approval","id":1,"card":{"source":"agent"|"moss","tool":...,"title":...,"input":...}}
//!   -> {"op":"answer","id":1,"allow":true}
//!   <- {"event":"tool_call","call_id":"<turn>:1","name":"scratchpad_read","arguments":{}}
//!   -> {"op":"tool_result","call_id":"<turn>:1","ok":true,"text":"..."}
//!   <- {"event":"done","text":"...","tools_used":[...],"usage":{"inputTokens":n,"outputTokens":n}|null,"model":"..."|null} | {"event":"error","message":"..."}

use moss_agents::gateway::{Confirmation, PreparationError, ResolvedToolCall};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use moss_agents::builtins::BuiltinTools;
use moss_agents::driver::*;
use moss_agents::gateway::ToolDef;
use moss_agents::launch::{self, LaunchRecord};
use moss_agents::runner::*;
use moss_agents::tool_bridge::ToolBridge;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

#[derive(Deserialize)]
struct Config {
    root: PathBuf,
    gateway_bin: PathBuf,
    confine_bin: Option<PathBuf>,
    #[serde(rename = "accounts")]
    _accounts: HashMap<String, AgentConfig>,
}

#[derive(Deserialize)]
struct AgentConfig {
    kind: String,
    #[serde(default)]
    record: Option<LaunchRecord>,
    program: PathBuf,
    sign_in_home: PathBuf,
    /// Lets the agent use the person's own home as its sign-in folder. Confinement is then no
    /// boundary, because the agent can write files that run at login.
    #[serde(default)]
    person_home: bool,
    model: Option<String>,
    #[serde(default)]
    effort: Option<EffortLevel>,
    #[serde(default)]
    decision_id: Option<uuid::Uuid>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Op {
    Configure {
        account: String,
        credential: Option<moss_agents::credential::Credential>,
    },
    Hello {
        secret: String,
    },
    Chat {
        account: String,
        text: String,
        tools: Vec<ToolDef>,
        turn_id: String,
        #[serde(default)]
        fresh_conversation: bool,
        #[serde(default)]
        instructions: Option<String>,
    },
    #[serde(rename = "tool_result")]
    ToolResult {
        call_id: String,
        ok: bool,
        text: String,
    },
    #[serde(rename = "tool_resolved")]
    ToolResolved {
        resolve_id: String,
        resolved: Option<ResolvedToolCall>,
    },
    Answer {
        id: u64,
        allow: bool,
        #[serde(default)]
        error: Option<PreparationError>,
    },
}

/// The accounts the runner serves. A file-backed set is re-read when the file changes.
struct Accounts {
    file: Option<PathBuf>,
    state: Mutex<AccountsState>,
}

#[derive(Default)]
struct AccountsState {
    stamp: Option<(std::time::SystemTime, u64)>,
    map: HashMap<String, AccountSetup>,
}

fn parse_accounts(raw: &str) -> Result<HashMap<String, AccountSetup>, String> {
    #[derive(Deserialize)]
    struct File {
        accounts: HashMap<String, AgentConfig>,
    }
    let file: File = serde_json::from_str(raw).map_err(|e| format!("accounts: {e}"))?;
    file.accounts
        .into_iter()
        .map(|(account, agent)| {
            if !valid_account(&account) {
                return Err("invalid configured account id".to_string());
            }
            let kind = AgentKind::parse(&agent.kind).ok_or("account agent.kind")?;
            // Saved entries that name OpenCode carry no record.
            let record = match (kind, agent.record) {
                (AgentKind::Acp, None) if agent.kind == launch::OPENCODE => {
                    launch::built_in(launch::OPENCODE)
                }
                (AgentKind::Acp, Some(record)) if launch::valid_agent_id(&record.id) => {
                    Some(record)
                }
                (AgentKind::Claude | AgentKind::Codex, None) => None,
                _ => return Err("account agent.record".to_string()),
            };
            Ok((
                account,
                AccountSetup {
                    kind,
                    record,
                    program: agent.program,
                    sign_in_home: agent.sign_in_home,
                    person_home: agent.person_home,
                    model: agent.model,
                    effort: agent.effort,
                    decision_id: agent.decision_id,
                },
            ))
        })
        .collect()
}

/// Whether a saved entry differs enough to end the running agent. The decision receipt id is
/// new on every turn, so it never ends a session.
fn needs_restart(old: &AccountSetup, new: &AccountSetup) -> bool {
    (
        new.kind,
        &new.record,
        &new.program,
        &new.sign_in_home,
        new.person_home,
        &new.model,
        new.effort,
    ) != (
        old.kind,
        &old.record,
        &old.program,
        &old.sign_in_home,
        old.person_home,
        &old.model,
        old.effort,
    )
}

impl Accounts {
    fn fixed(map: HashMap<String, AccountSetup>) -> Self {
        Self {
            file: None,
            state: Mutex::new(AccountsState { stamp: None, map }),
        }
    }

    fn from_file(path: PathBuf) -> Self {
        let this = Self {
            file: Some(path),
            state: Mutex::default(),
        };
        this.refresh();
        this
    }

    /// Re-reads the file when it changed. Returns the accounts whose entry changed or went away.
    /// A file that cannot be read or parsed leaves the last good set in place.
    fn refresh(&self) -> Vec<String> {
        let Some(path) = &self.file else {
            return Vec::new();
        };
        let stamp = std::fs::metadata(path)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        let mut state = self.state.lock().unwrap();
        if stamp == state.stamp {
            return Vec::new();
        }
        let fresh = match stamp {
            None => HashMap::new(),
            Some(_) => match std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|raw| parse_accounts(&raw))
            {
                Ok(map) => map,
                Err(e) => {
                    // The detail can echo file text, so only the kind of failure is logged.
                    eprintln!(
                        "moss-runner: accounts file not used: {}",
                        e.split(':').next().unwrap_or("error")
                    );
                    state.stamp = stamp;
                    return Vec::new();
                }
            },
        };
        let changed = state
            .map
            .iter()
            .filter(|(account, old)| {
                fresh.get(*account).map(|new| needs_restart(old, new)) != Some(false)
            })
            .map(|(account, _)| account.clone())
            .collect();
        state.map = fresh;
        state.stamp = stamp;
        changed
    }

    fn get(&self, account: &str) -> Option<AccountSetup> {
        self.state.lock().unwrap().map.get(account).cloned()
    }

    fn any_person_home(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .map
            .values()
            .any(|s| s.person_home)
    }
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args()
        .skip(1)
        .filter(|a| {
            let loopback = a == "--loopback";
            if loopback {
                moss_agents::ipc::force_loopback();
            }
            !loopback
        })
        .collect::<Vec<_>>()
        .into_iter();
    let first = args
        .next()
        .unwrap_or_else(|| die("usage: moss-runner <config.json> | --instance <folder>"));
    let (cfg, accounts) = if first == "--instance" {
        let folder = PathBuf::from(
            args.next()
                .unwrap_or_else(|| die("--instance needs a folder")),
        );
        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(|| die("cannot find the program folder"));
        let root = folder.join("runner");
        std::fs::create_dir_all(&root).unwrap_or_else(|e| die(&format!("root: {e}")));
        set_private_dir(&root);
        let cfg = Config {
            gateway_bin: exe.join(format!("moss-tool-gateway{}", std::env::consts::EXE_SUFFIX)),
            confine_bin: instance_confine_bin(&exe, std::env::consts::OS),
            _accounts: HashMap::new(),
            root: root.clone(),
        };
        (cfg, Accounts::from_file(root.join("accounts.json")))
    } else {
        let raw = std::fs::read_to_string(&first).unwrap_or_else(|e| die(&format!("config: {e}")));
        let cfg: Config =
            serde_json::from_str(&raw).unwrap_or_else(|e| die(&format!("config: {e}")));
        let accounts = parse_accounts(&raw).unwrap_or_else(|e| die(&e));
        (cfg, Accounts::fixed(accounts))
    };
    std::fs::create_dir_all(&cfg.root).unwrap_or_else(|e| die(&format!("root: {e}")));
    let accounts = Arc::new(accounts);
    let runner = Arc::new(Runner::new(
        RunnerConfig {
            root: cfg.root.clone(),
            gateway_bin: cfg.gateway_bin,
            confine_bin: cfg.confine_bin,
        },
        Arc::new(BuiltinTools),
        plain_facts(),
    ));
    let status = moss_agents::confine::status();
    if accounts.any_person_home() {
        eprintln!(
            "moss-runner: confinement on {}: not a boundary (the agent signs in from the person's own \
             home folder, so it can read it and write files that run at login)",
            status.os
        );
    } else {
        eprintln!(
            "moss-runner: confinement on {}: {} ({})",
            status.os, status.enforced, status.detail
        );
    }

    // Settings reads these to decide whether to warn.
    let closed = runner.closes_local_sockets();
    moss_agents::confine::record_local_sockets(&cfg.root, closed)
        .unwrap_or_else(|e| die(&format!("root: {e}")));
    let boxed = moss_agents::confine::boxed(status.enforced, closed, accounts.any_person_home());
    moss_agents::confine::record_boundary(&cfg.root, boxed)
        .unwrap_or_else(|e| die(&format!("root: {e}")));
    eprintln!(
        "moss-runner: local sockets for agents: {}",
        if closed { "closed" } else { "open" }
    );

    let secret = moss_agents::hello::random_secret();
    let secret_path = cfg.root.join("runner.secret");
    write_private(&secret_path, &secret);
    // Only one of the two address files may exist, so the server never follows a stale one.
    let _ = std::fs::remove_file(cfg.root.join(moss_agents::ipc::RUNNER_SOCKET_FILE));
    let _ = std::fs::remove_file(cfg.root.join(moss_agents::ipc::RUNNER_ADDRESS_FILE));
    let (listener, address) =
        moss_agents::ipc::Listener::bind(&cfg.root, "runner", moss_agents::ipc::loopback())
            .unwrap_or_else(|e| die(&format!("socket: {e}")));
    if address.starts_with(moss_agents::ipc::TCP_PREFIX) {
        // Written after the listener exists, so a reader never finds an address nobody serves.
        write_private(
            &cfg.root.join(moss_agents::ipc::RUNNER_ADDRESS_FILE),
            &address,
        );
    }
    eprintln!("moss-runner: listening on {address}");

    let secret = Arc::new(secret);
    loop {
        let Ok(stream) = listener.accept().await else {
            continue;
        };
        let (runner, accounts, secret) = (runner.clone(), accounts.clone(), secret.clone());
        tokio::spawn(async move {
            let _ = serve(stream, runner, accounts, secret).await;
        });
    }
}

async fn serve(
    stream: moss_agents::ipc::Stream,
    runner: Arc<Runner>,
    accounts: Arc<Accounts>,
    secret: Arc<String>,
) -> std::io::Result<()> {
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    let Some(first) = lines.next_line().await? else {
        return Ok(());
    };
    match serde_json::from_str::<Op>(&first) {
        Ok(Op::Hello { secret: s }) if moss_agents::hello::same_secret(&s, &secret) => {}
        _ => return Ok(()),
    }

    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        while let Some(v) = out_rx.recv().await {
            let mut line = serde_json::to_vec(&v).expect("json");
            line.push(b'\n');
            if write.write_all(&line).await.is_err() {
                break;
            }
        }
    });
    let _ = out_tx.send(json!({"event": "ready"}));

    let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Confirmation>>>> = Arc::default();
    let next_id = Arc::new(AtomicU64::new(1));
    let active: Arc<Mutex<Option<Arc<ToolBridge>>>> = Arc::default();
    let mut chat_task: Option<(String, tokio::task::JoinHandle<()>)> = None;
    while let Ok(Some(line)) = lines.next_line().await {
        let op = serde_json::from_str::<Op>(&line);
        if matches!(op, Ok(Op::Chat { .. })) {
            // A saved model change reaches the runner here. Changed accounts restart fresh.
            for changed in accounts.refresh() {
                runner.stop(&changed).await;
            }
        }
        match op {
            Ok(Op::Configure {
                account,
                credential,
            }) => {
                let ok = runner.configure(&account, credential).await.is_ok();
                let _ = out_tx.send(json!({"event":"configured", "ok":ok}));
            }
            Ok(Op::Chat { ref account, .. }) if accounts.get(account).is_none() => {
                let _ = out_tx.send(json!({"event": "error", "message": "This runner has no agent for that account."}));
            }
            Ok(Op::Chat {
                account,
                text,
                tools,
                turn_id,
                fresh_conversation,
                instructions,
            }) => {
                if active.lock().unwrap().is_some() {
                    let _ = out_tx.send(
                        json!({"event":"error", "message":"A turn is already open on this socket"}),
                    );
                    continue;
                }
                let sender = out_tx.clone();
                let bridge = Arc::new(ToolBridge::new(
                    account.clone(),
                    turn_id,
                    Arc::new(move |event| sender.send(event).is_ok()),
                ));
                *active.lock().unwrap() = Some(bridge.clone());
                let active_turn = active.clone();
                let setup = Arc::new(accounts.get(&account).expect("checked above"));
                let (runner, setup, out, pending, next_id) = (
                    runner.clone(),
                    setup.clone(),
                    out_tx.clone(),
                    pending.clone(),
                    next_id.clone(),
                );
                let account_name = account.clone();
                let task = tokio::spawn(async move {
                    let sink_out = out.clone();
                    let events: EventSink = Arc::new(move |e| {
                        let _ = sink_out.send(event_json(&e));
                    });
                    let ask_out = out.clone();
                    let ask_pending = pending.clone();
                    let ask: AskPerson = Arc::new(move |card| {
                        let pending = ask_pending.clone();
                        let id = next_id.fetch_add(1, Ordering::Relaxed);
                        let (tx, rx) = oneshot::channel();
                        pending.lock().unwrap().insert(id, tx);
                        let _ = ask_out.send(json!({"event": "approval", "id": id, "card": card}));
                        // No answer (the app went away or never replied) counts as no. The
                        // server expires an ask first, at 10 minutes; this is the backstop.
                        let pending = pending.clone();
                        Box::pin(async move {
                            let answer = await_answer(rx, ASK_LIMIT).await;
                            pending.lock().unwrap().remove(&id);
                            answer
                        })
                    });
                    let reply = match runner
                        .chat_with_bridge(
                            &account,
                            &setup,
                            &text,
                            &events,
                            ask,
                            TurnOptions {
                                tools,
                                bridge: Some(bridge.clone()),
                                fresh_conversation,
                                instructions,
                            },
                        )
                        .await
                    {
                        Ok(t) => {
                            json!({"event": "done", "text": t.text, "tools_used": t.tools_used, "usage": t.usage.map(|u| json!({"inputTokens": u.input_tokens, "outputTokens": u.output_tokens, "cachedInputTokens": u.cached_input_tokens, "reasoningTokens": u.reasoning_tokens})), "model": t.model})
                        }
                        // Agent output can contain credentials; keep both log and response generic.
                        Err(e) => {
                            eprintln!(
                                "moss-runner: agent turn failed for {account} ({}{})",
                                e.kind(),
                                e.io_kind().map(|k| format!(", {k:?}")).unwrap_or_default()
                            );
                            json!({"event": "error", "message": "The agent stopped with an error. Check AI settings and try again."})
                        }
                    };
                    bridge.close();
                    *active_turn.lock().unwrap() = None;
                    let _ = out.send(reply);
                });
                chat_task = Some((account_name, task));
            }
            Ok(Op::ToolResult { call_id, ok, text }) => {
                let accepted = active
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|b| b.result(&call_id, ok, text));
                if !accepted {
                    eprintln!("moss-runner: refused unmatched tool result");
                }
            }
            Ok(Op::ToolResolved {
                resolve_id,
                resolved,
            }) => {
                let _ = active
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|b| b.resolved(&resolve_id, resolved));
            }
            Ok(Op::Answer { id, allow, error }) => {
                if let Some(tx) = pending.lock().unwrap().remove(&id) {
                    let _ = tx.send(match (allow, error) {
                        (false, Some(error)) => Err(error),
                        (true, None) => Ok(Answer::Allow),
                        _ => Ok(Answer::Deny),
                    });
                }
            }
            _ => {
                let _ = out_tx.send(json!({"event": "error", "message": "bad request"}));
            }
        }
    }
    if let Some(bridge) = active.lock().unwrap().take() {
        bridge.close();
    }
    pending.lock().unwrap().clear();
    // The server closed the socket mid-turn (its hard turn limit, or it went away). The turn
    // ends here too, and the agent restarts fresh next time.
    if let Some((account, task)) = chat_task.take() {
        if !task.is_finished() {
            task.abort();
            let _ = task.await;
            runner.stop(&account).await;
        }
    }
    drop(out_tx);
    writer.abort();
    Ok(())
}

/// The server expires an ask at 10 minutes. The runner waits one minute longer.
const ASK_LIMIT: std::time::Duration = std::time::Duration::from_secs(11 * 60);

/// An ask with no answer inside `limit`, or whose sender is dropped, is a refusal.
async fn await_answer(
    rx: oneshot::Receiver<Confirmation>,
    limit: std::time::Duration,
) -> Confirmation {
    match tokio::time::timeout(limit, rx).await {
        Ok(Ok(answer)) => answer,
        _ => Ok(Answer::Deny),
    }
}

fn event_json(e: &AgentEvent) -> Value {
    match e {
        AgentEvent::Text { delta } => json!({"event": "text", "delta": delta}),
        AgentEvent::ToolStarted { id, name } => {
            json!({"event": "tool_started", "id": id, "name": name})
        }
        AgentEvent::ToolFinished { id, ok } => {
            json!({"event": "tool_finished", "id": id, "ok": ok})
        }
        AgentEvent::Usage {
            input_tokens,
            output_tokens,
            cached_input_tokens,
            reasoning_tokens,
        } => {
            json!({
                "event": "usage",
                "inputTokens": input_tokens,
                "outputTokens": output_tokens,
                "cachedInputTokens": cached_input_tokens,
                "reasoningTokens": reasoning_tokens
            })
        }
        other => json!({"event": "other", "detail": format!("{other:?}")}),
    }
}

fn write_private(path: &std::path::Path, text: &str) {
    moss_agents::ipc::write_private(path, text).unwrap_or_else(|e| die(&format!("secret: {e}")));
}

fn set_private_dir(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn die(msg: &str) -> ! {
    eprintln!("moss-runner: {msg}");
    std::process::exit(2);
}

fn instance_confine_bin(exe: &std::path::Path, target_os: &str) -> Option<PathBuf> {
    if target_os != "linux" {
        return None;
    }
    let confine = exe.join(format!("moss-confine{}", std::env::consts::EXE_SUFFIX));
    confine.is_file().then_some(confine)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[tokio::test]
    async fn runner_requires_the_hello_secret_before_ready() {
        let dir = tempfile::tempdir().unwrap();
        let runner = Arc::new(Runner::new(
            RunnerConfig {
                root: dir.path().into(),
                gateway_bin: "/bin/true".into(),
                confine_bin: None,
            },
            Arc::new(BuiltinTools),
            plain_facts(),
        ));
        let (client, server) = tokio::net::UnixStream::pair().unwrap();
        let task = tokio::spawn(serve(
            moss_agents::ipc::Stream::Unix(server),
            runner,
            Arc::new(Accounts::fixed(HashMap::new())),
            Arc::new("expected".into()),
        ));
        let (read, mut write) = client.into_split();
        write
            .write_all(b"{\"op\":\"hello\",\"secret\":\"wrong\"}\n")
            .await
            .unwrap();
        let mut lines = BufReader::new(read).lines();
        // Keep the write half open: an EOF would abort the server writer before a weakened
        // hello check can flush its ready event, making this assertion pass either way.
        let first = tokio::time::timeout(std::time::Duration::from_secs(2), lines.next_line())
            .await
            .expect("hello check did not close or answer")
            .unwrap();
        assert!(first.is_none(), "wrong hello secret opened a turn socket");
        task.await.unwrap().unwrap();
    }

    fn entry(model: &str) -> String {
        format!(
            r#"{{"accounts":{{"alice":{{"kind":"claude","program":"/claude","sign_in_home":"/a","model":"{model}"}}}}}}"#
        )
    }

    #[test]
    fn the_accounts_file_is_reread_and_changed_accounts_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accounts.json");
        let accounts = Accounts::from_file(path.clone());
        assert!(
            accounts.get("alice").is_none(),
            "a missing file means no accounts"
        );
        std::fs::write(&path, entry("m1")).unwrap();
        assert!(
            accounts.refresh().is_empty(),
            "a new account has no running agent to stop"
        );
        assert_eq!(accounts.get("alice").unwrap().model.as_deref(), Some("m1"));
        assert!(
            accounts.refresh().is_empty(),
            "an unchanged file reports nothing"
        );
        std::fs::write(&path, entry("m22")).unwrap();
        assert_eq!(accounts.refresh(), vec!["alice".to_string()]);
        assert_eq!(accounts.get("alice").unwrap().model.as_deref(), Some("m22"));
        std::fs::write(&path, "not json at all, longer than before").unwrap();
        assert!(accounts.refresh().is_empty());
        assert!(
            accounts.get("alice").is_some(),
            "a bad file keeps the last good set"
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(accounts.refresh(), vec!["alice".to_string()]);
        assert!(accounts.get("alice").is_none());
    }

    #[tokio::test]
    async fn an_unanswered_ask_is_refused_when_its_timer_runs_out() {
        let (tx, rx) = oneshot::channel::<Confirmation>();
        let answer = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            await_answer(rx, std::time::Duration::from_millis(20)),
        )
        .await
        .expect("the ask waited past its own timer");
        assert_eq!(answer, Ok(Answer::Deny));
        drop(tx);
        let (tx, rx) = oneshot::channel();
        tx.send(Ok(Answer::Allow)).unwrap();
        assert_eq!(
            await_answer(rx, std::time::Duration::from_secs(5)).await,
            Ok(Answer::Allow)
        );
    }

    #[test]
    fn chat_op_carries_tools_and_config_has_distinct_account_setups() {
        let tools = vec![moss_agents::builtins::current_time()];
        let op = json!({"op":"chat", "account":"alice", "text":"hello", "tools":tools, "turn_id":"turn-a"});
        let Op::Chat { account, tools, .. } = serde_json::from_value(op).unwrap() else {
            panic!("chat")
        };
        assert_eq!(account, "alice");
        assert_eq!(tools[0].facts.risk, moss_agents::approvals::Risk::Read);
        assert_eq!(tools[0].name, "current_time");
        let cfg: Config =
            serde_json::from_value(json!({"root":"/r", "gateway_bin":"/g", "accounts": {
                "alice":{"kind":"claude","program":"/claude","sign_in_home":"/a"},
                "bob":{"kind":"codex","program":"/codex","sign_in_home":"/b"}
            }}))
            .unwrap();
        assert_eq!(cfg._accounts.len(), 2);
        assert_ne!(
            cfg._accounts["alice"].sign_in_home,
            cfg._accounts["bob"].sign_in_home
        );
    }

    #[test]
    fn a_new_decision_id_does_not_restart_the_agent() {
        let entry = |effort: &str| {
            let id = uuid::Uuid::new_v4();
            let raw = format!(
                r#"{{"accounts":{{"alice":{{"kind":"claude","program":"/claude","sign_in_home":"/a","model":"haiku","effort":"{effort}","decision_id":"{id}"}}}}}}"#
            );
            parse_accounts(&raw).unwrap().remove("alice").unwrap()
        };
        let first = entry("low");
        assert!(!needs_restart(&first, &entry("low")));
        assert!(needs_restart(&first, &entry("high")));
    }

    #[test]
    fn accounts_file_reads_effort_and_decision_id() {
        let id = uuid::Uuid::new_v4();
        let raw = format!(
            r#"{{"accounts":{{"alice":{{"kind":"claude","program":"/claude","sign_in_home":"/a","model":"haiku","effort":"high","decision_id":"{id}"}}}}}}"#
        );
        let parsed = parse_accounts(&raw).unwrap();
        let setup = &parsed["alice"];
        assert_eq!(setup.effort, Some(EffortLevel::High));
        assert_eq!(setup.decision_id, Some(id));
    }

    #[test]
    fn instance_confine_bin_is_linux_only() {
        let dir = tempfile::tempdir().unwrap();
        let confine = dir
            .path()
            .join(format!("moss-confine{}", std::env::consts::EXE_SUFFIX));
        assert_eq!(instance_confine_bin(dir.path(), "linux"), None);
        std::fs::write(&confine, b"stub").unwrap();
        assert_eq!(
            instance_confine_bin(dir.path(), "linux"),
            Some(confine.clone())
        );
        assert_eq!(instance_confine_bin(dir.path(), "macos"), None);
        assert_eq!(instance_confine_bin(dir.path(), "windows"), None);
    }
}
