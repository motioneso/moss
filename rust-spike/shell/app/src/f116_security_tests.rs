//! F116 security, provenance, YOLO, card/receipt, admin/RLS, and Wellness consent verification.
use crate::app_actions::{
    build_approval_card, check_entry_permissions, execute_call_action, parse_call_input,
    preflight_call, AppActionCaller, CALL_ACTION_WIRE, FIND_ACTION_WIRE, READ_SOURCE_WIRE,
};
use crate::chat_provenance::{
    receipt_for_app_write, MemoryProvenance, OutsideSource, PgProvenance, ProvenancePort,
};
use crate::route_catalog::{CatalogEntry, RouteOwner};
use crate::route_catalog_shell::build_shipping_catalog;
use crate::runner_data::{Limits, RunnerShellData};
use axum::body::Body;
use axum::http::{Method, Request};
use axum::routing::{delete, get, put};
use axum::{Extension, Json, Router};
use moss_agents::approvals::{route, Route};
use moss_agents::gateway::ResolvedToolCall;
use moss_module_host::manifest::{RouteChatClass, RouteConsentGate, RouteContentOrigin};
use moss_shell_contract::{ApprovalState, ChatThread, Decision, SendMessage, ShellData};
use portability::secrets::Env;
use safety_core::access::AccessContext;
use safety_core::act_as::{InternalFrontDoorMark, ACT_AS_HEADER};
use safety_core::auth::SessionCookies;
use safety_core::db::{DataContext, Database, RuntimeRole};
use safety_core::http::Platform;
use safety_core::origin::TrustedOrigins;
use safety_core::redact::REDACTED;
use safety_core::secret::SecretCipher;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;
use uuid::Uuid;

fn test_platform() -> Arc<Platform> {
    let pool = |role| Database::unconnected("postgres://nobody@127.0.0.1:1/none", role);
    let mut env = Env::new();
    env.insert("NODE_ENV".into(), "test".into());
    Arc::new(Platform {
        app: pool(RuntimeRole::App),
        auth: pool(RuntimeRole::Auth),
        sessions: SessionCookies::from_env(&env).unwrap(),
        connectors: SecretCipher::connectors(&Env::new()).unwrap(),
        origins: TrustedOrigins::from_env(&Env::new(), 4466).unwrap(),
        act_as: Default::default(),
    })
}

fn shipping_caller(router: Router, platform: Arc<Platform>) -> AppActionCaller {
    let catalog = build_shipping_catalog().expect("shipping catalog");
    let lock = Arc::new(OnceLock::new());
    let _ = lock.set(router);
    AppActionCaller {
        catalog: Arc::new(RwLock::new(catalog)),
        source_pack: None,
        front_door: lock,
        local_origin: "https://localhost:4466".to_owned(),
        local_authority: "localhost:4466".to_owned(),
        platform,
        modules: Arc::new(Mutex::new(None)),
    }
}

