//! Module AI on the real HTTPS executable: closed until a provider exists, then routed through
//! the capability router to a provider that this test runs. Not a native UI proof.
mod common;
#[path = "tasks_server/installed.rs"]
mod installed;
use access_context::AccessContext;
use safety_core::db::{Database, RuntimeRole};
use serde_json::{json, Value};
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
#[test]
#[ignore = "Only through verify-gate and the Tasks server gate"]
fn modules_ask_the_router_and_fail_closed_until_a_provider_exists() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let port = Port(
        String::from_utf8(
            Command::new("devports")
                .args(["claim", &format!("js510-hb-{}", std::process::id())])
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
        "<!doctype html><title>Tasks HTTP fixture</title>",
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
        &json!({"app_url":app_url,"auth_url":auth_url,"auth_secret":"temporary-disposable-tasks-signing-secret-182","connector_key":connector_key}),
    );
    private(
        &root.join("network.json"),
        &json!({"listen":format!("127.0.0.1:{}",port.0),"origins":[origin],"certificate":cert,"private_key":root.join("tls/key.pem"),"credentials":root.join("credentials.json")}),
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
                "server startup failed"
            );
            if client
                .get(format!("{origin}/api/hello"))
                .send()
                .is_ok_and(|r| r.status().is_success())
            {
                break;
            }
            assert!(Instant::now() < deadline, "server startup deadline");
            std::thread::sleep(Duration::from_millis(100));
        }
        server
    };
    let signup = |email: &str, name: &str| {
        let response = client.post(format!("{origin}/api/auth/sign-up/email")).header("origin", &origin).json(&json!({"name":name,"email":email,"password":"temporary-tasks-password-182-not-a-real-secret"})).send().unwrap();
        assert_eq!(response.status(), 200);
        response.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned()
    };
    let server = start(false);
    let cookie = signup("hb-owner@example.test", "Tasks owner");
    drop(server);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (owner, app) = runtime.block_on(async {
        let (db, connection) = tokio_postgres::connect(&bootstrap_url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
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
            .query_one(
                "SELECT id FROM app.users WHERE email='hb-owner@example.test'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        (
            owner,
            Database::connect(&app_url, 4, RuntimeRole::App)
                .await
                .unwrap(),
        )
    });
    let access = AccessContext::new(owner, "tasks-install");
    installed::install(
        &root.join("data"),
        &root.join("registry"),
        app,
        &access,
        std::sync::Arc::new(moss_module_host::runtime::DenyPorts),
    );
    private(
        &root.join("modules.json"),
        &json!({"data":root.join("data"),"admin_user_id":owner,"migrations_url":bootstrap_url,"producer_url":app_url,"worker_url":worker_url,"connector_key":connector_key,"ai_key":ai_key,"notes_base":root.join("notes")}),
    );
    let _server = start(true);
    let call = |method: reqwest::Method, path: &str, cookie: Option<&str>, body: Option<Value>| {
        let mut request = client
            .request(method, format!("{origin}/api/m/tasks{path}"))
            .header("origin", &origin);
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().unwrap_or_else(|e| {
            panic!(
                "{path}: {e}\n{}",
                fs::read_to_string(root.join("server.log")).unwrap_or_default()
            )
        });
        let status = response.status().as_u16();
        (status, response.json::<Value>().unwrap_or(Value::Null))
    };
    use reqwest::Method;
    // The provider the owner configures. Its address is this process; the key is fake.
    let requests: std::sync::Arc<std::sync::Mutex<Vec<(String, String, Value)>>> =
        Default::default();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let provider_port = listener.local_addr().unwrap().port();
    {
        let requests = requests.clone();
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Read, Write};
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap_or(0);
                let path = line.split(' ').nth(1).unwrap_or("").to_owned();
                let (mut length, mut auth) = (0usize, String::new());
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                        break;
                    }
                    let lower = header.to_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                    if lower.starts_with("authorization:") {
                        auth = header["authorization:".len()..].trim().to_owned();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                requests.lock().unwrap().push((
                    path,
                    auth,
                    serde_json::from_slice(&body).unwrap_or(Value::Null),
                ));
                // JS307_PROVIDER_DELAY_MS makes the provider as slow as a real model.
                if let Ok(ms) = std::env::var("JS307_PROVIDER_DELAY_MS") {
                    std::thread::sleep(Duration::from_millis(ms.parse().unwrap()));
                }
                let answer = json!({"choices":[{"message":{"content":"{\"selected\":[],\"intro\":null}"}}],"usage":{"prompt_tokens":33,"completion_tokens":7}});
                let answer = answer.to_string();
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
    }
    // The module host loads in the background after the server answers, so wait for it.
    let ready = Instant::now() + Duration::from_secs(60);
    while call(Method::GET, "/tasks", Some(&cookie), None).0 == 503 {
        assert!(Instant::now() < ready, "module host did not start");
        std::thread::sleep(Duration::from_millis(250));
    }
    let sealed = safety_core::secret::SecretCipher::ai(
        &[("JARVIS_AI_SECRET_KEY".into(), ai_key.clone())].into(),
    )
    .unwrap()
    .seal(&safety_core::secret::SecretFields::new().with(
        "apiKey",
        safety_core::secret::Secret::new("TEST-NOT-A-REAL-KEY-510"),
    ));
    let second = uuid::Uuid::new_v4();
    let root_db = runtime.block_on(async {
        let (db, connection) = tokio_postgres::connect(&bootstrap_url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        db
    });
    let provider = uuid::Uuid::new_v4();
    let model = uuid::Uuid::new_v4();
    runtime.block_on(async {
        root_db.execute(
            "INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,base_url,encrypted_credential,is_instance_default) VALUES($1,$2,'openai-compatible','Test provider',$3,$4,true)",
            &[&provider, &owner, &format!("http://127.0.0.1:{provider_port}"), &sealed],
        ).await.unwrap();
        root_db.execute(
            "INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities) VALUES($1,$2,$3,'test-model-510','Test model',ARRAY['chat','json'])",
            &[&model, &provider, &owner],
        ).await.unwrap();
        root_db.execute("INSERT INTO app.users(id,email,name) VALUES($1,'hb-second@example.test','Second')", &[&second]).await.unwrap();
    });
    // Opening the shell as the owner makes the server schedule its heartbeat sweep.
    let shell = client
        .get(format!("{origin}/api/shell"))
        .header("cookie", &cookie)
        .header("origin", &origin)
        .send()
        .unwrap();
    assert_eq!(shell.status().as_u16(), 200);
    // A due task for the beat to find, and the owner's heartbeat switched on for tasks only.
    let due = (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339();
    let (status, body) = call(
        Method::POST,
        "/tasks",
        Some(&cookie),
        Some(json!({"title":"Pay the rent","dueAt":due})),
    );
    assert_eq!(status, 201, "{body}");
    runtime.block_on(root_db.execute(
        "INSERT INTO app.heartbeat_settings(owner_user_id,enabled,cadence_minutes,sources,origin,next_due_at) VALUES($1,true,30,'{\"calendar\":false,\"tasks\":true,\"memory\":false,\"sports\":false,\"news\":false}','saved',now()-interval '1 minute')",
        &[&owner],
    )).unwrap();
    // Make the sweep schedule due now; the running server's own worker fires it and queues the beat.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let n = runtime.block_on(root_db.execute("UPDATE moss_queue.schedules SET next_at=clock_timestamp()-interval '1 minute' WHERE actor_user_id=$1 AND queue='chat.heartbeat-sweep'", &[&owner])).unwrap();
        if n > 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the heartbeat sweep was never scheduled"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    let rows_for = |who: uuid::Uuid| {
        runtime.block_on(async {
            let database = Database::connect(&app_url, 2, RuntimeRole::App).await.unwrap();
            let cx = safety_core::db::DataContext::open(&database, &AccessContext::new(who, "heartbeat-activity-proof")).await.unwrap();
            cx.db()
                .query("SELECT kind, action_code, outcome, input_tokens, output_tokens, model_name FROM app.moss_model_activity_log ORDER BY occurred_at, id", &[])
                .await
                .unwrap()
                .iter()
                .map(|r| (r.get::<_, String>(0), r.get::<_, Option<String>>(1), r.get::<_, String>(2), r.get::<_, Option<i32>>(3), r.get::<_, Option<i32>>(4), r.get::<_, String>(5)))
                .collect::<Vec<_>>()
        })
    };
    let deadline = Instant::now() + Duration::from_secs(120);
    let mine = loop {
        let rows = rows_for(owner);
        if !rows.is_empty() {
            break rows;
        }
        assert!(
            Instant::now() < deadline,
            "no beat ran in time\n{}",
            fs::read_to_string(root.join("server.log")).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_secs(1));
    };
    let outcome: String = runtime
        .block_on(root_db.query_one(
            "SELECT outcome FROM app.heartbeat_occurrences WHERE owner_user_id=$1",
            &[&owner],
        ))
        .unwrap()
        .get(0);
    println!("HEARTBEAT occurrence outcome: {outcome}");
    println!("ACTIVITY owner rows: {mine:?}");
    assert_eq!(mine.len(), 1, "one beat leaves one row: {mine:?}");
    assert_eq!(
        (mine[0].3, mine[0].4),
        (Some(33), Some(7)),
        "the provider's counts are on the row"
    );
    assert_eq!(mine[0].2, "ok");
    assert_eq!(requests.lock().unwrap().len(), 1);
    let theirs = rows_for(second);
    println!("ACTIVITY second account rows: {theirs:?}");
    assert!(theirs.is_empty(), "a second account must see none of it");
    let log = fs::read_to_string(root.join("server.log")).unwrap_or_default();
    assert!(!log.contains("TEST-NOT-A-REAL-KEY-510") && !log.contains("Pay the rent"));
    println!("PASS heartbeat beat over HTTPS: one beat, one row with the provider's counts, second account sees none");
    println!("NOT PROVEN: a message-producing beat (the fixture selects nothing), native UI");
}
