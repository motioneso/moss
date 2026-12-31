//! Real PostgreSQL (`FORCE RLS`) + live HTTP stand-ins + `runner_config` + `runner_relay` proof
//! covering all Phase 1 requirements and negative controls. Run via `scripts/run-gate.sh`.
use super::AiStore;
use moss_platform_contracts::Actor;
use moss_platform_routing::{Capability, Tier, Turn, TurnRole};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database, RuntimeRole},
    secret::{Secret as CoreSecret, SecretCipher, SecretFields},
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
    sync::{
        atomic::{AtomicUsize, Ordering as AtomicOrdering},
        Arc, Mutex,
    },
    time::Duration,
};
use uuid::Uuid;

pub(super) fn spawn_recording_provider(
    bind_ip: IpAddr,
    extra_headers: &'static str,
    reply_json: Value,
) -> (
    SocketAddr,
    Arc<AtomicUsize>,
    Arc<Mutex<Vec<(String, Vec<(String, String)>, Value)>>>,
) {
    let listener = TcpListener::bind((bind_ip, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let bytes = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let bytes_sink = bytes.clone();
    let seen_sink = seen.clone();
    let body_text = reply_json.to_string();
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            let first_n = reader.read_line(&mut req_line).unwrap_or(0);
            let path = req_line.split_whitespace().nth(1).unwrap_or("").to_owned();
            let mut headers = Vec::new();
            let mut content_len = 0_usize;
            let mut header_bytes = first_n;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).unwrap_or(0);
                header_bytes += n;
                if n == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim().to_owned();
                    if key == "content-length" {
                        content_len = val.parse().unwrap_or(0);
                    }
                    headers.push((key, val));
                }
            }
            let mut payload = vec![0_u8; content_len];
            let _ = reader.read_exact(&mut payload);
            bytes_sink.fetch_add((header_bytes + content_len).max(1), AtomicOrdering::SeqCst);
            let parsed = serde_json::from_slice(&payload).unwrap_or(Value::Null);
            seen_sink.lock().unwrap().push((path, headers, parsed));
            let mut writer = stream;
            let _ = write!(
                writer,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n{extra_headers}content-length: {}\r\nconnection: close\r\n\r\n{body_text}",
                body_text.len()
            );
        }
    });
    (addr, bytes, seen)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn phase1_postgres_subscriptions_privacy_shadow_relay_and_receipts() {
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
    let member = Uuid::new_v4();
    for (id, name, is_admin) in [(admin, "P1 Admin", true), (member, "P1 Member", false)] {
        root.execute(
            "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
             VALUES ($1, $2, $3, $4, 'active')",
            &[&id, &format!("p1-{id}@example.test"), &name, &is_admin],
        )
        .await
        .unwrap();
    }

    let app_db = Database::connect(&env_req("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();

    let ai_hex = "42".repeat(32);
    let cipher = Arc::new(SecretCipher::ai(&crate::modules::ai_keyring_env(&ai_hex)).unwrap());
    let sentinel_secret = "SENTINEL-SECRET-KEY-804-NEVER-LEAK";
    let sentinel_prompt = "SENTINEL-PRIVATE-PROMPT-804-NEVER-LEAK";
    let sealed_sub = cipher
        .seal(&SecretFields::new().with("apiKey", CoreSecret::new("sk-ant-oat-sub-token-804")));
    let sealed_api =
        cipher.seal(&SecretFields::new().with("apiKey", CoreSecret::new(sentinel_secret)));
    let sealed_empty = cipher.seal(&SecretFields::new().with("apiKey", CoreSecret::new("")));

    let store = AiStore::new(app_db.clone(), Some(cipher.clone()))
        .with_worker_url(Some(env_req("JS48_WORKER_URL")));
    let admin_actor = Actor::from_authenticated_session(admin, Uuid::new_v4());
    let admin_access = AccessContext::new(admin, "p1-admin");
    let member_access = AccessContext::new(member, "p1-member");

    // -------------------------------------------------------------------------
    // 1. Existing & newly added `AnthropicSubscription` both serve background
    //    calls with zero opt-in; CLI-only `codex-acp` and an unknown CLI agent
    //    (`goose-acp`) are skipped (`no_background_path`) and receive 0 bytes.
    // -------------------------------------------------------------------------
    let (sub_addr, sub_bytes, sub_seen) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "anthropic-ratelimit-unified-5h-utilization: 0.25\r\nanthropic-ratelimit-unified-5h-reset: 1999999999\r\n",
        json!({
            "content": [{"type": "text", "text": "{\"summary\":\"ok\"}"}],
            "usage": {"input_tokens": 12, "output_tokens": 8, "cache_read_input_tokens": 30}
        }),
    );
    let (cli_trap_addr, cli_trap_bytes, _) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "",
        json!({"choices": [{"message": {"content": "must-never-hit"}}]}),
    );

    let existing_sub = Uuid::new_v4();
    let new_sub = Uuid::new_v4();
    let codex_cli = Uuid::new_v4();
    let unknown_cli = Uuid::new_v4();

    // Existing AnthropicSubscription: active model with only `chat` listed (no manual opt-in).
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
            auth_method, acp_agent_id, status) \
         VALUES ($1, $2, 'anthropic', 'Existing Claude', $3, $4, 'cli', 'claude-acp', 'active')",
        &[
            &existing_sub,
            &admin,
            &format!("http://127.0.0.1:{}", sub_addr.port()),
            &sealed_sub,
        ],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, display_name, \
            capabilities, status, tier) \
         VALUES ($1, $2, $3, 'existing-sub-model', 'Existing Sub', ARRAY['chat'], 'active', 'economy')",
        &[&Uuid::new_v4(), &existing_sub, &admin],
    )
    .await
    .unwrap();

    // Newly added AnthropicSubscription: freshly discovered `disabled` model (zero opt-in).
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
            auth_method, acp_agent_id, status) \
         VALUES ($1, $2, 'anthropic', 'New Claude', $3, $4, 'cli', 'claude-acp', 'active')",
        &[
            &new_sub,
            &admin,
            &format!("http://127.0.0.1:{}", sub_addr.port()),
            &sealed_sub,
        ],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, display_name, \
            capabilities, status, tier) \
         VALUES ($1, $2, $3, 'newly-added-sub-model', 'New Sub', ARRAY['chat'], 'disabled', 'economy')",
        &[&Uuid::new_v4(), &new_sub, &admin],
    )
    .await
    .unwrap();

    // CLI-only `codex-acp` and unknown CLI agent `goose-acp`: pointed at `cli_trap_addr`.
    for (pid, pkind, agent_id, mname) in [
        (
            codex_cli,
            "openai-compatible",
            "codex-acp",
            "codex-cli-model",
        ),
        (unknown_cli, "google", "goose-acp", "goose-cli-model"),
    ] {
        root.execute(
            "INSERT INTO app.ai_provider_configs \
               (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
                auth_method, acp_agent_id, status) \
             VALUES ($1, $2, $3::text::app.ai_provider_kind, $4, $5, $6, 'cli', $4, 'active')",
            &[
                &pid,
                &admin,
                &pkind,
                &agent_id,
                &format!("http://127.0.0.1:{}", cli_trap_addr.port()),
                &sealed_empty,
            ],
        )
        .await
        .unwrap();
        root.execute(
            "INSERT INTO app.ai_configured_models \
               (id, provider_config_id, owner_user_id, provider_model_id, display_name, \
                capabilities, status, tier) \
             VALUES ($1, $2, $3, $4, $4, ARRAY['chat', 'summarization', 'json'], 'active', 'economy')",
            &[&Uuid::new_v4(), &pid, &admin, &mname],
        )
        .await
        .unwrap();
    }

    let turns = [Turn {
        role: TurnRole::User,
        content: sentinel_prompt.into(),
    }];

    // Disable `new_sub` first to verify `existing_sub` serves background Summarization & Json.
    root.execute(
        "UPDATE app.ai_provider_configs SET status = 'disabled' WHERE id = $1",
        &[&new_sub],
    )
    .await
    .unwrap();
    let (picked_existing, res_existing) = store
        .generate_background(
            admin_actor,
            Capability::Summarization,
            Tier::Economy,
            &turns,
            64,
        )
        .await;
    assert_eq!(picked_existing.as_deref(), Some("existing-sub-model"));
    let gen_existing = res_existing.expect("existing AnthropicSubscription must serve background");
    assert_eq!(gen_existing.usage.unwrap().cached_input_tokens, Some(30));
    {
        let calls = sub_seen.lock().unwrap();
        assert_eq!(calls[0].0, "/v1/messages");
        assert!(calls[0]
            .1
            .iter()
            .any(|(k, v)| k == "anthropic-beta" && v.contains("oauth-2025-04-20")));
    }

    // Now disable `existing_sub` and enable `new_sub` (whose discovered model is still `disabled`
    // with zero opt-in): verify `new_sub` serves background Json & Summarization calls!
    root.execute(
        "UPDATE app.ai_provider_configs SET status = 'disabled' WHERE id = $1",
        &[&existing_sub],
    )
    .await
    .unwrap();
    root.execute(
        "UPDATE app.ai_provider_configs SET status = 'active' WHERE id = $1",
        &[&new_sub],
    )
    .await
    .unwrap();
    let (picked_new, res_new) = store
        .generate_background(admin_actor, Capability::Json, Tier::Economy, &turns, 64)
        .await;
    assert_eq!(picked_new.as_deref(), Some("newly-added-sub-model"));
    assert!(
        res_new.is_ok(),
        "newly added AnthropicSubscription must serve background with no opt-in"
    );

    // Disable `new_sub` leaving only `codex-acp` and `goose-acp` active: must fail closed with
    // zero bytes sent to `cli_trap_addr`.
    root.execute(
        "UPDATE app.ai_provider_configs SET status = 'disabled' WHERE id = $1",
        &[&new_sub],
    )
    .await
    .unwrap();
    let (picked_none, res_none) = store
        .generate_background(
            admin_actor,
            Capability::Summarization,
            Tier::Economy,
            &turns,
            64,
        )
        .await;
    assert!(picked_none.is_none() && res_none.is_err());
    assert_eq!(
        cli_trap_bytes.load(AtomicOrdering::SeqCst),
        0,
        "CLI-only codex-acp and unknown ACP agents must never be sent to HTTP adapter"
    );
    assert!(sub_bytes.load(AtomicOrdering::SeqCst) > 0);

    // -------------------------------------------------------------------------
    // 2. Shadow ranking + rate-limit headers (`direct_probe`) + `local_ledger`
    //    + cached/reasoning token spend + zero secrets/prompts in receipts
    //    + hard privacy bounds and safety caps enforced LIVE during shadow mode.
    // -------------------------------------------------------------------------
    let (incumbent_addr, incumbent_bytes, _) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "x-ratelimit-limit-requests: 100\r\nx-ratelimit-remaining-requests: 60\r\nx-ratelimit-reset-requests: 30m0s\r\n",
        json!({
            "choices": [{"message": {"content": "incumbent reply"}}],
            "usage": {
                "prompt_tokens": 1_000,
                "completion_tokens": 500,
                "prompt_tokens_details": {"cached_tokens": 600},
                "completion_tokens_details": {"reasoning_tokens": 200}
            }
        }),
    );
    let (challenger_addr, challenger_bytes, _) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "",
        json!({"choices": [{"message": {"content": "challenger reply"}}]}),
    );

    root.execute(
        "INSERT INTO app.ai_logical_models (id, family, benchmarks) \
         VALUES ('logical-incumbent', 'fam-a', '{\"intelligence\": 55.0}'::jsonb), \
                ('logical-challenger', 'fam-b', '{\"intelligence\": 97.0}'::jsonb)",
        &[],
    )
    .await
    .unwrap();

    let route_incumbent = Uuid::new_v4();
    let route_challenger = Uuid::new_v4();
    // Incumbent has newer `released_at` (so incumbent ladder prefers it), while Challenger has
    // higher intelligence benchmark (so Picker v2 shadow ranker prefers Challenger) and low cost.
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
            is_instance_default, pricing, safety_cap_usd, status) \
         VALUES ($1, $2, 'openai-compatible', 'Incumbent Shared', $3, $4, true, \
                 '{\"freshInUsd\": 100.0, \"cachedInUsd\": 10.0, \"outUsd\": 200.0, \"reasoningUsd\": 300.0}'::jsonb, \
                 1.00, 'active')",
        &[
            &route_incumbent,
            &admin,
            &format!("http://127.0.0.1:{}", incumbent_addr.port()),
            &sealed_api,
        ],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, logical_model_id, \
            display_name, capabilities, status, tier, allow_user_override, released_at) \
         VALUES ($1, $2, $3, 'incumbent-v1', 'logical-incumbent', 'Incumbent', \
                 ARRAY['chat', 'summarization', 'json'], 'active', 'interactive', true, \
                 '2026-12-20T00:00:00Z')",
        &[&Uuid::new_v4(), &route_incumbent, &admin],
    )
    .await
    .unwrap();

    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
            is_instance_default, pricing, status) \
         VALUES ($1, $2, 'openai-compatible', 'Challenger Shared', $3, $4, false, \
                 '{\"freshInUsd\": 1.0, \"outUsd\": 2.0}'::jsonb, 'active')",
        &[
            &route_challenger,
            &admin,
            &format!("http://127.0.0.1:{}", challenger_addr.port()),
            &sealed_api,
        ],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, logical_model_id, \
            display_name, capabilities, status, tier, allow_user_override, released_at) \
         VALUES ($1, $2, $3, 'challenger-v2', 'logical-challenger', 'Challenger', \
                 ARRAY['chat', 'summarization', 'json'], 'active', 'interactive', true, \
                 '2026-11-01T00:00:00Z')",
        &[&Uuid::new_v4(), &route_challenger, &admin],
    )
    .await
    .unwrap();

    let (chosen_name, shadow_res) = store
        .generate_background(
            admin_actor,
            Capability::Summarization,
            Tier::Interactive,
            &turns,
            64,
        )
        .await;
    assert_eq!(chosen_name.as_deref(), Some("incumbent-v1"));
    assert_eq!(shadow_res.unwrap().text, "incumbent reply");
    assert_eq!(challenger_bytes.load(AtomicOrdering::SeqCst), 0);

    // Verify shadow receipt recorded incumbent as `chosen` and challenger as `shadow_choice_json`.
    let receipt_row = root
        .query_one(
            "SELECT chosen_route_id, chosen_provider_model_id, shadow_choice_json \
             FROM app.ai_decision_receipts \
             WHERE owner_user_id = $1 AND chosen_route_id = $2 \
             ORDER BY created_at DESC LIMIT 1",
            &[&admin, &route_incumbent],
        )
        .await
        .unwrap();
    let shadow_json: Value = receipt_row.get(2);
    assert_eq!(
        shadow_json["route"]["id"].as_str(),
        Some(route_challenger.to_string().as_str()),
        "shadow_choice_json must record Picker v2's higher-quality challenger: {shadow_json}"
    );
    assert_eq!(shadow_json["providerModelId"], "challenger-v2");

    // Verify spend ledger captured fresh/cached/out/reasoning tokens & rolled up totals.
    let ledger_row = root
        .query_one(
            "SELECT tokens_in_fresh, tokens_in_cached, tokens_out, tokens_reasoning, \
                    estimated_usd::float8 \
             FROM app.ai_spend_ledger WHERE route_id = $1",
            &[&route_incumbent],
        )
        .await
        .unwrap();
    assert_eq!(
        (
            ledger_row.get::<_, Option<i64>>(0),
            ledger_row.get::<_, Option<i64>>(1),
            ledger_row.get::<_, Option<i64>>(2),
            ledger_row.get::<_, Option<i64>>(3),
        ),
        (Some(400), Some(600), Some(300), Some(200))
    );
    assert!(ledger_row.get::<_, f64>(4) > 0.16);

    // Verify BOTH `direct_probe` (from x-ratelimit-* headers) and `local_ledger` (from
    // `ai_route_spend_totals` vs `safety_cap_usd`) rows exist in `app.ai_route_allowances`.
    let allowance_sources: Vec<(String, String, f64)> = root
        .query(
            "SELECT source, window_kind, used_pct::float8 FROM app.ai_route_allowances \
             WHERE route_id = $1 ORDER BY source",
            &[&route_incumbent],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1), r.get(2)))
        .collect();
    assert!(
        allowance_sources
            .iter()
            .any(|(s, k, u)| s == "direct_probe" && k == "five_hour" && (*u - 40.0).abs() < 0.01),
        "missing direct_probe allowance: {allowance_sources:?}"
    );
    assert!(
        allowance_sources
            .iter()
            .any(|(s, k, u)| s == "local_ledger" && k == "monthly" && *u > 16.0),
        "missing local_ledger allowance: {allowance_sources:?}"
    );

    // -------------------------------------------------------------------------
    // 3. Member shared-route call stays on `runner_relay` without exposing
    //    owner secret; shadow receipts contain ZERO secrets or prompts.
    // -------------------------------------------------------------------------
    let temp = std::env::temp_dir().join(format!("moss-p1-gate-{}", Uuid::new_v4()));
    let runner_dir = temp.join("runner");
    std::fs::create_dir_all(&runner_dir).unwrap();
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
    moss_network::config::private_write(&runner_dir.join("runner.secret"), b"gate-runner-secret\n")
        .unwrap();

    let ipc_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let ipc_port = ipc_listener.local_addr().unwrap().port();
    moss_network::config::private_write(
        &runner_dir.join("runner.addr"),
        format!("tcp://127.0.0.1:{ipc_port}\n").as_bytes(),
    )
    .unwrap();
    let captured_ipc = Arc::new(Mutex::new(Vec::<Value>::new()));
    let ipc_sink = captured_ipc.clone();
    let ipc_thread = std::thread::spawn(move || {
        let (mut sock, _) = ipc_listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = BufReader::new(sock.try_clone().unwrap());
        for _ in 0..2 {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            ipc_sink
                .lock()
                .unwrap()
                .push(serde_json::from_str(&line).unwrap());
        }
        writeln!(sock, "{}", json!({"event": "configured", "ok": true})).unwrap();
    });

    // Disable CLI-only logins so member gets the admin's shared `route_incumbent` via `opencode`.
    root.execute(
        "UPDATE app.ai_provider_configs SET status = 'disabled' WHERE auth_method = 'cli'",
        &[],
    )
    .await
    .unwrap();

    let member_choice =
        crate::runner_config::read_choice(&app_db, &member_access, Some(&runner_dir))
            .await
            .expect("member chat choice via unified router");
    assert_eq!(member_choice.kind, "opencode");
    assert_eq!(member_choice.provider, Some(route_incumbent));
    assert_eq!(member_choice.model.as_deref(), Some("incumbent-v1"));
    assert!(member_choice.shared && member_choice.ready);

    let fake_prog = runner_dir.join("opencode");
    std::fs::write(&fake_prog, b"x").unwrap();
    crate::runner_config::apply(
        &runner_dir,
        &member.to_string(),
        Some((&member_choice, &fake_prog)),
    )
    .unwrap();
    crate::runner_credential::sync(&app_db, &runner_dir, &member_access, &member_choice)
        .await
        .expect("member credential sync onto relay");
    ipc_thread.join().unwrap();

    let accounts_text = std::fs::read_to_string(runner_dir.join("accounts.json")).unwrap();
    let ipc_msgs = captured_ipc.lock().unwrap().clone();
    let ipc_text = serde_json::to_string(&ipc_msgs).unwrap();
    assert!(!accounts_text.contains(sentinel_secret));
    assert!(
        !ipc_text.contains(sentinel_secret),
        "owner secret leaked over member runner IPC: {ipc_text}"
    );
    let relay_cred = &ipc_msgs[1]["credential"];
    assert_eq!(relay_cred["type"], "compatible_relay");
    let relay_addr = relay_cred["address"].as_str().unwrap().to_owned();
    let relay_token = relay_cred["key"].as_str().unwrap().to_owned();
    assert!(relay_addr.starts_with("http://127.0.0.1:"));

    // Live HTTP call from the member's agent through `runner_relay`!
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let relay_resp = http
        .post(format!("{relay_addr}/v1/chat/completions"))
        .bearer_auth(&relay_token)
        .json(&json!({"model": "incumbent-v1", "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(relay_resp.status(), 200);
    let relay_body = relay_resp.text().await.unwrap();
    assert!(relay_body.contains("incumbent reply"));
    assert!(!relay_body.contains(sentinel_secret));

    // -------------------------------------------------------------------------
    // 4. Hard safety cap & hard privacy bound remain enforced LIVE while
    //    shadow ranking is on (blocking both `generate_background` and
    //    `runner_config::read_choice` / `runner_relay`).
    // -------------------------------------------------------------------------
    // Tighten `route_incumbent` safety cap below its already-recorded spend (~$0.166) and pin it.
    root.execute(
        "UPDATE app.ai_provider_configs SET safety_cap_usd = 0.05 WHERE id = $1",
        &[&route_incumbent],
    )
    .await
    .unwrap();
    {
        let cx = DataContext::open(&app_db, &member_access).await.unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.ai_routing_policies \
                   (owner_user_id, pin_route_source, pin_route_id) \
                 VALUES ($1, 'provider', $2)",
                &[&member, &route_incumbent],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }
    let before_incumbent = incumbent_bytes.load(AtomicOrdering::SeqCst);
    assert!(
        crate::runner_config::read_choice(&app_db, &member_access, Some(&runner_dir))
            .await
            .is_none(),
        "pinned route over safety_cap_usd must fail closed under shadow ranking"
    );
    // Live `runner_relay` also immediately refuses the member's previously issued grant!
    let capped_relay = http
        .post(format!("{relay_addr}/v1/chat/completions"))
        .bearer_auth(&relay_token)
        .json(&json!({"model": "incumbent-v1", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(capped_relay.status(), 502);
    assert_eq!(
        incumbent_bytes.load(AtomicOrdering::SeqCst),
        before_incumbent,
        "over-cap route must receive zero upstream bytes"
    );

    // Replace member's pin with an `Enclave` privacy bound: both `Cloud` routes must be refused
    // live with zero bytes sent.
    {
        let cx = DataContext::open(&app_db, &member_access).await.unwrap();
        cx.db()
            .execute("DELETE FROM app.ai_routing_policies", &[])
            .await
            .unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.ai_routing_policies (owner_user_id, max_privacy) \
                 VALUES ($1, 'enclave')",
                &[&member],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }
    let member_actor = Actor::from_authenticated_session(member, Uuid::new_v4());
    let (_, enclave_bg) = store
        .generate_background(
            member_actor,
            Capability::Summarization,
            Tier::Interactive,
            &turns,
            64,
        )
        .await;
    assert!(enclave_bg.is_err());
    assert!(
        crate::runner_config::read_choice(&app_db, &member_access, Some(&runner_dir))
            .await
            .is_none()
    );
    assert_eq!(challenger_bytes.load(AtomicOrdering::SeqCst), 0);
    assert_eq!(
        incumbent_bytes.load(AtomicOrdering::SeqCst),
        before_incumbent
    );

    // Transport `LocalOnly` DNS-rebinding negative control through `AiStore` + real Postgres
    // trigger (`ollama` on `http://localhost:<port>` gets `privacy_class = 'local_only'`).
    let ollama_id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, status) \
         VALUES ($1, $2, 'ollama', 'Local Ollama', $3, $4, 'active')",
        &[
            &ollama_id,
            &admin,
            &format!("http://localhost:{}", challenger_addr.port()),
            &sealed_empty,
        ],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, display_name, \
            capabilities, status, tier) \
         VALUES ($1, $2, $3, 'local-llama', 'Local', ARRAY['summarization'], 'active', 'economy')",
        &[&Uuid::new_v4(), &ollama_id, &admin],
    )
    .await
    .unwrap();
    let rebound_ip: IpAddr = "198.51.100.42".parse().unwrap();
    let rebound_store = store.clone().with_resolver(Arc::new(move |_, port| {
        Ok(vec![SocketAddr::new(rebound_ip, port)])
    }));
    {
        let cx = DataContext::open(&app_db, &admin_access).await.unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.ai_routing_policies (owner_user_id, max_privacy) \
                 VALUES ($1, 'local_only')",
                &[&admin],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }
    let (_, rebound_res) = rebound_store
        .generate_background(
            admin_actor,
            Capability::Summarization,
            Tier::Economy,
            &turns,
            32,
        )
        .await;
    assert!(
        rebound_res.is_err(),
        "DNS-rebound LocalOnly route must fail closed at transport"
    );
    assert_eq!(challenger_bytes.load(AtomicOrdering::SeqCst), 0);

    // -------------------------------------------------------------------------
    // 5. Verify zero secrets and zero prompt text in every router table!
    // -------------------------------------------------------------------------
    for table in [
        "ai_decision_receipts",
        "ai_spend_ledger",
        "ai_route_spend_totals",
        "ai_route_allowances",
    ] {
        let dump: String = root
            .query_one(
                &format!("SELECT COALESCE(json_agg(t)::text, '[]') FROM app.{table} t"),
                &[],
            )
            .await
            .unwrap()
            .get(0);
        for forbidden in [sentinel_secret, sentinel_prompt, "sk-ant-oat-sub-token-804"] {
            assert!(
                !dump.contains(forbidden),
                "secret or prompt `{forbidden}` leaked into app.{table}: {dump}"
            );
        }
    }

    let _ = std::fs::remove_dir_all(&temp);
}