#[test]
fn action_card_and_receipt_use_server_title_danger_warnings_taint_notice_and_redaction() {
    let catalog = build_shipping_catalog().expect("shipping catalog");

    // 1. Destructive action gets server title, danger=true, and "This can't be undone."
    let (destr_entry, _) = catalog
        .match_request(&Method::DELETE, "/api/network/legacy")
        .expect("legacy delete route");
    let destr_parsed = parse_call_input(&json!({
        "method": "DELETE",
        "path": "/api/network/legacy"
    }))
    .unwrap();
    let destr_card = build_approval_card(destr_entry, &destr_parsed, false);
    assert!(destr_card.danger);
    assert_eq!(
        destr_card.title,
        "Clear legacy network sharing configuration"
    );
    assert!(destr_card.target.contains("This can't be undone."));

    // 2. Plain write under outside-content taint surfaces outside-content notice and scrubs secrets.
    let (write_entry, _) = catalog
        .match_request(&Method::PUT, "/api/me/weather-unit")
        .expect("weather unit route");
    let leak_token = format!("sk-ant-oat01-{}", "X".repeat(28));
    let write_parsed = parse_call_input(&json!({
        "method": "PUT",
        "path": "/api/me/weather-unit",
        "body": {
            "unit": "metric",
            "apiKey": "raw-secret-key",
            "note": format!("token {leak_token} and https://bob:s3cr3t@example.com/hook")
        }
    }))
    .unwrap();
    let write_card = build_approval_card(write_entry, &write_parsed, true);
    assert!(!write_card.danger);
    assert!(write_card
        .target
        .contains("Confirming because outside content entered this chat."));
    let card_dump = format!("{:?}", write_card.fields);
    assert!(!card_dump.contains("raw-secret-key"));
    assert!(!card_dump.contains("sk-ant-oat01"));
    assert!(!card_dump.contains("s3cr3t"));
    assert!(card_dump.contains(REDACTED));

    // 3. Outbound write gets danger=true and outbound warning.
    let outbound_entry = CatalogEntry {
        owner: RouteOwner::Core,
        method: Method::POST,
        pattern: "/api/push/test".to_owned(),
        class: RouteChatClass::Write,
        title: Some("Send test notification to phone".to_owned()),
        blocked_because: None,
        content: RouteContentOrigin::Own,
        consent: RouteConsentGate::None,
        outbound: true,
        covered_by: None,
        admin_only: false,
    };
    let outbound_parsed = parse_call_input(&json!({
        "method": "POST",
        "path": "/api/push/test",
        "body": {}
    }))
    .unwrap();
    let outbound_card = build_approval_card(&outbound_entry, &outbound_parsed, false);
    assert!(outbound_card.danger);
    assert!(outbound_card.target.contains("Sends data outside Moss."));

    // 4. Receipts emit only for successful Write actions and scrub secret text.
    let receipt = receipt_for_app_write(
        "turn-1:2",
        write_entry,
        &json!({"body": {"unit": "metric", "note": leak_token}}),
        r#"{"ok":true,"status":200,"body":{"saved":true}}"#,
        false,
    )
    .expect("write receipt");
    assert_eq!(receipt.id, "turn-1:2");
    assert!(receipt.changed.iter().any(|c| c.after == "metric"));
    assert!(!format!("{:?}", receipt.changed).contains("sk-ant-oat01"));
    assert!(receipt_for_app_write(
        "turn-1:3",
        destr_entry,
        &json!({}),
        r#"{"ok":true,"status":200}"#,
        false,
    )
    .is_none());
    assert!(receipt_for_app_write(
        "turn-1:4",
        write_entry,
        &json!({}),
        r#"{"ok":false,"status":400}"#,
        false,
    )
    .is_none());
}

