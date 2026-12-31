//! Phase 2a PostgreSQL gate tests: spawned-agent privacy refusal, loopback relay enforcement,
//! LaunchSpec effort/decision propagation without credential leakage, standalone allowance
//! routing influence from server calls and agent turns.
use super::{gate_tests::spawn_recording_provider, select_agent_spawn_choice, AiStore};
use moss_platform_contracts::Actor;
use moss_platform_routing::{
    router::{DecideError, EffortLevel, RoutingError, RoutingTelemetryStore, TaskType, WindowKind},
    Capability, Tier, Turn, TurnRole, Usage,
};
use safety_core::{
    access::AccessContext,
    db::{Database, RuntimeRole},
    secret::{Secret as CoreSecret, SecretCipher, SecretFields},
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket},
    sync::{
        atomic::{AtomicUsize, Ordering as AtomicOrdering},
        Arc, Mutex,
    },
    time::Duration,
};
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn phase2a_postgres_spawn_privacy_relay_and_launch_effort() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let env_req = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
    let (root, conn) =
        tokio_postgres::connect(&env_req("JS48_BOOTSTRAP_URL"), tokio_postgres::NoTls)
            .await
            .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    root.execute("DELETE FROM app.ai_provider_configs", &[])
        .await
        .unwrap();

    let admin = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
         VALUES ($1, $2, 'P2a Admin', true, 'active')",
        &[&admin, &format!("p2a-{admin}@example.test")],
    )
    .await
    .unwrap();
    let app_db = Database::connect(&env_req("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let access = AccessContext::new(admin, "p2a-admin");

    let temp = std::env::temp_dir().join(format!("moss-p2a-gate-{}", Uuid::new_v4()));
    let runner_dir = temp.join("runner");
    std::fs::create_dir_all(&runner_dir).unwrap();
    let ai_hex = "42".repeat(32);
    moss_network::config::private_write(
        &temp.join("modules.json"),
        &serde_json::to_vec(&json!({
            "data": temp.join("data"),
            "connector_key": "ab".repeat(32),
            "ai_key": ai_hex,
        }))
        .unwrap(),
    )
    .unwrap();
    let cipher = Arc::new(SecretCipher::ai(&crate::modules::ai_keyring_env(&ai_hex)).unwrap());
    let secret_sentinel = "SENTINEL-P2A-PROVIDER-KEY-NEVER-LEAK";
    let sealed = cipher.seal(&SecretFields::new().with("apiKey", CoreSecret::new(secret_sentinel)));

    root.execute(
        "INSERT INTO app.ai_logical_models (id, family, supported_efforts, score_anchor_effort, benchmarks) \
         VALUES ('p2a-model', 'p2a-family', ARRAY['low','medium','high'], 'medium', \
                 '{\"intelligence\": 60.0}'::jsonb)",
        &[],
    )
    .await
    .unwrap();

    // 1. CLI-subscription agent is strictly Cloud even if its row was labelled local_only.
    let cli_id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
            auth_method, acp_agent_id, purpose, privacy_class, status) \
         VALUES ($1, $2, 'anthropic', 'CLI Claude', 'https://api.anthropic.com', $3, \
                 'cli', 'claude-acp', 'assistant', 'local_only', 'active')",
        &[&cli_id, &admin, &sealed],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, logical_model_id, \
            display_name, capabilities, status, tier, released_at) \
         VALUES ($1, $2, $3, 'cli-claude-m', 'p2a-model', 'CLI Claude', ARRAY['chat'], \
                 'active', 'interactive', '2026-12-30T00:00:00Z')",
        &[&Uuid::new_v4(), &cli_id, &admin],
    )
    .await
    .unwrap();
    let stored_privacy: String = root
        .query_one(
            "SELECT privacy_class FROM app.ai_provider_configs WHERE id = $1",
            &[&cli_id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        stored_privacy, "cloud",
        "CLI subscription rows are always Cloud"
    );

    {
        let cx = safety_core::db::DataContext::open(&app_db, &access)
            .await
            .unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.ai_routing_policies (owner_user_id, space_id, max_privacy) \
                 VALUES ($1, 'local-space', 'local_only')",
                &[&admin],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }

    let refused = select_agent_spawn_choice(
        &app_db,
        &access,
        Some(&runner_dir),
        Some("local-space"),
        TaskType::Build,
        Some(EffortLevel::High),
    )
    .await;
    assert!(
        matches!(
            refused,
            Err(DecideError::Routing(
                RoutingError::PrivacyBoundUnsatisfied { .. }
            ))
        ),
        "a LocalOnly space must refuse to spawn a CLI-subscription agent: {refused:?}"
    );
    // Disable the CLI route now so chat re-check inside the relay sees only OpenCode.
    root.execute(
        "UPDATE app.ai_provider_configs SET status = 'disabled' WHERE id = $1",
        &[&cli_id],
    )
    .await
    .unwrap();

    // 2. LocalOnly OpenCode owner spawn goes through runner_relay and refuses a remote URL
    //    with zero upstream bytes sent.
    let sock = UdpSocket::bind("0.0.0.0:0").unwrap();
    sock.connect("198.51.100.1:80").unwrap();
    let non_loopback = sock.local_addr().unwrap().ip();
    assert!(!non_loopback.is_loopback());
    let upstream = TcpListener::bind((non_loopback, 0)).unwrap();
    let upstream_port = upstream.local_addr().unwrap().port();
    let upstream_bytes = Arc::new(AtomicUsize::new(0));
    let upstream_sink = upstream_bytes.clone();
    upstream.set_nonblocking(true).unwrap();
    let upstream_thread = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            match upstream.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                    let mut buf = [0_u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    upstream_sink.fetch_add(n.max(1), AtomicOrdering::SeqCst);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    let opencode_id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
            auth_method, purpose, privacy_class, status) \
         VALUES ($1, $2, 'openai-compatible', 'Local OpenCode', $3, $4, \
                 'api_key', 'assistant', 'local_only', 'active')",
        &[
            &opencode_id,
            &admin,
            &format!("https://{non_loopback}:{upstream_port}/v1"),
            &sealed,
        ],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, logical_model_id, \
            display_name, capabilities, status, tier) \
         VALUES ($1, $2, $3, 'opencode-m', 'p2a-model', 'OpenCode', ARRAY['chat'], \
                 'active', 'interactive')",
        &[&Uuid::new_v4(), &opencode_id, &admin],
    )
    .await
    .unwrap();

    let choice = select_agent_spawn_choice(
        &app_db,
        &access,
        Some(&runner_dir),
        Some("local-space"),
        TaskType::Build,
        Some(EffortLevel::High),
    )
    .await
    .expect("LocalOnly OpenCode spawn is allowed through the relay");
    assert_eq!(choice.kind, "opencode");
    assert_eq!(choice.provider, Some(opencode_id));
    assert_eq!(choice.effort, Some(EffortLevel::High));
    assert!(choice.decision_id.is_some());
    assert_eq!(
        choice.privacy_class,
        moss_platform_routing::router::PrivacyClass::LocalOnly
    );

    let fake_prog = runner_dir.join("opencode");
    std::fs::write(&fake_prog, b"x").unwrap();
    crate::runner_config::apply(&runner_dir, &admin.to_string(), Some((&choice, &fake_prog)))
        .unwrap();
    let accounts_text = std::fs::read_to_string(runner_dir.join("accounts.json")).unwrap();
    let accounts: Value = serde_json::from_str(&accounts_text).unwrap();
    let entry = &accounts["accounts"][admin.to_string().as_str()];
    assert_eq!(entry["effort"], "high");
    assert_eq!(
        entry["decision_id"].as_str(),
        choice.decision_id.map(|id| id.to_string()).as_deref()
    );
    assert!(
        !accounts_text.contains(secret_sentinel),
        "provider credential leaked into accounts.json"
    );

    // A vendor-connected agent is refused under the same bound.
    let mut codex = choice.clone();
    codex.kind = "codex";
    let refused = crate::runner_credential::sync(&app_db, &runner_dir, &access, &codex)
        .await
        .expect_err("Codex must be refused under a local-only bound");
    assert!(
        refused
            .to_string()
            .contains("cannot run under a local-only or enclave"),
        "{refused}"
    );

    // Capture the runner IPC configure message: it must carry a loopback relay bearer, not
    // the provider secret, even though the admin owns the provider.
    moss_network::config::private_write(&runner_dir.join("runner.secret"), b"p2a-secret\n")
        .unwrap();
    let ipc_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let ipc_port = ipc_listener.local_addr().unwrap().port();
    moss_network::config::private_write(
        &runner_dir.join("runner.addr"),
        format!("tcp://127.0.0.1:{ipc_port}\n").as_bytes(),
    )
    .unwrap();
    let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured_sink = captured.clone();
    let ipc_thread = std::thread::spawn(move || {
        let (mut sock, _) = ipc_listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = BufReader::new(sock.try_clone().unwrap());
        for _ in 0..2 {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            captured_sink
                .lock()
                .unwrap()
                .push(serde_json::from_str(&line).unwrap());
        }
        writeln!(sock, "{}", json!({"event": "configured", "ok": true})).unwrap();
    });
    crate::runner_credential::sync(&app_db, &runner_dir, &access, &choice)
        .await
        .expect("LocalOnly OpenCode owner sync goes through relay");
    ipc_thread.join().unwrap();
    let msgs = captured.lock().unwrap().clone();
    let ipc_text = serde_json::to_string(&msgs).unwrap();
    assert!(!ipc_text.contains(secret_sentinel));
    let cred = &msgs[1]["credential"];
    assert_eq!(cred["type"], "compatible_relay");
    let relay_addr = cred["address"].as_str().unwrap().to_owned();
    let relay_token = cred["key"].as_str().unwrap().to_owned();
    assert!(relay_addr.starts_with("http://127.0.0.1:"));

    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let response = http
        .post(format!("{relay_addr}/v1/chat/completions"))
        .bearer_auth(&relay_token)
        .json(&json!({"model": "opencode-m", "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 502);
    upstream_thread.join().unwrap();
    assert_eq!(
        upstream_bytes.load(AtomicOrdering::SeqCst),
        0,
        "LocalOnly relay sent bytes to a non-loopback upstream"
    );

    let _ = std::fs::remove_dir_all(&temp);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn phase2a_postgres_standalone_allowances_influence_routing() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let env_req = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
    let (root, conn) =
        tokio_postgres::connect(&env_req("JS48_BOOTSTRAP_URL"), tokio_postgres::NoTls)
            .await
            .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    root.execute("DELETE FROM app.ai_provider_configs", &[])
        .await
        .unwrap();
    let admin = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
         VALUES ($1, $2, 'P2a Allowance Admin', true, 'active')",
        &[&admin, &format!("p2a-allow-{admin}@example.test")],
    )
    .await
    .unwrap();
    let app_db = Database::connect(&env_req("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let worker_url = env_req("JS48_WORKER_URL");
    let ai_hex = "42".repeat(32);
    let cipher = Arc::new(SecretCipher::ai(&crate::modules::ai_keyring_env(&ai_hex)).unwrap());
    let sealed = cipher.seal(&SecretFields::new().with("apiKey", CoreSecret::new("p2a-allow-key")));
    let store = AiStore::new(app_db.clone(), Some(cipher.clone()))
        .with_worker_url(Some(worker_url.clone()));
    let actor = Actor::from_authenticated_session(admin, Uuid::new_v4());

    let (a_addr, a_bytes, _) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "x-ratelimit-limit-requests: 10\r\nx-ratelimit-remaining-requests: 0\r\nx-ratelimit-reset-requests: 2d\r\n",
        json!({
            "choices": [{"message": {"content": "A reply"}}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        }),
    );
    let (b_addr, b_bytes, _) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "",
        json!({
            "choices": [{"message": {"content": "B reply"}}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        }),
    );
    let route_a = Uuid::new_v4();
    let route_b = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.ai_logical_models (id, family, benchmarks) \
         VALUES ('p2a-a', 'fam-a', '{\"intelligence\": 95.0}'::jsonb), \
                ('p2a-b', 'fam-b', '{\"intelligence\": 80.0}'::jsonb)",
        &[],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
            pricing, safety_cap_usd, price_locked, status) \
         VALUES ($1, $2, 'openai-compatible', 'Route A', $3, $4, \
                 '{\"freshInUsd\": 9.0, \"outUsd\": 9.0}'::jsonb, 1.0, true, 'active')",
        &[
            &route_a,
            &admin,
            &format!("http://127.0.0.1:{}/v1", a_addr.port()),
            &sealed,
        ],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
            pricing, safety_cap_usd, status) \
         VALUES ($1, $2, 'openai-compatible', 'Route B', $3, $4, \
                 '{\"freshInUsd\": 5.0, \"outUsd\": 5.0}'::jsonb, 1.0, 'active')",
        &[
            &route_b,
            &admin,
            &format!("http://127.0.0.1:{}/v1", b_addr.port()),
            &sealed,
        ],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, logical_model_id, \
            display_name, capabilities, status, tier, released_at) \
         VALUES ($1, $2, $3, 'model-a', 'p2a-a', 'A', ARRAY['summarization'], 'active', \
                 'interactive', '2026-12-30T00:00:00Z'), \
                ($4, $5, $3, 'model-b', 'p2a-b', 'B', ARRAY['summarization'], 'active', \
                 'interactive', '2026-12-01T00:00:00Z')",
        &[&Uuid::new_v4(), &route_a, &admin, &Uuid::new_v4(), &route_b],
    )
    .await
    .unwrap();

    let turns = [Turn {
        role: TurnRole::User,
        content: "summarize".into(),
    }];
    let (first_pick, first) = store
        .generate_background(
            actor,
            Capability::Summarization,
            Tier::Interactive,
            &turns,
            32,
        )
        .await;
    assert_eq!(first_pick.as_deref(), Some("model-a"));
    assert_eq!(first.unwrap().text, "A reply");
    assert!(a_bytes.load(AtomicOrdering::SeqCst) > 0);

    // Response headers and spend totals populate `ai_route_allowances`.
    let rows: Vec<(String, String, f64, Option<i64>)> = root
        .query(
            "SELECT source, window_kind, used_pct::float8, \
                    EXTRACT(EPOCH FROM reset_at)::bigint \
             FROM app.ai_route_allowances WHERE route_id = $1 ORDER BY source, window_kind",
            &[&route_a],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
        .collect();
    let probe = rows
        .iter()
        .find(|r| r.0 == "direct_probe")
        .expect("direct_probe row from response headers");
    assert_eq!(probe.1, "weekly", "2d reset classifies as weekly window");
    assert!((probe.2 - 100.0).abs() < 0.01);
    assert!(
        probe.3.is_some(),
        "reset timestamp parsed from response headers"
    );
    assert!(
        rows.iter()
            .any(|r| r.0 == "local_ledger" && r.1 == "monthly"),
        "local_ledger monthly row from spend totals: {rows:?}"
    );

    // The exhausted direct_probe window makes routing skip Route A for Route B.
    let before_a = a_bytes.load(AtomicOrdering::SeqCst);
    let (second_pick, second) = store
        .generate_background(
            actor,
            Capability::Summarization,
            Tier::Interactive,
            &turns,
            32,
        )
        .await;
    assert_eq!(second_pick.as_deref(), Some("model-b"));
    assert_eq!(second.unwrap().text, "B reply");
    assert_eq!(
        a_bytes.load(AtomicOrdering::SeqCst),
        before_a,
        "exhausted route must not receive a second call"
    );
    assert!(b_bytes.load(AtomicOrdering::SeqCst) > 0);

    // A finished agent turn moves the same totals, once, and the caps act on them.
    root.execute(
        "UPDATE app.ai_provider_configs SET trial_cap_usd = 10, safety_cap_usd = NULL \
         WHERE id = $1",
        &[&route_b],
    )
    .await
    .unwrap();
    let decision: Uuid = root
        .query_one(
            "SELECT decision_id FROM app.ai_decision_receipts \
             WHERE owner_user_id = $1 AND chosen_route_id = $2 \
             ORDER BY created_at DESC LIMIT 1",
            &[&admin, &route_b],
        )
        .await
        .unwrap()
        .get(0);
    let usage = Usage {
        input_tokens: Some(300_000),
        output_tokens: Some(0),
        ..Default::default()
    };
    for _ in 0..2 {
        store
            .record_turn_spend(actor, "p2a-turn-1", decision, "acp", usage)
            .await;
    }
    let turn = root
        .query_one(
            "SELECT count(*), COALESCE(SUM(estimated_usd), 0)::float8 FROM app.ai_spend_ledger \
             WHERE owner_user_id = $1 AND source = 'agent_runner' \
               AND external_call_id = 'p2a-turn-1'",
            &[&admin],
        )
        .await
        .unwrap();
    assert_eq!(turn.get::<_, i64>(0), 1, "one turn is charged once");
    assert!((turn.get::<_, f64>(1) - 1.5).abs() < 0.0001);

    let snapshot = store.snapshot(actor).await.unwrap();
    let budget = snapshot
        .readings
        .iter()
        .find(|(route, _)| route.id == route_b)
        .and_then(|(_, reading)| {
            reading
                .windows
                .iter()
                .find(|w| w.kind == WindowKind::Credits)
        })
        .expect("prepaid budget reading");
    assert!((budget.used_pct.unwrap() - 15.0).abs() < 0.1);

    // Spend past the budget. No monthly cap is set, so only the budget can refuse route B.
    let large = Usage {
        input_tokens: Some(2_000_000),
        output_tokens: Some(0),
        ..Default::default()
    };
    store
        .record_turn_spend(actor, "p2a-turn-2", decision, "acp", large)
        .await;

    let before_b = b_bytes.load(AtomicOrdering::SeqCst);
    let (_, third) = store
        .generate_background(
            actor,
            Capability::Summarization,
            Tier::Interactive,
            &turns,
            32,
        )
        .await;
    assert!(
        third.is_err(),
        "both routes are out, so the call is refused"
    );
    assert_eq!(b_bytes.load(AtomicOrdering::SeqCst), before_b);
}
