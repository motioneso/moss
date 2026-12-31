//! PostgreSQL gate tests for dedicated speech (`purpose = 'voice'`) routing, non-owner member
//! allowance persistence via `AiStore::with_worker_url`, `local_ledger` vs `direct_probe` monthly
//! window preservation, multi-route `ReportCard` aggregation, and admin pin and picker precedence.
use super::{
    gate_tests::spawn_recording_provider, select_chat_choice, AiStore, PIN_MODEL, PIN_PROVIDER,
};
use crate::ai_settings::MODEL_KEY;
use moss_module_host::transcribe::TranscriptionStore;
use moss_platform_contracts::Actor;
use moss_platform_routing::{
    router::{EffortLevel, InvocationMode, RoutingTelemetryStore, TaskType},
    Capability, Tier, Turn, TurnRole,
};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database, RuntimeRole},
    secret::{Secret as CoreSecret, SecretCipher, SecretFields},
};
use serde_json::json;
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn phase1_postgres_transcription_worker_allowances_and_report_cards() {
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
    for (id, name, is_admin) in [(admin, "P1b Admin", true), (member, "P1b Member", false)] {
        root.execute(
            "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
             VALUES ($1, $2, $3, $4, 'active')",
            &[&id, &format!("p1b-{id}@example.test"), &name, &is_admin],
        )
        .await
        .unwrap();
    }

    let app_db = Database::connect(&env_req("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let ai_hex = "42".repeat(32);
    let cipher = Arc::new(SecretCipher::ai(&crate::modules::ai_keyring_env(&ai_hex)).unwrap());
    let sealed_key = cipher
        .seal(&SecretFields::new().with("apiKey", CoreSecret::new("synthetic-voice-and-llm-key")));
    let store = AiStore::new(app_db.clone(), Some(cipher.clone()))
        .with_worker_url(Some(env_req("JS48_WORKER_URL")));
    let admin_actor = Actor::from_authenticated_session(admin, Uuid::new_v4());
    let member_actor = Actor::from_authenticated_session(member, Uuid::new_v4());

    // 1. Dedicated `purpose = 'voice'` transcription endpoint resolves via `TranscriptionStore`
    //    and is never picked by `generate_background` (`BackgroundModule`).
    root.execute(
        "DELETE FROM app.ai_provider_configs WHERE purpose = 'voice'",
        &[],
    )
    .await
    .unwrap();
    let voice_id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.ai_provider_configs \
           (id, owner_user_id, provider_kind, purpose, display_name, base_url, encrypted_credential, status) \
         VALUES ($1, $2, 'openai-compatible', 'voice', 'Speech Endpoint', 'http://127.0.0.1:19999/v1', $3, 'active')",
        &[&voice_id, &admin, &sealed_key],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, display_name, capabilities, status, tier) \
         VALUES ($1, $2, $3, 'whisper-large-v3', 'Whisper', ARRAY['transcription', 'summarization'], 'active', 'interactive')",
        &[&Uuid::new_v4(), &voice_id, &admin],
    )
    .await
    .unwrap();

    let speech = TranscriptionStore::route(&store, member_actor)
        .await
        .expect("purpose='voice' OpenAI-compatible route must resolve for transcription");
    assert_eq!(speech.model, "whisper-large-v3");
    assert_eq!(speech.provider, voice_id.to_string());

    // `LocalOnly`-labelled voice endpoint refuses remote URLs and DNS-rebound `localhost` IPs.
    root.execute(
        "UPDATE app.ai_provider_configs \
         SET base_url = 'https://speech.remote.example/v1', privacy_class = 'local_only' \
         WHERE id = $1",
        &[&voice_id],
    )
    .await
    .unwrap();
    assert!(
        TranscriptionStore::route(&store, member_actor)
            .await
            .is_err(),
        "LocalOnly voice endpoint with remote URL must fail closed"
    );
    // Changing `base_url` intentionally drops the old `local_only` label via `set_ai_route_defaults`;
    // re-apply `privacy_class = 'local_only'` on the new endpoint to test DNS rebinding.
    root.execute(
        "UPDATE app.ai_provider_configs \
         SET base_url = 'http://localhost:19999/v1' \
         WHERE id = $1",
        &[&voice_id],
    )
    .await
    .unwrap();
    root.execute(
        "UPDATE app.ai_provider_configs SET privacy_class = 'local_only' WHERE id = $1",
        &[&voice_id],
    )
    .await
    .unwrap();
    let rebound_ip: IpAddr = "198.51.100.88".parse().unwrap();
    let rebound_voice_store = store.clone().with_resolver(Arc::new(move |_, port| {
        Ok(vec![std::net::SocketAddr::new(rebound_ip, port)])
    }));
    assert!(
        TranscriptionStore::route(&rebound_voice_store, member_actor)
            .await
            .is_err(),
        "LocalOnly voice endpoint with DNS-rebound IP must fail closed"
    );
    assert!(
        TranscriptionStore::route(&store, member_actor)
            .await
            .is_ok(),
        "LocalOnly voice endpoint on verified loopback must resolve"
    );

    // Ensure the `purpose = 'voice'` endpoint is rejected for `BackgroundModule` calls.
    let (bg_pick, bg_res) = store
        .generate_background(
            member_actor,
            Capability::Summarization,
            Tier::Interactive,
            &[Turn {
                role: TurnRole::User,
                content: "hello".into(),
            }],
            32,
        )
        .await;
    assert!(
        bg_pick.as_deref() != Some("whisper-large-v3") && (bg_pick.is_none() || bg_res.is_ok()),
        "voice endpoint must never serve background module calls"
    );

    // 2. Non-owner member background call on admin's shared route persists `direct_probe` +
    //    `local_ledger` rows via `with_worker_url`, AND `local_ledger` does NOT overwrite an
    //    existing `direct_probe` monthly row.
    let (shared_addr, _, _) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "x-ratelimit-limit-requests: 200\r\nx-ratelimit-remaining-requests: 150\r\nx-ratelimit-reset-requests: 15m0s\r\n",
        json!({
            "choices": [{"message": {"content": "shared member reply"}}],
            "usage": {"prompt_tokens": 500, "completion_tokens": 250}
        }),
    );
    let shared_route = Uuid::new_v4();
    let other_route = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.ai_logical_models (id, family, benchmarks) \
         VALUES ('logical-agg-p1', 'fam-agg', '{\"intelligence\": 80.0}'::jsonb) \
         ON CONFLICT (id) DO NOTHING",
        &[],
    )
    .await
    .unwrap();
    for (rid, name) in [
        (shared_route, "Shared Admin A"),
        (other_route, "Shared Admin B"),
    ] {
        root.execute(
            "INSERT INTO app.ai_provider_configs \
               (id, owner_user_id, provider_kind, display_name, base_url, encrypted_credential, \
                pricing, safety_cap_usd, status) \
             VALUES ($1, $2, 'openai-compatible', $3, $4, $5, \
                     '{\"freshInUsd\": 10.0, \"outUsd\": 20.0}'::jsonb, 10.0, 'active')",
            &[
                &rid,
                &admin,
                &name,
                &format!("http://127.0.0.1:{}", shared_addr.port()),
                &sealed_key,
            ],
        )
        .await
        .unwrap();
    }
    let shared_binding = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.ai_configured_models \
           (id, provider_config_id, owner_user_id, provider_model_id, logical_model_id, \
            display_name, capabilities, status, tier) \
         VALUES ($1, $2, $3, 'shared-member-m', 'logical-agg-p1', 'Shared M', \
                 ARRAY['summarization'], 'active', 'interactive')",
        &[&shared_binding, &shared_route, &admin],
    )
    .await
    .unwrap();
    {
        let cx = DataContext::open(&app_db, &AccessContext::new(member, "p1b-pin"))
            .await
            .unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.ai_routing_policies (owner_user_id, pin_route_source, pin_route_id) \
                 VALUES ($1, 'provider', $2)",
                &[&member, &shared_route],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }

    let (m_pick, m_res) = store
        .generate_background(
            member_actor,
            Capability::Summarization,
            Tier::Interactive,
            &[Turn {
                role: TurnRole::User,
                content: "member background call".into(),
            }],
            32,
        )
        .await;
    assert_eq!(m_pick.as_deref(), Some("shared-member-m"));
    assert_eq!(m_res.unwrap().text, "shared member reply");

    let member_allowances: Vec<(String, String)> = root
        .query(
            "SELECT source, window_kind FROM app.ai_route_allowances \
             WHERE route_id = $1 ORDER BY window_kind",
            &[&shared_route],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect();
    assert_eq!(
        member_allowances,
        vec![
            ("direct_probe".to_owned(), "five_hour".to_owned()),
            ("local_ledger".to_owned(), "monthly".to_owned()),
        ],
        "non-owner member call must persist allowances via lazy worker pool"
    );

    // Upgrade the monthly row to `direct_probe` (12.5%) and run another call: `local_ledger`
    // must NOT overwrite the `direct_probe` monthly reading.
    root.execute(
        "UPDATE app.ai_route_allowances SET source = 'direct_probe', used_pct = 12.5 \
         WHERE route_id = $1 AND window_kind = 'monthly'",
        &[&shared_route],
    )
    .await
    .unwrap();
    let (_, m_res2) = store
        .generate_background(
            member_actor,
            Capability::Summarization,
            Tier::Interactive,
            &[Turn {
                role: TurnRole::User,
                content: "second member call".into(),
            }],
            32,
        )
        .await;
    assert!(m_res2.is_ok());
    let preserved = root
        .query_one(
            "SELECT source, used_pct::float8 FROM app.ai_route_allowances \
             WHERE route_id = $1 AND window_kind = 'monthly'",
            &[&shared_route],
        )
        .await
        .unwrap();
    assert_eq!(preserved.get::<_, String>(0), "direct_probe");
    assert!((preserved.get::<_, f64>(1) - 12.5).abs() < 0.01);

    // 3. `ai_task_outcomes` across two distinct routes aggregate into ONE deterministic ReportCard.
    for (rid, outcome) in [(shared_route, "accepted"), (other_route, "failed")] {
        root.execute(
            "INSERT INTO app.ai_task_outcomes \
               (owner_user_id, decision_id, logical_model_id, route_source, route_id, task_type, effort, outcome) \
             VALUES ($1, $2, 'logical-agg-p1', 'provider', $3, 'summarization', 'medium', $4)",
            &[&admin, &Uuid::new_v4(), &rid, &outcome],
        )
        .await
        .unwrap();
    }
    let snap = RoutingTelemetryStore::snapshot(&store, admin_actor)
        .await
        .unwrap();
    let matching_cards: Vec<_> = snap
        .report_cards
        .iter()
        .filter(|c| {
            c.model_key == "logical-agg-p1"
                && c.task_type == TaskType::Summarization
                && c.effort == Some(EffortLevel::Medium)
        })
        .collect();
    assert_eq!(
        matching_cards.len(),
        1,
        "outcomes across routes must produce one aggregated ReportCard: {matching_cards:?}"
    );
    assert!((matching_cards[0].score - 50.0).abs() < 0.01);

    // 4. Saved admin pins and chat picker choices.
    pins_and_picker_choices(&root, &store, &app_db, &sealed_key, &ai_hex).await;
}