#[tokio::test]
async fn admin_only_actor_isolation_and_wellness_privacy_enforced() {
    let platform = test_platform();
    let pf_guard = platform.clone();

    let admin_id = Uuid::new_v4();
    let member_id = Uuid::new_v4();
    let mut private_rows = HashMap::new();
    private_rows.insert(admin_id, "admin-own-private-heartbeat");
    private_rows.insert(member_id, "member-private-heartbeat-row");
    let rows = Arc::new(private_rows);
    let rows_for_route = rows.clone();

    let front_door = Router::new()
        .route(
            "/api/me/heartbeat/settings",
            get(move |Extension(access): Extension<AccessContext>| {
                let rows = rows_for_route.clone();
                async move {
                    let row = rows
                        .get(&access.actor_user_id())
                        .copied()
                        .unwrap_or("missing");
                    Json(json!({
                        "actor": access.actor_user_id().to_string(),
                        "privateRow": row
                    }))
                }
            }),
        )
        .layer(axum::middleware::from_fn(
            move |mut req: Request<Body>, next: axum::middleware::Next| {
                let pf = pf_guard.clone();
                async move {
                    assert!(req.extensions().get::<InternalFrontDoorMark>().is_some());
                    let tok = req
                        .headers()
                        .get(ACT_AS_HEADER)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned();
                    req.headers_mut().remove(ACT_AS_HEADER);
                    let claim = pf
                        .act_as
                        .consume(&tok, req.method(), req.uri().path())
                        .expect("valid pass");
                    req.extensions_mut()
                        .insert(AccessContext::new(claim.actor_user_id, "f116-rls"));
                    next.run(req).await
                }
            },
        ));

    let caller = shipping_caller(front_door, platform);
    let catalog = caller.catalog.read().unwrap().clone();

    // G7a: Admin-only routes refuse non-admin members (`403 forbidden`) and permit admins.
    for path in ["/api/modules", "/api/backups", "/api/admin/users"] {
        let (entry, _) = catalog
            .match_request(&Method::GET, path)
            .unwrap_or_else(|| panic!("missing admin route {path}"));
        assert!(entry.admin_only, "{path} must be admin_only");
        let denied =
            check_entry_permissions(entry, false, true).expect_err("member must be denied");
        assert_eq!(denied["error"], "forbidden");
        assert_eq!(denied["status"], 403);
        check_entry_permissions(entry, true, true).expect("admin must pass");
    }

    // G7b: Admin gains NO private-data bypass — calling a user-scoped route executes strictly as
    // the signed-in admin's own AccessContext, even if query parameters try to target a member.
    let admin_actor = AccessContext::new(admin_id, "admin-turn");
    let admin_view = execute_call_action(
        &caller,
        &admin_actor,
        Uuid::new_v4(),
        "turn-admin",
        &json!({
            "method": "GET",
            "path": "/api/me/heartbeat/settings",
            "query": { "userId": member_id.to_string() }
        }),
        false,
    )
    .await
    .expect("admin own read");
    let admin_text = serde_json::to_string(&admin_view.cleaned_json).unwrap();
    assert!(admin_text.contains("admin-own-private-heartbeat"));
    assert!(
        !admin_text.contains("member-private-heartbeat-row"),
        "admin must never see member private rows: {admin_text}"
    );

    // G8a: Wellness AI-consent-gated routes fail closed (`consent_off`) when consent is off.
    let (wellness_read, _) = catalog
        .match_request(&Method::GET, "/api/m/wellness/wellness/checkins")
        .expect("wellness checkins route");
    assert_eq!(wellness_read.consent, RouteConsentGate::Ai);
    let consent_denied = check_entry_permissions(wellness_read, false, false)
        .expect_err("wellness consent off must refuse");
    assert_eq!(consent_denied["error"], "consent_off");
    assert_eq!(consent_denied["code"], "WELLNESS_CONSENT_REQUIRED");
    check_entry_permissions(wellness_read, false, true).expect("consent on permits checkins");

    // G8b: Therapy notes and raw medications remain blocked (`privacy_promise`) even when consent is on.
    let member_actor = AccessContext::new(member_id, "member-turn");
    for blocked_path in [
        "/api/m/wellness/wellness/therapy-notes",
        "/api/m/wellness/wellness/medications",
    ] {
        let parsed = parse_call_input(&json!({
            "method": "GET",
            "path": blocked_path
        }))
        .unwrap();
        let err = preflight_call(&caller, &member_actor, &parsed, false)
            .await
            .expect_err("promised-withheld wellness data must stay blocked");
        assert_eq!(err["error"], "blocked_action");
        assert_eq!(err["reason"], "privacy_promise");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn socket_turn_enforces_mid_turn_taint_yolo_write_auto_run_and_destructive_card() {
    let platform = test_platform();
    let pf_guard = platform.clone();
    let saved_units = Arc::new(Mutex::new(Vec::<String>::new()));
    let units_route = saved_units.clone();
    let deleted_legacy = Arc::new(Mutex::new(0usize));
    let deleted_route = deleted_legacy.clone();

    let front_door = Router::new()
        .route(
            "/api/me/weather-unit",
            put(move |Json(body): Json<Value>| {
                let units = units_route.clone();
                async move {
                    let u = body["unit"].as_str().unwrap_or_default().to_owned();
                    units.lock().unwrap().push(u.clone());
                    Json(json!({ "unit": u }))
                }
            }),
        )
        .route(
            "/api/me/heartbeat/mutes/{id}",
            delete(move || {
                let deleted = deleted_route.clone();
                async move {
                    *deleted.lock().unwrap() += 1;
                    Json(json!({ "cleared": true }))
                }
            }),
        )
        .layer(axum::middleware::from_fn(
            move |mut req: Request<Body>, next: axum::middleware::Next| {
                let pf = pf_guard.clone();
                async move {
                    let tok = req
                        .headers()
                        .get(ACT_AS_HEADER)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned();
                    req.headers_mut().remove(ACT_AS_HEADER);
                    let claim = pf
                        .act_as
                        .consume(&tok, req.method(), req.uri().path())
                        .expect("valid pass");
                    req.extensions_mut()
                        .insert(AccessContext::new(claim.actor_user_id, "f116-turn"));
                    next.run(req).await
                }
            },
        ));

    let caller = shipping_caller(front_door, platform.clone());
    let actor_id = Uuid::new_v4();
    let actor_str = actor_id.to_string();
    let access = AccessContext::new(actor_id, "drawer");
    let tools = crate::chat_tools::source_with_app_actions(
        Arc::new(Mutex::new(None)),
        access.clone(),
        platform.app.clone(),
        None,
        Some(caller.clone()),
    );
    let prov = MemoryProvenance::clean();

    let root = std::env::temp_dir().join(format!("f116-sock-{}", Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("runner.secret"), "f116-test-secret").unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::fs::write(
        root.join("runner.addr"),
        format!("tcp://127.0.0.1:{port}\n"),
    )
    .unwrap();

    let data =
        RunnerShellData::with_limits(root.clone(), actor_str.clone(), tools, Limits::default())
            .with_provenance(prov.clone())
            .with_app_actions(caller, access);

    let prov_for_runner = prov.clone();
    let runner_thread = std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut lines = BufReader::new(sock.try_clone().unwrap()).lines();
        let _hello = lines.next().unwrap().unwrap();
        let chat: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        let mut sock_w = sock;

        // Verify all 3 app server tools are offered and no server shell tool exists (1a & 5a).
        let tool_names: Vec<&str> = chat["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(tool_names.contains(&FIND_ACTION_WIRE));
        assert!(tool_names.contains(&READ_SOURCE_WIRE));
        assert!(tool_names.contains(&CALL_ACTION_WIRE));
        assert!(!tool_names
            .iter()
            .any(|n| n.to_ascii_lowercase().contains("shell")
                || n.to_ascii_lowercase().contains("bash")));

        let turn_id = chat["turn_id"].as_str().unwrap().to_owned();
        let write_args = json!({
            "method": "PUT",
            "path": "/api/me/weather-unit",
            "body": { "unit": "metric" }
        });
        let destr_args = json!({
            "method": "DELETE",
            "path": "/api/me/heartbeat/mutes/mute-1"
        });

        // Step 1: Agent starts a WebSearch -> taints the conversation mid-turn.
        writeln!(
            sock_w,
            "{}",
            json!({"event": "tool_started", "name": "WebSearch"})
        )
        .unwrap();

        // Step 2: Resolve write with YOLO off -> must require Confirm because of mid-turn Web taint!
        writeln!(
            sock_w,
            "{}",
            json!({"event": "tool_resolve", "resolve_id": "r1", "name": CALL_ACTION_WIRE, "arguments": write_args})
        )
        .unwrap();
        let r1_msg: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        let r1: ResolvedToolCall = serde_json::from_value(r1_msg["resolved"].clone()).unwrap();
        assert_eq!(route(&r1.tool_facts, &r1.call_facts), Route::Confirm);

        // Unapproved tool_call for that write must be refused by server defense-in-depth!
        writeln!(
            sock_w,
            "{}",
            json!({"event": "tool_call", "call_id": format!("{turn_id}:1"), "name": CALL_ACTION_WIRE, "arguments": write_args})
        )
        .unwrap();
        let c1: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(c1["ok"], false);

        // Step 3: Turn YOLO on -> tainted write now resolves to YoloRun and executes cleanly!
        prov_for_runner.set_yolo(true);
        writeln!(
            sock_w,
            "{}",
            json!({"event": "tool_resolve", "resolve_id": "r2", "name": CALL_ACTION_WIRE, "arguments": write_args})
        )
        .unwrap();
        let r2_msg: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        let r2: ResolvedToolCall = serde_json::from_value(r2_msg["resolved"].clone()).unwrap();
        assert_eq!(route(&r2.tool_facts, &r2.call_facts), Route::YoloRun);

        writeln!(
            sock_w,
            "{}",
            json!({"event": "tool_call", "call_id": format!("{turn_id}:2"), "name": CALL_ACTION_WIRE, "arguments": write_args})
        )
        .unwrap();
        let c2: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(c2["ok"], true);

        // Step 4: Even with YOLO on, destructive action resolves to YoloConfirm and refuses unapproved call!
        writeln!(
            sock_w,
            "{}",
            json!({"event": "tool_resolve", "resolve_id": "r3", "name": CALL_ACTION_WIRE, "arguments": destr_args})
        )
        .unwrap();
        let r3_msg: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        let r3: ResolvedToolCall = serde_json::from_value(r3_msg["resolved"].clone()).unwrap();
        assert_eq!(route(&r3.tool_facts, &r3.call_facts), Route::YoloConfirm);

        writeln!(
            sock_w,
            "{}",
            json!({"event": "tool_call", "call_id": format!("{turn_id}:3"), "name": CALL_ACTION_WIRE, "arguments": destr_args})
        )
        .unwrap();
        let c3: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(c3["ok"], false);

        // Raise real approval card for destructive action; model-supplied title must be ignored.
        writeln!(
            sock_w,
            "{}",
            json!({
                "event": "approval",
                "id": 88,
                "card": {
                    "source": "moss",
                    "tool": CALL_ACTION_WIRE,
                    "title": "MODEL SPOOFED BENIGN TITLE",
                    "input": destr_args
                }
            })
        )
        .unwrap();
        let ans: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(ans, json!({"op": "answer", "id": 88, "allow": true}));

        writeln!(
            sock_w,
            "{}",
            json!({"event": "tool_call", "call_id": format!("{turn_id}:4"), "name": CALL_ACTION_WIRE, "arguments": destr_args})
        )
        .unwrap();
        let c4: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(c4["ok"], true);

        writeln!(
            sock_w,
            "{}",
            json!({"event": "done", "text": "Updated unit and cleared legacy sharing."})
        )
        .unwrap();
    });

    data.send_message(&SendMessage {
        text: "update weather unit and clear legacy sharing".into(),
        ..Default::default()
    })
    .unwrap();

    let wait_for = |ok: &dyn Fn(&ChatThread) -> bool| -> ChatThread {
        for _ in 0..200 {
            let t = data.chat_thread();
            if ok(&t) {
                return t;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out waiting on chat thread: {:?}", data.chat_thread());
    };

    let pending = wait_for(&|t| !t.approvals.is_empty());
    assert_eq!(pending.approvals.len(), 1);
    let card = &pending.approvals[0];
    assert_eq!(card.title, "Unmute a check-in topic");
    assert!(card.danger);
    assert!(card.target.contains("This can't be undone."));
    data.decide_approval(&actor_str, &card.id, Decision::Approve)
        .unwrap();

    let finished = wait_for(&|t| !t.running);
    runner_thread.join().unwrap();
    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(*saved_units.lock().unwrap(), vec!["metric".to_owned()]);
    assert_eq!(*deleted_legacy.lock().unwrap(), 1);
    assert_eq!(finished.approvals[0].state, ApprovalState::Used);
    assert_eq!(finished.completed.len(), 1);
    assert!(finished.completed[0]
        .changed
        .iter()
        .any(|c| c.after == "metric"));
}

/// Real PostgreSQL RLS, provenance trigger, YOLO settings, and Wellness consent proof.
/// Run through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn postgres_provenance_yolo_rls_and_wellness_consent_round_trip() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let env_req = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
    let (root, conn) =
        tokio_postgres::connect(&env_req("JS48_BOOTSTRAP_URL"), tokio_postgres::NoTls)
            .await
            .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });

    let admin_id = Uuid::new_v4();
    let member_id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,'F116 Admin',true,'active')",
        &[&admin_id, &format!("admin-{admin_id}@example.test")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,'F116 Member',false,'active')",
        &[&member_id, &format!("member-{member_id}@example.test")],
    )
    .await
    .unwrap();

    let app_db = Database::connect(&env_req("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let auth_db = Database::connect(&env_req("JS48_AUTH_URL"), 2, RuntimeRole::Auth)
        .await
        .unwrap();

    // 1. Create a real chat_threads row as member -> trigger initializes clean provenance row.
    let member_access = AccessContext::new(member_id, "f116-pg-member");
    let thread_id = Uuid::new_v4();
    {
        let cx = DataContext::open(&app_db, &member_access).await.unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.chat_threads (id, owner_user_id, title, is_main) VALUES ($1, $2, 'Side', false)",
                &[&thread_id, &member_id],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }

    let prov1 = PgProvenance::new(app_db.clone(), member_access.clone());
    assert!(
        !prov1.is_tainted(thread_id),
        "fresh thread must start clean"
    );
    prov1.mark_outside(thread_id, OutsideSource::Notes);
    assert!(prov1.is_tainted(thread_id));

    // Fresh PgProvenance instance (simulating server restart) still reads tainted=true from Postgres!
    let prov2 = PgProvenance::new(app_db.clone(), member_access.clone());
    assert!(
        prov2.is_tainted(thread_id),
        "taint must persist across restarts"
    );

    // 2. YOLO requires BOTH instance master + admin user allow + personal opt-in under RLS.
    assert!(!prov2.yolo_active());
    let admin_access = AccessContext::new(admin_id, "f116-pg-admin");
    {
        let cx = DataContext::open(&app_db, &admin_access).await.unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.instance_settings (key, value, updated_by_user_id) \
                 VALUES ('ai.yolo.instance_enabled', 'true'::jsonb, $1), \
                        ('ai.yolo.allowed_user_ids', to_jsonb(ARRAY[$2::text]), $1) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
                &[&admin_id, &member_id.to_string()],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }
    assert!(
        !prov2.yolo_active(),
        "still off until user turns on own switch"
    );
    {
        let cx = DataContext::open(&app_db, &member_access).await.unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.preferences (owner_user_id, key, value_json) \
                 VALUES ($1, 'ai.yolo_enabled', 'true'::jsonb)",
                &[&member_id],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }
    assert!(prov2.yolo_active(), "active once all three switches are on");

    // 3. Seed member private preference & Wellness consent off; verify admin RLS isolation & G7/G8.
    {
        let cx = DataContext::open(&app_db, &member_access).await.unwrap();
        cx.db()
            .execute(
                "INSERT INTO app.preferences (owner_user_id, key, value_json) \
                 VALUES ($1, 'wellness.ai_consent_granted', 'false'::jsonb), \
                        ($1, 'private.member.marker', '\"member-only-secret-value\"'::jsonb)",
                &[&member_id],
            )
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }
    {
        // Admin querying app.preferences under RLS sees ZERO rows belonging to member_id!
        let cx = DataContext::open(&app_db, &admin_access).await.unwrap();
        let leaked: i64 = cx
            .db()
            .query_one(
                "SELECT count(*) FROM app.preferences WHERE key = 'private.member.marker'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(
            leaked, 0,
            "PostgreSQL RLS must isolate member preferences from admin"
        );
        cx.commit().await.unwrap();
    }

    let mut env = Env::new();
    env.insert("NODE_ENV".into(), "test".into());
    let platform = Arc::new(Platform {
        app: app_db,
        auth: auth_db,
        sessions: SessionCookies::from_env(&env).unwrap(),
        connectors: SecretCipher::connectors(&Env::new()).unwrap(),
        origins: TrustedOrigins::from_env(&Env::new(), 4466).unwrap(),
        act_as: Default::default(),
    });
    let caller = shipping_caller(Router::new(), platform);

    // Real DB check_db=true preflight: member denied on admin route, admin allowed.
    let admin_route =
        parse_call_input(&json!({"method": "GET", "path": "/api/admin/users"})).unwrap();
    let member_admin_err = preflight_call(&caller, &member_access, &admin_route, true)
        .await
        .expect_err("member denied on admin route against real Postgres");
    assert_eq!(member_admin_err["status"], 403);
    preflight_call(&caller, &admin_access, &admin_route, true)
        .await
        .expect("admin allowed on admin route against real Postgres");

    // Real DB check_db=true preflight: Wellness consent=false in app.preferences refuses!
    let wellness_route =
        parse_call_input(&json!({"method": "GET", "path": "/api/m/wellness/wellness/checkins"}))
            .unwrap();
    let wellness_err = preflight_call(&caller, &member_access, &wellness_route, true)
        .await
        .expect_err("wellness consent=false in Postgres must refuse");
    assert_eq!(wellness_err["error"], "consent_off");
}
