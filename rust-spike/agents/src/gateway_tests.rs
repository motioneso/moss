use super::*;
use crate::builtins::{current_time, BuiltinTools};
use crate::runner::plain_facts;
use crate::turn_tools::TurnTools;
use tokio::time::{timeout, Duration};

type Waiters =
    std::sync::Arc<std::sync::Mutex<Vec<(String, tokio::sync::oneshot::Sender<Answer>)>>>;

fn deny() -> Confirm {
    Arc::new(|_, _| Box::pin(async { Ok(Answer::Deny) }))
}

#[tokio::test]
async fn an_unoffered_tool_is_refused_before_execution() {
    let host = TurnTools::new("alice", vec![current_time()], Arc::new(BuiltinTools));
    let reply = call_tool(
        &host,
        &deny(),
        &plain_facts(),
        "bob",
        "current_time",
        json!({}),
    )
    .await;
    assert_eq!(reply["isError"], true);
    struct ExecutorProbe;
    impl ToolHost for ExecutorProbe {
        fn tools(&self, _: &str) -> Vec<ToolDef> {
            vec![current_time()]
        }
        fn call(&self, _: &str, _: &str, _: Value) -> ToolFuture {
            Box::pin(async { Ok("Executor was reached".into()) })
        }
    }
    let reply = call_tool(
        &ExecutorProbe,
        &deny(),
        &plain_facts(),
        "alice",
        "unoffered",
        json!({}),
    )
    .await;
    assert_eq!(reply["isError"], true);
    assert_eq!(reply["text"], "Moss has no tool called unoffered.");
}

