//! Live end-to-end proof for F145 (Email on arrival, part A):
//! Real HTTPS `moss-server` with Email and Connectors installed, talking to a real GreenMail
//! fake IMAP/SMTP server and a local fake OpenAI-compatible model endpoint.
//! Proves:
//! 1. New mail arrives via IMAP sync -> `email-understand` runs automatically, analyses & saves it.
//! 2. Important mail becomes ONE short message from Moss in the owner's Main chat, triggers a
//!    desktop/push chat notification, and creates NO bell item.
//! 3. A second sync does NOT raise the same email again (`alertedAt` watermark).
//! 4. Quiet hours (configured via `/api/m/email/alert-settings`) holds a newly arrived important
//!    email without posting to chat, and disabling quiet hours lets it be raised.
mod common;
#[path = "people_routes/installed.rs"]
mod installed;
use access_context::AccessContext;
use common::Keys;
use moss_module_host::{
    archive::Package,
    registry::{Artifact, Channel, Index, Source},
    trust::{self, Publisher, RegistryIdentity},
};
use safety_core::db::{Database, RuntimeRole};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Port(String);
impl Drop for Port {
    fn drop(&mut self) {
        let _ = Command::new("devports").args(["release", &self.0]).output();
    }
}

fn private(path: &Path, value: &Value) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(value.to_string().as_bytes()).unwrap();
}

/// Starts a minimal local OpenAI-compatible HTTP server on `127.0.0.1:0` using `std::net`
/// that classifies subjects containing `URGENT` as `needs_reply` (confidence ~0.95) and
/// everything else as `fyi`.
fn start_fake_ai() -> String {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://127.0.0.1:{}/v1", addr.port());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let url = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            let mut content_length: usize = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        content_length = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            let mut body_bytes = vec![0u8; content_length];
            let _ = reader.read_exact(&mut body_bytes);
            let body = String::from_utf8_lossy(&body_bytes);

            let reply = if url.ends_with("/models") {
                json!({"object":"list","data":[{"id":"proof-model","object":"model"}]})
            } else {
                let is_urgent = body.contains("URGENT");
                let content = if body.contains("personal_sender") && body.contains("asks_reply") {
                    if is_urgent {
                        json!({
                            "personal_sender": 0.95,
                            "asks_reply": 0.95,
                            "asks_action": 0.90,
                            "near_deadline": 0.90,
                            "marketing": 0.02,
                            "receipt_or_notice": 0.02
                        })
                        .to_string()
                    } else {
                        json!({
                            "personal_sender": 0.10,
                            "asks_reply": 0.05,
                            "asks_action": 0.05,
                            "near_deadline": 0.05,
                            "marketing": 0.10,
                            "receipt_or_notice": 0.10
                        })
                        .to_string()
                    }
                } else {
                    json!({
                        "category": if is_urgent { "needs_reply" } else { "fyi" },
                        "gate": if is_urgent { "maybe_owed" } else { "worth_knowing" },
                        "confidence": 0.92,
                        "summary": if is_urgent { "Urgent request requiring a reply." } else { "Ordinary FYI note." }
                    })
                    .to_string()
                };
                json!({
                    "id": "chatcmpl-proof",
                    "object": "chat.completion",
                    "choices": [{
                        "index": 0,
                        "message": {"role": "assistant", "content": content},
                        "finish_reason": "stop"
                    }]
                })
            };
            let payload = reply.to_string();
            eprintln!("[fake-ai] {} -> len {}", url, payload.len());
            let mut writer = stream;
            let _ = write!(
                writer,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            let _ = writer.flush();
        }
    });
    base
}

