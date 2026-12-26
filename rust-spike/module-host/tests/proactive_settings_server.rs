//! The suggestion-settings route on the real Rust server over HTTPS, with two real accounts.
//! Responses are never rewritten or intercepted. Run only through the proactive settings gate.
use reqwest::Method;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use uuid::Uuid;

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
#[ignore = "Only through the proactive settings gate"]
fn settings_save_builds_the_schedule_and_stays_private_on_the_real_server() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let _rt = tokio::runtime::Runtime::new().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let port = Port(
        String::from_utf8(
            Command::new("devports")
                .args(["claim", &format!("js498-settings-{}", std::process::id())])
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
        "<!doctype html><title>x</title>",
    )
    .unwrap();
    let app_url = std::env::var("JS43_APP_URL").unwrap();
    private(
        &root.join("credentials.json"),
        &json!({"app_url":app_url,"auth_url":std::env::var("JS170_AUTH_URL").unwrap(),"auth_secret":"temporary-disposable-settings-signing-secret-498","connector_key":"ab".repeat(32)}),
    );
    private(
        &root.join("network.json"),
        &json!({"listen":format!("127.0.0.1:{}",port.0),"origins":[origin],"certificate":cert,"private_key":root.join("tls/key.pem"),"credentials":root.join("credentials.json")}),
    );
    // The job queue tables come from the module installer's own migrations, applied as the
    // installer applies them.
    rt.block_on(async {
        let (db, conn) = tokio_postgres::connect(
            &std::env::var("JS43_BOOTSTRAP_URL").unwrap(),
            tokio_postgres::NoTls,
        )
        .await
        .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });
        for sql in [
            moss_module_host::postgres::MIGRATION,
            moss_module_host::migrations::MIGRATION,
            moss_module_host::jobs::QUEUE_MIGRATION,
            moss_module_host::jobs::MIGRATION,
        ] {
            db.batch_execute(sql).await.unwrap();
        }
    });
    fs::create_dir(root.join("data")).unwrap();
    private(
        &root.join("modules.json"),
        &json!({"data":root.join("data"),"migrations_url":std::env::var("JS43_BOOTSTRAP_URL").unwrap(),
                "producer_url":app_url,"worker_url":std::env::var("JS43_WORKER_URL").unwrap(),
                "connector_key":"ab".repeat(32)}),
    );
    let client = reqwest::blocking::Client::builder()
        .add_root_certificate(reqwest::Certificate::from_pem(&fs::read(&cert).unwrap()).unwrap())
        .no_proxy()
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap();
    let _server = Server(
        Command::new(std::env::var("JS170_SERVER").unwrap())
            .arg("serve")
            .arg("--instance")
            .arg(root)
            .arg("--web")
            .arg(root.join("web"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(fs::File::create(root.join("server.log")).unwrap())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while !client
        .get(format!("{origin}/api/hello"))
        .send()
        .is_ok_and(|r| r.status().is_success())
    {
        assert!(
            Instant::now() < deadline,
            "server startup deadline\n{}",
            fs::read_to_string(root.join("server.log")).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    // Setup allows one owner over HTTP, so the second person is made in the database with the
    // first person's password hash and then signs in through the real route.
    let password = "temporary-settings-password-498-not-a-real-secret";
    let response = client
        .post(format!("{origin}/api/auth/sign-up/email"))
        .header("origin", &origin)
        .json(&json!({"name":"Ada","email":"ada@example.test","password":password}))
        .send()
        .unwrap();
    assert_eq!(response.status(), 200);
    let ada_cookie = response.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let ada: Uuid = response.json::<Value>().unwrap()["user"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let bootstrap = rt.block_on(async {
        let (db, conn) = tokio_postgres::connect(
            &std::env::var("JS43_BOOTSTRAP_URL").unwrap(),
            tokio_postgres::NoTls,
        )
        .await
        .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });
        db
    });
    let bob = Uuid::new_v4();
    rt.block_on(async {
        bootstrap
            .execute("INSERT INTO app.users (id, name, email, email_verified, created_at, updated_at, is_instance_admin, status) VALUES ($1, 'Bob', 'bob@example.test', false, now(), now(), false, 'active')", &[&bob])
            .await
            .unwrap();
        bootstrap
            .execute("INSERT INTO app.auth_accounts (id, account_id, provider_id, user_id, password, created_at, updated_at) SELECT gen_random_uuid(), $1::uuid::text, 'credential', $1::uuid, password, now(), now() FROM app.auth_accounts WHERE user_id = $2::uuid AND provider_id = 'credential'", &[&bob, &ada])
            .await
            .unwrap();
    });
    let signed = client
        .post(format!("{origin}/api/auth/sign-in/email"))
        .header("origin", &origin)
        .json(&json!({"email":"bob@example.test","password":password}))
        .send()
        .unwrap();
    assert_eq!(signed.status(), 200, "second person sign-in");
    let bob_cookie = signed.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();

    let call = |cookie: Option<&str>, method: Method, path: &str, body: Option<Value>| {
        let mut request = client
            .request(method, format!("{origin}{path}"))
            .header("origin", &origin);
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().unwrap();
        (
            response.status().as_u16(),
            response.json::<Value>().unwrap_or(Value::Null),
        )
    };
    let log = || fs::read_to_string(root.join("server.log")).unwrap_or_default();

    let schedules = |owner: Uuid, source: &str| -> i64 {
        rt.block_on(bootstrap.query_one(
            "SELECT count(*) FROM moss_queue.schedules WHERE actor_user_id=$1 AND queue='proactive.scan-source' AND payload->'params'->>'source'=$2",
            &[&owner, &source],
        ))
        .unwrap()
        .get(0)
    };
    let settings = "/api/me/proactive-monitoring-settings";

    // Signed out is refused.
    assert_eq!(call(None, Method::GET, settings, None).0, 401);

    // A first read schedules automatic email alerts; Tasks stays off until enabled.
    let (status, body) = call(Some(&ada_cookie), Method::GET, settings, None);
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["automaticEmailAlerts"], json!(true));
    assert_eq!(schedules(ada, "tasks"), 0, "Tasks is off by default");
    assert_eq!(schedules(ada, "email"), 1, "automatic email alerts are on");

    // Save one source on with quiet hours set. The schedule for that source then exists.
    let (status, body) = call(
        Some(&ada_cookie),
        Method::PATCH,
        settings,
        Some(json!({"enabled":true,"sources":{"tasks":{"enabled":true}},
                    "quietHours":{"enabled":true,"startLocalTime":"21:30","endLocalTime":"06:45"}})),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["settings"]["quietHours"]["startLocalTime"],
        json!("21:30")
    );
    assert_eq!(
        schedules(ada, "tasks"),
        1,
        "the schedule for the source that is on must exist\n{}",
        log()
    );

    // Turning it off removes the schedule again.
    let (status, _) = call(
        Some(&ada_cookie),
        Method::PATCH,
        settings,
        Some(json!({"sources":{"tasks":{"enabled":false}}})),
    );
    assert_eq!(status, 200);
    assert_eq!(schedules(ada, "tasks"), 0);

    // Refusals keep the old messages.
    let (status, body) = call(
        Some(&ada_cookie),
        Method::PATCH,
        settings,
        Some(json!({"bogus":1})),
    );
    assert_eq!(
        (status, body["error"].as_str().unwrap_or_default()),
        (400, "Unknown fields: bogus"),
        "{body}"
    );
    assert_eq!(
        call(Some(&ada_cookie), Method::PATCH, settings, Some(json!([1]))).0,
        400
    );

    // A second account sees its own settings only and cannot change the first account's.
    let (status, body) = call(Some(&bob_cookie), Method::GET, settings, None);
    assert_eq!(status, 200);
    assert_eq!(
        body["settings"]["quietHours"]["startLocalTime"],
        json!("22:00"),
        "{body}"
    );
    let (status, _) = call(
        Some(&bob_cookie),
        Method::PATCH,
        settings,
        Some(
            json!({"enabled":true,"sources":{"tasks":{"enabled":true}},"quietHours":{"startLocalTime":"01:00"}}),
        ),
    );
    assert_eq!(status, 200);
    assert_eq!(schedules(bob, "tasks"), 1);
    let (_, body) = call(Some(&ada_cookie), Method::GET, settings, None);
    assert_eq!(
        body["settings"]["quietHours"]["startLocalTime"],
        json!("21:30"),
        "{body}"
    );
    assert_eq!(
        body["settings"]["sources"]["tasks"]["enabled"],
        json!(false),
        "{body}"
    );
    assert_eq!(schedules(ada, "tasks"), 0);

    // Keys come back in the old route's order (the saved record, then the alert flag).
    let (_, body) = call(Some(&ada_cookie), Method::GET, settings, None);
    let keys: Vec<&str> = body["settings"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "version",
            "enabled",
            "sources",
            "dailyCardCap",
            "quietHours",
            "updatedAt",
            "automaticEmailAlerts"
        ]
    );

    // Saving is limited per session (20 a minute). The first account hits the limit and the
    // second account is untouched.
    let mut limited = None;
    for n in 1..=25 {
        let (status, body) = call(
            Some(&ada_cookie),
            Method::PATCH,
            settings,
            Some(json!({"sources":{"tasks":{"enabled":false}}})),
        );
        if status == 429 {
            limited = Some((n, body));
            break;
        }
        assert_eq!(status, 200, "{body}");
    }
    let (n, body) = limited.expect("the limit never applied");
    assert!(n <= 20, "limited too late: {n}");
    assert!(
        body["error"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Rate limit exceeded, retry in "),
        "{body}"
    );
    assert_eq!(call(Some(&ada_cookie), Method::GET, settings, None).0, 200);
    let (status, _) = call(
        Some(&bob_cookie),
        Method::PATCH,
        settings,
        Some(json!({"sources":{"tasks":{"enabled":true}}})),
    );
    assert_eq!(status, 200);
}