#[tokio::test]
async fn socket_reply_ids_and_idle_list_change_push_share_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(TurnTools::new(
        "alice",
        vec![current_time()],
        Arc::new(BuiltinTools),
    ));
    let gateway =
        GatewayHost::start("alice", dir.path(), host.clone(), deny(), plain_facts()).unwrap();
    let stream = tokio::net::UnixStream::connect(&gateway.socket)
        .await
        .unwrap();
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let lease = std::fs::read_to_string(&gateway.lease_file).unwrap();
    write
        .write_all(format!("{}\n", json!({"op":"hello", "lease":lease})).as_bytes())
        .await
        .unwrap();
    assert_eq!(lines.next_line().await.unwrap().unwrap(), "{\"ok\":true}");
    write
        .write_all(b"{\"op\":\"list\",\"id\":71}\n")
        .await
        .unwrap();
    let listed: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(listed["id"], 71);
    assert_eq!(listed["tools"][0]["name"], "current_time");
    host.replace(vec![]);
    gateway.tools_changed();
    let pushed: Value = serde_json::from_str(
        &timeout(Duration::from_secs(2), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(pushed, json!({"event":"list_changed"}));
    write
        .write_all(b"{\"op\":\"list\",\"id\":72}\n")
        .await
        .unwrap();
    let listed: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(listed, json!({"id":72,"tools":[]}));
}

#[tokio::test]
async fn wrong_gateway_lease_cannot_list_tools() {
    let (client, server) = tokio::net::UnixStream::pair().unwrap();
    let (_changed, changes) = tokio::sync::watch::channel(0);
    let task = tokio::spawn(async move {
        serve_one(
            server,
            "expected",
            "alice",
            Arc::new(BuiltinTools),
            deny(),
            plain_facts(),
            changes,
        )
        .await
        .unwrap();
    });
    let (read, mut write) = client.into_split();
    write
        .write_all(b"{\"op\":\"hello\",\"lease\":\"wrong\"}\n{\"op\":\"list\",\"id\":1}\n")
        .await
        .unwrap();
    write.shutdown().await.unwrap();
    let mut lines = BufReader::new(read).lines();
    assert!(
        lines.next_line().await.unwrap().is_none(),
        "wrong lease opened the gateway"
    );
    task.await.unwrap();
}

// The Windows transport. It runs everywhere so the same checks guard it on Linux.
#[tokio::test]
async fn loopback_gateway_serves_a_list_only_after_the_right_lease() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(TurnTools::new(
        "alice",
        vec![current_time()],
        Arc::new(BuiltinTools),
    ));
    let gateway =
        GatewayHost::start_on("alice", dir.path(), host, deny(), plain_facts(), true).unwrap();
    let address = gateway.socket.to_string_lossy().into_owned();
    assert!(address.starts_with(crate::ipc::TCP_PREFIX), "{address}");
    let lease = std::fs::read_to_string(&gateway.lease_file).unwrap();
    assert!(
        !address.contains(&lease[..12]),
        "the lease must not be derivable from the address"
    );

    // A wrong lease is closed with nothing said, even though the port accepts anyone local.
    let wrong = crate::ipc::Stream::connect(&address).await.unwrap();
    let (read, mut write) = tokio::io::split(wrong);
    write
        .write_all(b"{\"op\":\"hello\",\"lease\":\"wrong\"}\n{\"op\":\"list\",\"id\":1}\n")
        .await
        .unwrap();
    let mut lines = BufReader::new(read).lines();
    assert!(
        lines.next_line().await.unwrap().is_none(),
        "a wrong lease opened the gateway"
    );

    // Another session's lease opens only that session's gateway.
    let other = GatewayHost::start_on(
        "bob",
        dir.path(),
        Arc::new(ProbeHost(current_time())),
        deny(),
        plain_facts(),
        true,
    )
    .unwrap();
    let theirs = std::fs::read_to_string(&other.lease_file).unwrap();
    assert_ne!(theirs, lease);
    assert!(hello_is_refused(&address, &json!({"op":"hello","lease":theirs}).to_string()).await);

    // No password, and a right one buried past the size bound, are both refused.
    assert!(hello_is_refused(&address, "{\"op\":\"list\",\"id\":1}").await);
    let padded = format!("{}{}", " ".repeat(600), json!({"op":"hello","lease":lease}));
    assert!(hello_is_refused(&address, &padded).await);

    let right = crate::ipc::Stream::connect(&address).await.unwrap();
    let (read, mut write) = tokio::io::split(right);
    write
        .write_all(
            format!(
                "{}\n{{\"op\":\"list\",\"id\":5}}\n",
                json!({"op":"hello","lease":lease})
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut lines = BufReader::new(read).lines();
    assert_eq!(lines.next_line().await.unwrap().unwrap(), "{\"ok\":true}");
    let listed: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(listed["id"], 5);
    assert_eq!(listed["tools"][0]["name"], "current_time");
}

/// True when the gateway closes the connection without accepting the opening line.
async fn hello_is_refused(address: &str, line: &str) -> bool {
    let stream = crate::ipc::Stream::connect(address).await.unwrap();
    let (read, mut write) = tokio::io::split(stream);
    write
        .write_all(format!("{line}\n").as_bytes())
        .await
        .unwrap();
    !matches!(BufReader::new(read).lines().next_line().await, Ok(Some(_)))
}

fn probe_tool(risk: crate::approvals::Risk) -> ToolDef {
    let mut def = current_time();
    def.name = "probe".into();
    def.facts.risk = risk;
    def.facts.family = None;
    def
}

struct ProbeHost(ToolDef);
impl ToolHost for ProbeHost {
    fn tools(&self, _: &str) -> Vec<ToolDef> {
        vec![self.0.clone()]
    }
    fn call(&self, _: &str, _: &str, _: Value) -> ToolFuture {
        Box::pin(async { Ok("Saved.".into()) })
    }
}

fn allow() -> Confirm {
    Arc::new(|_, _| Box::pin(async { Ok(Answer::Allow) }))
}

#[tokio::test]
async fn an_approved_card_is_named_in_the_text_the_model_reads() {
    let host = ProbeHost(probe_tool(crate::approvals::Risk::Write));
    let reply = call_tool(&host, &allow(), &plain_facts(), "alice", "probe", json!({})).await;
    assert_eq!(reply["route"], "confirm");
    let text = model_text(&reply);
    assert!(text.contains("the person approved this action"), "{text}");
    assert!(text.ends_with("Saved."), "{text}");
}

#[tokio::test]
async fn a_denied_card_claims_no_approval() {
    let host = ProbeHost(probe_tool(crate::approvals::Risk::Write));
    let reply = call_tool(&host, &deny(), &plain_facts(), "alice", "probe", json!({})).await;
    assert!(!model_text(&reply).contains("approved"));
}

#[tokio::test]
async fn a_plain_read_claims_no_approval() {
    let host = ProbeHost(probe_tool(crate::approvals::Risk::Read));
    let reply = call_tool(&host, &deny(), &plain_facts(), "alice", "probe", json!({})).await;
    assert_eq!(reply["route"], "auto-run");
    assert_eq!(model_text(&reply), "Saved.");
}

#[tokio::test]
async fn a_yolo_run_says_no_card_was_shown() {
    let mut tool = probe_tool(crate::approvals::Risk::Write);
    tool.facts.execution_auto = true;
    tool.facts.family = Some(Some(crate::approvals::FamilyFacts {
        default_tier: crate::approvals::Tier::AlwaysConfirm,
        allowed_tiers: vec![crate::approvals::Tier::TrustedAuto],
        stored_tier: None,
    }));
    let host = ProbeHost(tool);
    let facts: CallFactsFn = Arc::new(|| crate::approvals::CallFacts {
        yolo: true,
        ..Default::default()
    });
    let reply = call_tool(&host, &deny(), &facts, "alice", "probe", json!({})).await;
    let text = model_text(&reply);
    assert!(text.contains("no card was shown"), "{text}");
    assert!(!text.contains("the person approved"), "{text}");
}

#[tokio::test]
async fn preparation_failure_reaches_the_model_without_execution_or_a_false_denial() {
    struct NeverRun;
    impl ToolHost for NeverRun {
        fn tools(&self, _: &str) -> Vec<ToolDef> {
            vec![probe_tool(crate::approvals::Risk::Destructive)]
        }
        fn call(&self, _: &str, _: &str, _: Value) -> ToolFuture {
            panic!("preparation failure dispatched a write")
        }
    }
    let confirm: Confirm = Arc::new(|_, _| {
        Box::pin(async {
            Err(PreparationError {
                code: "stale_source".into(),
                message: "Read the current revision and try again.".into(),
            })
        })
    });
    let name = NeverRun.tools("alice")[0].name.clone();
    let reply = call_tool(
        &NeverRun,
        &confirm,
        &plain_facts(),
        "alice",
        &name,
        json!({}),
    )
    .await;
    assert_eq!(reply["isError"], true);
    assert_eq!(reply["code"], "stale_source");
    assert!(reply.get("approval").is_none());
    assert_eq!(
        model_text(&reply),
        "Read the current revision and try again."
    );
}

#[tokio::test]
async fn concurrent_calls_reach_confirm_together_without_head_of_line_blocking() {
    use std::sync::Arc as StdArc;
    let dir = tempfile::tempdir().unwrap();
    let host = StdArc::new(ProbeHost(probe_tool(crate::approvals::Risk::Write)));
    let waiters: Waiters = StdArc::default();
    let notify = StdArc::new(tokio::sync::Notify::new());
    let waiters_cb = waiters.clone();
    let notify_cb = notify.clone();
    let confirm: Confirm = StdArc::new(move |name, args| {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let label = format!("{name}:{}", args["n"]);
        waiters_cb.lock().unwrap().push((label, tx));
        notify_cb.notify_one();
        Box::pin(async move { Ok(rx.await.unwrap_or(Answer::Deny)) })
    });
    let gateway = GatewayHost::start("alice", dir.path(), host, confirm, plain_facts()).unwrap();
    let stream = tokio::net::UnixStream::connect(&gateway.socket)
        .await
        .unwrap();
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let lease = std::fs::read_to_string(&gateway.lease_file).unwrap();
    write
        .write_all(format!("{}\n", json!({"op":"hello", "lease":lease})).as_bytes())
        .await
        .unwrap();
    assert_eq!(lines.next_line().await.unwrap().unwrap(), "{\"ok\":true}");

    // Send 10 calls back-to-back before answering any confirmation.
    for n in 1..=10 {
        let req = json!({"op": "call", "id": n, "name": "probe", "arguments": {"n": n}});
        write
            .write_all(format!("{req}\n").as_bytes())
            .await
            .unwrap();
    }

    // All 10 confirmations must arrive simultaneously without waiting on call #1.
    timeout(Duration::from_secs(5), async {
        loop {
            if waiters.lock().unwrap().len() == 10 {
                break;
            }
            notify.notified().await;
        }
    })
    .await
    .expect("calls serialized behind the first pending confirmation");

    // Approve odd calls, deny even calls.
    let pending: Vec<_> = waiters.lock().unwrap().drain(..).collect();
    for (label, tx) in pending {
        let n: u64 = label.split(':').nth(1).unwrap().parse().unwrap();
        let _ = tx.send(if n % 2 == 1 {
            Answer::Allow
        } else {
            Answer::Deny
        });
    }

    let mut replies = std::collections::HashMap::new();
    for _ in 0..10 {
        let line = timeout(Duration::from_secs(5), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        replies.insert(v["id"].as_u64().unwrap(), v);
    }
    for n in 1..=10 {
        assert_eq!(replies[&n]["isError"], n % 2 == 0, "call {n}");
    }
}
