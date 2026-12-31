//! Read-only probe for the herdr service adapter. `send` and `accept` exist for the live proof only
//! and refuse anything outside the space named with --space. `headless` checks which task actions
//! work with no Herdr window.

mod headless;

use moss_agent_backend::herdr::{HerdrConfig, HerdrService};
use moss_agent_backend::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn secs(t: Option<SystemTime>) -> Value {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| json!(d.as_secs()))
        .unwrap_or(Value::Null)
}

fn status_word(s: Status) -> &'static str {
    match s {
        Status::ToDo => "todo",
        Status::Queued => "queued",
        Status::OnHold => "hold",
        Status::Working => "working",
        Status::NeedsYou => "needs",
        Status::Ready => "ready",
        Status::Merging => "merging",
        Status::Done => "done",
    }
}

/// herdr-task's own words for a status.
fn task_cli_status(w: &str) -> Option<Status> {
    Some(match w {
        "todo" => Status::ToDo,
        "queued" => Status::Queued,
        "hold" => Status::OnHold,
        "working" => Status::Working,
        "needs" | "need" | "blocked" => Status::NeedsYou,
        "ready" => Status::Ready,
        "merging" => Status::Merging,
        "done" => Status::Done,
        _ => return None,
    })
}

fn owner() -> OwnerId {
    OwnerId(uuid::Uuid::from_u128(0x6d6f7373))
}

async fn connect() -> Result<HerdrService, BackendError> {
    HerdrService::connect(HerdrConfig::from_herdr_defaults()?, owner()).await
}

fn overview_json(o: &Overview) -> Value {
    json!({
        "machines": o.machines.iter().map(|m| json!({"id": m.id, "label": m.label, "online": m.online})).collect::<Vec<_>>(),
        "spaces": o.spaces.iter().map(|s| json!({"id": s.id.0, "name": s.name, "machine": s.machine,
            "coordinator": s.coordinator.as_ref().map(|c| &c.0), "folder": s.folder, "coordinator_running": s.coordinator_running,
            "autopilot": s.autopilot, "status": format!("{:?}", s.status)})).collect::<Vec<_>>(),
        "tasks": o.tasks.iter().map(|t| json!({"ref": t.reference, "title": t.title, "space": t.space.0,
            "status": status_word(t.status), "status_line": t.status_line, "progress": t.progress, "needs": t.needs,
            "chat": t.chat.as_ref().map(|c| &c.0), "updated_at": secs(t.updated_at), "done_at": secs(t.done_at), "summary": t.summary})).collect::<Vec<_>>(),
        "artifacts": o.artifacts.iter().map(|a| json!({"id": a.id, "title": a.title, "space": a.space.0, "at": secs(Some(a.at)), "by": a.by, "version": a.version, "machine": a.machine})).collect::<Vec<_>>(),
    })
}

fn chat_json(c: &Chat) -> Value {
    json!({"key": c.key.0, "program": c.program, "working": c.working, "finished": c.finished,
        "messages": c.messages.iter().map(|m| json!({"id": m.id, "sender": format!("{:?}", m.sender),
            "kind": format!("{:?}", m.kind), "text": m.text, "at": secs(m.at), "settled": m.settled})).collect::<Vec<_>>()})
}