/// Checks which route a fresh admin's saved pin or picker choice reaches.
async fn pins_and_picker_choices(
    root: &tokio_postgres::Client,
    store: &AiStore,
    app_db: &Database,
    sealed_key: &serde_json::Value,
    ai_hex: &str,
) {
    root.execute("DELETE FROM app.ai_provider_configs", &[])
        .await
        .unwrap();
    let admin = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id, email, name, is_instance_admin, status) \
         VALUES ($1, $2, 'P1c Admin', true, 'active')",
        &[&admin, &format!("p1c-{admin}@example.test")],
    )
    .await
    .unwrap();
    let actor = Actor::from_authenticated_session(admin, Uuid::new_v4());

    let (addr, _, _) = spawn_recording_provider(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "",
        json!({"choices": [{"message": {"content": "ok"}}]}),
    );
    let base = format!("http://127.0.0.1:{}/v1", addr.port());
    let [default_route, other_route, cli_route, voice_route] = [(); 4].map(|_| Uuid::new_v4());
    let [default_model, other_model, cli_model, voice_model] = [(); 4].map(|_| Uuid::new_v4());
    for (route, model, name, is_default, auth, agent, purpose, capability) in [
        (
            default_route,
            default_model,
            "p1c-default",
            true,
            "api_key",
            None,
            "assistant",
            "chat",
        ),
        (
            other_route,
            other_model,
            "p1c-other",
            false,
            "api_key",
            None,
            "assistant",
            "chat",
        ),
        (
            cli_route,
            cli_model,
            "p1c-cli",
            false,
            "cli",
            Some("opencode"),
            "assistant",
            "chat",
        ),
        (
            voice_route,
            voice_model,
            "p1c-voice",
            false,
            "api_key",
            None,
            "voice",
            "transcription",
        ),
    ] {
        root.execute(
            "INSERT INTO app.ai_provider_configs \
               (id, owner_user_id, provider_kind, purpose, display_name, base_url, \
                encrypted_credential, is_instance_default, auth_method, acp_agent_id, status) \
             VALUES ($1, $2, 'openai-compatible', $3, $4, $5, $6, $7, $8, $9, 'active')",
            &[
                &route,
                &admin,
                &purpose,
                &name,
                &base,
                sealed_key,
                &is_default,
                &auth,
                &agent,
            ],
        )
        .await
        .unwrap();
        root.execute(
            "INSERT INTO app.ai_configured_models \
               (id, provider_config_id, owner_user_id, provider_model_id, display_name, \
                capabilities, status, tier) \
             VALUES ($1, $2, $3, $4, $4, ARRAY[$5::text], 'active', 'interactive')",
            &[&model, &route, &admin, &name, &capability],
        )
        .await
        .unwrap();
    }

    for (case, preference, expected) in [
        ("no saved choice", None, "p1c-default"),
        ("admin pin", Some((PIN_PROVIDER, other_route)), "p1c-other"),
        (
            "admin pin on a CLI login",
            Some((PIN_PROVIDER, cli_route)),
            "p1c-default",
        ),
        ("picker choice", Some((MODEL_KEY, other_model)), "p1c-other"),
        (
            "picker choice on a CLI login",
            Some((MODEL_KEY, cli_model)),
            "p1c-default",
        ),
    ] {
        save_only_preference(root, admin, preference).await;
        let (picked, result) = store
            .generate_background(
                actor,
                Capability::Chat,
                Tier::Interactive,
                &[Turn {
                    role: TurnRole::User,
                    content: "hello".into(),
                }],
                32,
            )
            .await;
        assert_eq!(picked.as_deref(), Some(expected), "{case}");
        assert!(result.is_ok(), "{case}");
    }

    // Interactive chat still honors a signed-in command-line login picked in chat.
    let temp = std::env::temp_dir().join(format!("moss-p1c-gate-{}", Uuid::new_v4()));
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
    let access = AccessContext::new(admin, "p1c-admin");
    for (preference, expected) in [
        (None, default_route),
        (Some((MODEL_KEY, cli_model)), cli_route),
    ] {
        save_only_preference(root, admin, preference).await;
        let choice = select_chat_choice(
            app_db,
            &access,
            Some(&runner_dir),
            InvocationMode::Interactive,
        )
        .await
        .expect("interactive chat must select a login");
        assert_eq!(choice.provider, Some(expected));
    }
    std::fs::remove_dir_all(&temp).unwrap();

    for (case, pin) in [
        ("provider", (PIN_PROVIDER, other_route)),
        ("command-line provider", (PIN_PROVIDER, cli_route)),
        ("command-line model", (PIN_MODEL, cli_model)),
    ] {
        save_only_preference(root, admin, Some(pin)).await;
        assert!(
            TranscriptionStore::route(store, actor).await.is_err(),
            "speech must not leave an admin's pinned {case}"
        );
    }
    save_only_preference(root, admin, Some((PIN_PROVIDER, voice_route))).await;
    let speech = TranscriptionStore::route(store, actor)
        .await
        .expect("a pin on the speech provider must still resolve");
    assert_eq!(speech.provider, voice_route.to_string());
}

async fn save_only_preference(
    root: &tokio_postgres::Client,
    owner: Uuid,
    preference: Option<(&str, Uuid)>,
) {
    root.execute(
        "DELETE FROM app.preferences WHERE owner_user_id = $1",
        &[&owner],
    )
    .await
    .unwrap();
    if let Some((key, id)) = preference {
        root.execute(
            "INSERT INTO app.preferences(owner_user_id, key, value_json) VALUES ($1, $2, $3)",
            &[&owner, &key, &json!(id.to_string())],
        )
        .await
        .unwrap();
    }
}