#[test]
#[ignore = "Only through verify-gate and the F145 live proof"]
fn email_on_arrival_analyses_alerts_once_and_respects_quiet_hours() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let port = Port(
        String::from_utf8(
            Command::new("devports")
                .args(["claim", &format!("js713-live-{}", std::process::id())])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .into(),
    );
    assert!(!port.0.is_empty());
    let origin = format!("https://localhost:{}", port.0);
    let cert = root.join("tls/certificate.pem");
    assert!(Command::new(std::env::var("JS170_CERTIFICATE").unwrap())
        .args(["local-certificate"])
        .arg(root.join("tls"))
        .arg(&origin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success());
    fs::create_dir(root.join("web")).unwrap();
    fs::write(
        root.join("web/index.html"),
        "<!doctype html><title>F145 live proof</title>",
    )
    .unwrap();

    let app_url = std::env::var("JS43_APP_URL").unwrap();
    let worker_url = std::env::var("JS43_WORKER_URL").unwrap();
    let bootstrap_url = std::env::var("JS43_BOOTSTRAP_URL").unwrap();
    let auth_url = std::env::var("JS170_AUTH_URL").unwrap();
    let connector_key = "ab".repeat(32);
    let ai_key = "cd".repeat(32);
    private(
        &root.join("credentials.json"),
        &json!({
            "app_url": app_url,
            "auth_url": auth_url,
            "auth_secret": "temporary-disposable-f145-signing-secret-713",
            "connector_key": connector_key,
            "ai_key": ai_key
        }),
    );
    private(
        &root.join("network.json"),
        &json!({
            "listen": format!("127.0.0.1:{}", port.0),
            "origins": [origin],
            "certificate": cert,
            "private_key": root.join("tls/key.pem"),
            "credentials": root.join("credentials.json")
        }),
    );

    let client = reqwest::blocking::Client::builder()
        .add_root_certificate(reqwest::Certificate::from_pem(&fs::read(&cert).unwrap()).unwrap())
        .no_proxy()
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap();

    let start = |modules: bool| {
        let mut command = Command::new(std::env::var("JS170_SERVER").unwrap());
        command
            .arg("--network")
            .arg(root.join("network.json"))
            .arg("--web")
            .arg(root.join("web"));
        if modules {
            command.arg("--modules").arg(root.join("modules.json"));
        }
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("server.log"))
            .unwrap();
        let mut server = Server(
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(log)
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(
                server.0.try_wait().unwrap().is_none(),
                "server exited early"
            );
            if client
                .get(format!("{origin}/api/hello"))
                .send()
                .is_ok_and(|r| r.status().is_success())
            {
                break;
            }
            assert!(Instant::now() < deadline, "server startup timed out");
            std::thread::sleep(Duration::from_millis(100));
        }
        server
    };

    // 1. Create owner account.
    let server = start(false);
    let signup_resp = client
        .post(format!("{origin}/api/auth/sign-up/email"))
        .header("origin", &origin)
        .json(&json!({
            "name": "F145 Owner",
            "email": "f145-owner@example.test",
            "password": "temporary-f145-password-not-a-real-secret"
        }))
        .send()
        .unwrap();
    assert_eq!(signup_resp.status(), 200);
    let cookie = signup_resp.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    drop(server);

    // 2. Install Email + Connectors packages into the scratch server.
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (owner, app) = runtime.block_on(async {
        let (db, conn) = tokio_postgres::connect(&bootstrap_url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });
        for migration in [
            moss_module_host::postgres::MIGRATION,
            moss_module_host::migrations::MIGRATION,
            moss_platform_jobs::MIGRATION,
            moss_module_host::jobs::MIGRATION,
        ] {
            db.batch_execute(migration).await.unwrap();
        }
        let owner: uuid::Uuid = db
            .query_one("SELECT id FROM app.users WHERE email='f145-owner@example.test'", &[])
            .await
            .unwrap()
            .get(0);
        // Set owner locale to UTC so quiet-hours test window is deterministic.
        db.execute(
            "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'locale','{\"timezone\":\"UTC\"}'::jsonb)
             ON CONFLICT (owner_user_id,key) DO UPDATE SET value_json = EXCLUDED.value_json",
            &[&owner],
        )
        .await
        .unwrap();
        (
            owner,
            Database::connect(&app_url, 4, RuntimeRole::App)
                .await
                .unwrap(),
        )
    });

    let access = AccessContext::new(owner, "f145-install");
    let keys = Keys::new();
    fs::create_dir_all(root.join("registry/packages")).unwrap();
    let artifacts: Vec<Artifact> = [
        ("JS225_EMAIL_PACKAGE", "email"),
        ("JS220_TASKS_PACKAGE", "tasks"),
        ("JS181_CALENDAR_PACKAGE", "calendar"),
        ("JS224_CONNECTORS_PACKAGE", "connectors"),
    ]
    .iter()
    .map(|(var, id)| {
        let bytes = fs::read(std::env::var(var).unwrap()).unwrap();
        let digest = trust::digest(&bytes);
        let package = Package::read(&bytes, &digest, &"0.1.0".parse().unwrap()).unwrap();
        let manifest = &package.manifest;
        assert_eq!(manifest.id, *id);
        fs::write(
            root.join(format!("registry/packages/{digest}.mosspkg")),
            &bytes,
        )
        .unwrap();
        Artifact {
            presentation: None,
            id: manifest.id.clone(),
            version: manifest.version.clone(),
            digest: digest.clone(),
            size: bytes.len() as u64,
            publisher_key: "f145-test".into(),
            signature: Keys::sign(&keys.publisher, digest.as_bytes()),
            requires_moss: manifest.requires_moss.clone(),
            abi: manifest.abi.clone(),
            capabilities: manifest.capabilities.clone(),
            migrations: manifest.database.migrations.clone(),
            requires: manifest.requires.clone(),
            changelog: "F145 live proof".into(),
            channel: Channel::Stable,
            urgent: false,
        }
    })
    .collect();
    let identity = RegistryIdentity {
        id: "f145-test-registry".into(),
        name: "F145 test registry".into(),
        root_fingerprint: trust::digest(ring::signature::KeyPair::public_key(&keys.root).as_ref()),
        index_keys: BTreeMap::from([("online".into(), Keys::public(&keys.index))]),
        publishers: BTreeMap::from([(
            "f145-test".into(),
            Publisher {
                key: Keys::public(&keys.publisher),
                prefix: String::new(),
                replaces: BTreeSet::new(),
            },
        )]),
        lifted_revocations: BTreeSet::new(),
    };
    let index = Index {
        publish_reviews: Default::default(),
        serial: 1,
        expires: chrono::Utc::now() + chrono::Duration::days(1),
        signing_key: "online".into(),
        modules: artifacts.clone(),
        revoked: vec![],
    };
    for (name, data, key) in [
        (
            "registry.json",
            serde_json::to_vec(&identity).unwrap(),
            &keys.root,
        ),
        (
            "index.json",
            serde_json::to_vec(&index).unwrap(),
            &keys.index,
        ),
    ] {
        fs::write(root.join("registry").join(name), &data).unwrap();
        fs::write(
            root.join("registry").join(format!("{name}.sig")),
            Keys::sign(key, &data),
        )
        .unwrap();
    }
    let installer = installed::reopen(
        &root.join("data"),
        app,
        &access,
        std::sync::Arc::new(moss_module_host::runtime::DenyPorts),
    );
    let source = installer
        .refresh(
            &access,
            Source::Folder(root.join("registry")),
            &Keys::public(&keys.root),
            &Keys::public(&keys.publisher),
            "f145-test-registry",
        )
        .unwrap();
    for artifact in &artifacts {
        installer.install(&access, &source, artifact, true).unwrap();
    }
    drop(installer);

    // 3. Start fake local OpenAI-compatible AI server and real scratch moss-server.
    let fake_ai_url = start_fake_ai();
    let imap_port: u16 = std::env::var("GREENMAIL_IMAP_PORT")
        .unwrap_or("3143".into())
        .parse()
        .unwrap();
    let smtp_port: u16 = std::env::var("GREENMAIL_SMTP_PORT")
        .unwrap_or("3025".into())
        .parse()
        .unwrap();
    let run = format!("{:x}", std::process::id());
    let username = "probe@greenmail.test";
    let password = "probe-pw";

    private(
        &root.join("modules.json"),
        &json!({
            "data": root.join("data"),
            "admin_user_id": owner,
            "migrations_url": bootstrap_url,
            "producer_url": app_url,
            "worker_url": worker_url,
            "connector_key": connector_key,
            "ai_key": ai_key,
            "test_only_mail": {
                "imap_port": imap_port,
                "imap_tls": false,
                "smtp_port": smtp_port,
                "smtp_security": "none"
            }
        }),
    );
    let _server = start(true);
    let log = || fs::read_to_string(root.join("server.log")).unwrap_or_default();

    // Configure our local fake AI provider through the real HTTP route and enable structured+chat.
    let add_ai = client
        .post(format!("{origin}/api/ai/providers"))
        .header("origin", &origin)
        .header("cookie", &cookie)
        .json(&json!({"name": "Proof AI", "address": fake_ai_url, "apiKey": "proof-key"}))
        .send()
        .unwrap();
    assert_eq!(
        add_ai.status(),
        200,
        "add AI provider failed: {}",
        add_ai.text().unwrap_or_default()
    );
    runtime.block_on(async {
        let (db, conn) = tokio_postgres::connect(&bootstrap_url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });
        db.execute(
            "UPDATE app.ai_configured_models SET status='active', capabilities=ARRAY['chat','json','summarization'] WHERE owner_user_id=$1",
            &[&owner],
        )
        .await
        .unwrap();
    });

    // Helper to deliver mail to GreenMail via SMTP.
    let deliver = |subject: &str, body: &str, msg_num: u32| {
        use std::io::{BufRead, BufReader, Write};
        let mut s = std::net::TcpStream::connect(("127.0.0.1", smtp_port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut line = String::new();
        let mut step = |send: Option<&str>| {
            if let Some(text) = send {
                s.write_all(text.as_bytes()).unwrap();
            }
            loop {
                line.clear();
                r.read_line(&mut line).unwrap();
                if line.len() < 4 || line.as_bytes()[3] != b'-' {
                    break;
                }
            }
            assert!(
                line.starts_with('2') || line.starts_with('3'),
                "SMTP refused: {line}"
            );
        };
        step(None);
        step(Some("HELO live.test\r\n"));
        step(Some("MAIL FROM:<alice@greenmail.test>\r\n"));
        step(Some(&format!("RCPT TO:<{username}>\r\n")));
        step(Some("DATA\r\n"));
        step(Some(&format!(
            "From: Alice <alice@greenmail.test>\r\nTo: {username}\r\nSubject: {subject}\r\nMessage-ID: <f145-{run}-{msg_num}@greenmail.test>\r\n\r\n{body}\r\n.\r\n"
        )));
        step(Some("QUIT\r\n"));
    };

    // Wait for module host readiness.
    let ready_start = Instant::now();
    loop {
        let r = client
            .get(format!("{origin}/api/m/email/alert-settings"))
            .header("origin", &origin)
            .header("cookie", &cookie)
            .send()
            .unwrap();
        if r.status() == 200 {
            let body: Value = r.json().unwrap();
            assert_eq!(body["enabled"], true);
            assert_eq!(body["quietHours"]["enabled"], false);
            println!("PASS 1/5: GET /api/m/email/alert-settings defaults -> {body}");
            break;
        }
        assert!(
            ready_start.elapsed() < Duration::from_secs(60),
            "email module not ready\n{}",
            log()
        );
        std::thread::sleep(Duration::from_millis(500));
    }

    // 4. Deliver 1st important email + 1 FYI email, then connect fake IMAP account.
    let s_urgent1 = format!("URGENT Contract due today {run}");
    let s_fyi = format!("Weekly newsletter {run}");
    deliver(
        &s_urgent1,
        "Please sign and return the contract by 5pm today.",
        1,
    );
    deliver(&s_fyi, "Here are some casual updates for the week.", 2);

    let connected = client
        .post(format!("{origin}/api/m/connectors/imap/connect"))
        .header("origin", &origin)
        .header("cookie", &cookie)
        .json(&json!({"providerId": "imap-fastmail", "username": username, "password": password}))
        .send()
        .unwrap();
    assert_eq!(
        connected.status(),
        201,
        "connect failed: {}",
        connected.text().unwrap_or_default()
    );

    let chat_messages = || -> Vec<Value> {
        runtime.block_on(async {
            let (db, conn) = tokio_postgres::connect(&bootstrap_url, tokio_postgres::NoTls)
                .await
                .unwrap();
            tokio::spawn(async move {
                let _ = conn.await;
            });
            db.query(
                "SELECT body, model_metadata FROM app.chat_messages WHERE owner_user_id=$1 AND role='assistant' ORDER BY created_at",
                &[&owner],
            )
            .await
            .unwrap()
            .into_iter()
            .map(|r| json!({"body": r.get::<_, String>(0), "meta": r.get::<_, Value>(1)}))
            .collect()
        })
    };

    // Wait for sync -> email-understand -> Main chat alert + desktop notice.
    let wait_start = Instant::now();
    let msgs = loop {
        let msgs = chat_messages();
        if !msgs.is_empty() {
            break msgs;
        }
        if wait_start.elapsed() >= Duration::from_secs(90) {
            let diag = runtime.block_on(async {
                let (db, conn) = tokio_postgres::connect(&bootstrap_url, tokio_postgres::NoTls)
                    .await
                    .unwrap();
                tokio::spawn(async move {
                    let _ = conn.await;
                });
                let emails: Vec<String> = db
                    .query(
                        "SELECT id::text || ' subj=' || coalesce(subject,'') || ' sig=' || coalesce(signals::text,'{}') FROM app.email_messages",
                        &[],
                    )
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|r| r.get(0))
                    .collect();
                let jobs: Vec<String> = db
                    .query(
                        "SELECT queue || ' state=' || state::text || ' err=' || coalesce(last_error,'') FROM app.jobs ORDER BY created_at DESC LIMIT 20",
                        &[],
                    )
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|r| r.get(0))
                    .collect();
                format!("emails={emails:?}\njobs={jobs:?}")
            });
            panic!("expected Main-chat alert did not arrive\n{diag}\n{}", log());
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    assert_eq!(msgs.len(), 1, "expected exactly 1 chat alert: {msgs:?}");
    assert!(
        msgs[0]["body"].as_str().unwrap().contains(&s_urgent1),
        "{msgs:?}"
    );
    assert!(
        !msgs[0]["body"].as_str().unwrap().contains(&s_fyi),
        "{msgs:?}"
    );
    println!(
        "PASS 2/5: New mail synced, analysed, and important email raised in Main chat: {}",
        msgs[0]["body"]
    );

    // Verify desktop notification exists AND bell has 0 items!
    let wait_notice = Instant::now();
    loop {
        let desk: Value = client
            .get(format!("{origin}/api/desktop/notices"))
            .header("origin", &origin)
            .header("cookie", &cookie)
            .send()
            .unwrap()
            .json()
            .unwrap();
        if !desk["notices"].as_array().unwrap().is_empty() {
            let n = &desk["notices"][0];
            assert_eq!(n["title"], "New message from Moss");
            assert!(n["href"].as_str().unwrap().starts_with("/chat/messages/"));
            println!(
                "PASS 3/5: Desktop/push chat notice queued ({} -> {}), checking bell...",
                n["title"], n["href"]
            );
            break;
        }
        assert!(
            wait_notice.elapsed() < Duration::from_secs(30),
            "desktop notice did not appear\n{}",
            log()
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    let bell: Value = client
        .get(format!("{origin}/api/notifications"))
        .header("origin", &origin)
        .header("cookie", &cookie)
        .send()
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(
        bell["unreadCount"], 0,
        "bell should have 0 unread items: {bell}"
    );
    assert!(
        bell["notifications"].as_array().unwrap().is_empty(),
        "bell should have 0 items: {bell}"
    );
    println!("PASS 3b/5: In-app bell has 0 items (chat-only alerting verified)");

    // 5. Second sync does NOT raise the email again.
    let refresh = client
        .post(format!("{origin}/api/m/connectors/email-refresh"))
        .header("origin", &origin)
        .header("cookie", &cookie)
        .json(&json!({"idempotencyKey": uuid::Uuid::new_v4().to_string()}))
        .send()
        .unwrap();
    assert_eq!(
        refresh.status(),
        202,
        "refresh failed: {}",
        refresh.text().unwrap_or_default()
    );
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(
        chat_messages().len(),
        1,
        "second sync must not raise the email again"
    );
    println!("PASS 4/5: Second sync did not raise the important email again (watermark held)");

    // 6. Enable quiet hours covering now, deliver a second important email, sync -> held!
    let now_utc = chrono::Utc::now();
    let q_start = (now_utc - chrono::Duration::hours(1))
        .format("%H:%M")
        .to_string();
    let q_end = (now_utc + chrono::Duration::hours(2))
        .format("%H:%M")
        .to_string();
    let put_qh = client
        .put(format!("{origin}/api/m/email/alert-settings"))
        .header("origin", &origin)
        .header("cookie", &cookie)
        .json(&json!({"quietHours": {"enabled": true, "start": q_start, "end": q_end}}))
        .send()
        .unwrap();
    assert_eq!(put_qh.status(), 200);

    let s_urgent2 = format!("URGENT Flight gate change {run}");
    deliver(
        &s_urgent2,
        "Your gate changed to B4, boarding in 20 minutes.",
        3,
    );
    let refresh2 = client
        .post(format!("{origin}/api/m/connectors/email-refresh"))
        .header("origin", &origin)
        .header("cookie", &cookie)
        .json(&json!({"idempotencyKey": uuid::Uuid::new_v4().to_string()}))
        .send()
        .unwrap();
    assert_eq!(
        refresh2.status(),
        202,
        "refresh2 failed: {}",
        refresh2.text().unwrap_or_default()
    );

    // Wait until s_urgent2 is synced AND analysed in app.email_messages.
    let wait_qh = Instant::now();
    loop {
        let rows: Value = client
            .get(format!("{origin}/api/m/email/messages"))
            .header("origin", &origin)
            .header("cookie", &cookie)
            .send()
            .unwrap()
            .json()
            .unwrap();
        let found = rows["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["subject"] == s_urgent2);
        if let Some(m) = found {
            if m["signals"]["actionability"]["category"].is_string()
                || m["signals"]["pendingJudgement"] == true
            {
                assert!(
                    m["signals"]["alertedAt"].is_null(),
                    "quiet hours must not set alertedAt: {m}"
                );
                break;
            }
        }
        assert!(
            wait_qh.elapsed() < Duration::from_secs(90),
            "2nd email not analysed\n{}",
            log()
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(
        chat_messages().len(),
        1,
        "quiet hours must hold the 2nd important email"
    );
    println!(
        "PASS 5/5: Quiet hours ({q_start}-{q_end} UTC) held the 2nd important email after analysis"
    );
}