async fn parity(svc: &HerdrService) -> Result<bool, String> {
    let mut last = json!(null);
    for attempt in 0..2 {
        let ov = svc.overview(&owner()).await.map_err(|e| e.to_string())?;
        let out = tokio::process::Command::new(format!(
            "{}/.local/bin/herdr-task",
            std::env::var("HOME").unwrap_or_default()
        ))
        .args(["list", "--json", "--all"])
        .output()
        .await
        .map_err(|e| e.to_string())?;
        let folders: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
        let mut cli: HashMap<String, Vec<String>> = HashMap::new();
        for f in folders.as_array().into_iter().flatten() {
            for t in f
                .get("tasks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let r = t
                    .get("ref")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let st = t
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                cli.entry(r).or_default().push(st);
            }
        }
        let duplicates = cli.values().filter(|v| v.len() > 1).count();
        let (mut matched, mut mismatched, mut only_service) = (0, vec![], 0);
        let mut open_missing = 0;
        let mut by_status: HashMap<&str, usize> = HashMap::new();
        for t in &ov.tasks {
            *by_status.entry(status_word(t.status)).or_default() += 1;
            match cli.get(&t.reference).and_then(|v| v.first()) {
                None => only_service += 1,
                Some(w) if task_cli_status(w) == Some(t.status) => matched += 1,
                Some(w) => mismatched.push(
                    json!({"ref": t.reference, "service": status_word(t.status), "herdr_task": w}),
                ),
            }
        }
        let svc_refs: std::collections::HashSet<_> =
            ov.tasks.iter().map(|t| t.reference.clone()).collect();
        let mut only_cli = 0;
        for (r, v) in &cli {
            if !svc_refs.contains(r) {
                only_cli += 1;
                if v.first().and_then(|w| task_cli_status(w)) != Some(Status::Done) {
                    open_missing += 1;
                }
            }
        }
        let ok = mismatched.is_empty() && open_missing == 0;
        last = json!({"compared": ov.tasks.len(), "matched": matched, "mismatched": mismatched.len(),
            "mismatches": mismatched, "only_in_service": only_service, "only_in_herdr_task": only_cli,
            "open_tasks_missing_from_service": open_missing, "duplicate_refs_in_herdr_task": duplicates,
            "service_by_status": by_status, "attempt": attempt + 1, "pass": ok});
        if ok {
            break;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    println!("{}", serde_json::to_string_pretty(&last).unwrap());
    Ok(last["pass"].as_bool().unwrap_or(false))
}

/// Picks up to n chat keys: coordinators first, then running task chats, then the rest.
fn pick_keys(ov: &Overview, n: usize) -> Vec<ChatKey> {
    let mut keys: Vec<ChatKey> = ov
        .spaces
        .iter()
        .filter_map(|s| s.coordinator.clone())
        .collect();
    for done in [false, true] {
        for t in ov
            .tasks
            .iter()
            .filter(|t| (t.status == Status::Done) == done)
        {
            if let Some(c) = &t.chat {
                if !keys.contains(c) {
                    keys.push(c.clone());
                }
            }
        }
    }
    keys.truncate(n);
    keys
}

async fn read_ids(svc: &HerdrService, keys: &[ChatKey]) -> Vec<(ChatKey, Option<Vec<String>>)> {
    let _ = svc.watch(&owner(), keys).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let mut out = vec![];
    for k in keys {
        let ids = svc
            .chat(&owner(), k)
            .await
            .ok()
            .map(|c| c.messages.into_iter().map(|m| m.id).collect());
        out.push((k.clone(), ids));
    }
    out
}

async fn stability(n: usize, wait: u64) -> Result<bool, String> {
    let a = connect().await.map_err(|e| e.to_string())?;
    let ov = a.overview(&owner()).await.map_err(|e| e.to_string())?;
    let keys = pick_keys(&ov, n);
    let first = read_ids(&a, &keys).await;
    drop(a);
    tokio::time::sleep(Duration::from_secs(wait)).await;
    let b = connect().await.map_err(|e| e.to_string())?;
    let second = read_ids(&b, &keys).await;
    let (mut identical, mut append_only, mut unstable, mut unread) = (0, 0, 0, 0);
    let mut unread_kinds: Vec<&str> = vec![];
    for ((k, x), (_, y)) in first.iter().zip(second.iter()) {
        match (x, y) {
            (Some(x), Some(y)) if x == y => identical += 1,
            (Some(x), Some(y)) if y.starts_with(x) => append_only += 1,
            (Some(_), Some(_)) => unstable += 1,
            _ => {
                unread += 1;
                unread_kinds.push(if k.0.starts_with("p:") {
                    "coordinator"
                } else {
                    "task"
                });
            }
        }
    }
    let res = json!({"chats": keys.len(), "identical": identical, "append_only_growth": append_only,
        "unstable": unstable, "unread": unread, "unread_kinds": unread_kinds, "wait_secs": wait,
        "pass": identical + append_only + 1 >= keys.len() && unstable == 0});
    println!("{}", serde_json::to_string_pretty(&res).unwrap());
    Ok(res["pass"].as_bool().unwrap())
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let res: Result<bool, String> = async {
        match cmd {
            "overview" => {
                let svc = connect().await.map_err(|e| e.to_string())?;
                let o = svc.overview(&owner()).await.map_err(|e| e.to_string())?;
                println!("{}", serde_json::to_string_pretty(&overview_json(&o)).unwrap());
                Ok(true)
            }
            "chat" => {
                let key = args.get(1).ok_or("chat <key>")?;
                let svc = connect().await.map_err(|e| e.to_string())?;
                let c = svc.chat(&owner(), &ChatKey(key.clone())).await.map_err(|e| e.to_string())?;
                println!("{}", serde_json::to_string_pretty(&chat_json(&c)).unwrap());
                Ok(true)
            }
            "parity" => parity(&connect().await.map_err(|e| e.to_string())?).await,
            "stability" => {
                let n = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(20);
                let w = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(60);
                stability(n, w).await
            }
            "send" | "accept" => {
                let space = flag(&args, "--space").ok_or("--space <id> is required")?;
                let pos: Vec<&String> = {
                    let mut v = Vec::new();
                    let mut it = args.iter().skip(1);
                    while let Some(a) = it.next() {
                        if a == "--space" {
                            it.next();
                        } else {
                            v.push(a);
                        }
                    }
                    v
                };
                let want = if cmd == "send" { 2 } else { 1 };
                if pos.len() != want {
                    return Err("send <key> <text> --space <id> | accept <ref> --space <id>".into());
                }
                let target = pos[0].clone();
                let svc = connect().await.map_err(|e| e.to_string())?;
                let ov = svc.overview(&owner()).await.map_err(|e| e.to_string())?;
                if cmd == "send" {
                    let text = pos[1];
                    let in_space = ov.spaces.iter().any(|s| s.id.0 == space && s.coordinator.as_ref().map(|c| c.0.as_str()) == Some(target.as_str()))
                        || ov.tasks.iter().any(|t| t.space.0 == space && t.chat.as_ref().map(|c| c.0.as_str()) == Some(target.as_str()));
                    if !in_space {
                        return Err("that chat is not in the named space; refused".into());
                    }
                    svc.send(&owner(), &ChatKey(target), text).await.map_err(|e| e.to_string())?;
                } else {
                    if !ov.tasks.iter().any(|t| t.space.0 == space && t.reference == target) {
                        return Err("that task is not in the named space; refused".into());
                    }
                    svc.accept(&owner(), &target, None).await.map_err(|e| e.to_string())?;
                }
                println!("{{\"ok\":true}}");
                Ok(true)
            }
            "headless" => headless::main(&args).await,
            _ => Err("usage: moss-herdr-probe overview|chat <key>|parity|stability [n] [wait]|send <key> <text> --space <id>|accept <ref> --space <id>|headless --space <id> ...".into()),
        }
    }
    .await;
    match res {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    }
}
