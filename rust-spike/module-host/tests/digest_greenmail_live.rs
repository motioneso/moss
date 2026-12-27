//! Live proof for notifications.digest.compose. Real HTTPS moss-server (a debug build, or the optimised release-proof build with assertions on,
//! because the mail test setting is refused in the shipping release build) with Email, Connectors, Calendar and Tasks installed,
//! real GreenMail container. The owner signs up as the IMAP account's own address, so the digest lands
//! in the inbox the Email module reads. No stand-in mail server, no rewritten responses.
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
static CLAIMED_PORT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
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
#[ignore = "Only through verify-gate and the Connectors live gate"]
fn the_digest_mails_the_owner_through_their_imap_account_on_greenmail() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    // Whole-test watchdog. A hang anywhere (server start, a read, the browser) ends the
    // process with a clear message instead of blocking the gate.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(900));
        eprintln!("WATCHDOG: the GreenMail live test ran longer than 900s and was stopped");
        // exit() skips the cleanup guards, so stop the server, fake Google and browser
        // runner and hand the port back here.
        let _ = Command::new("pkill")
            .args(["-KILL", "-P", &std::process::id().to_string()])
            .status();
        if let Some(port) = CLAIMED_PORT.get() {
            let _ = Command::new("devports").args(["release", port]).output();
        }
        std::process::exit(124);
    });
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let port = Port(
        String::from_utf8(
            Command::new("devports")
                .args(["claim", &format!("js502-digest-{}", std::process::id())])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .into(),
    );
    assert!(!port.0.is_empty());
    let _ = CLAIMED_PORT.set(port.0.clone());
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
    if let Ok(shared) = std::env::var("MOSS_MODULE_SHARED_DIR") {
        // Generated shared styles and fonts, which the sandboxed screens load.
        let status = Command::new("cp")
            .args(["-r", &shared])
            .arg(root.join("web/module-shared"))
            .status()
            .unwrap();
        assert!(status.success());
    }
    fs::write(
        root.join("web/index.html"),
        "<!doctype html><title>Connectors HTTP fixture</title>",
    )
    .unwrap();
    let app_url = std::env::var("JS43_APP_URL").unwrap();
    let worker_url = std::env::var("JS43_WORKER_URL").unwrap();
    let bootstrap_url = std::env::var("JS43_BOOTSTRAP_URL").unwrap();
    let auth_url = std::env::var("JS170_AUTH_URL").unwrap();
    let connector_key = "ab".repeat(32);
    private(
        &root.join("credentials.json"),
        &json!({"app_url":app_url,"auth_url":auth_url,"auth_secret":"temporary-disposable-connectors-signing-secret-224","connector_key":connector_key}),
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
        let response = client.post(format!("{origin}/api/auth/sign-up/email")).header("origin", &origin).json(&json!({"name":name,"email":email,"password":"temporary-connectors-password-224-not-a-real-secret"})).send().unwrap();
        let status = response.status();
        if status != 200 {
            panic!(
                "sign-up answered {status}: {}",
                response.text().unwrap_or_default()
            );
        }
        response.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned()
    };
    let server = start(false);
    let cookie = signup("probe@greenmail.test", "Connectors owner");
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
                "SELECT id FROM app.users WHERE email='probe@greenmail.test'",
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
    let access = AccessContext::new(owner, "connectors-install");
    // Publish the Connectors package through a signed folder registry and install it with the
    // canonical installer, as the server would find it.
    let keys = Keys::new();
    fs::create_dir_all(root.join("registry/packages")).unwrap();
    let artifacts: Vec<Artifact> = [
        ("JS225_EMAIL_PACKAGE", "email"),
        ("JS220_TASKS_PACKAGE", "tasks"),
        ("JS181_CALENDAR_PACKAGE", "calendar"),
        ("JS224_CONNECTORS_PACKAGE", "connectors"),
    ]
    .iter()
    .map(|(variable, id)| {
        let bytes = fs::read(std::env::var(variable).unwrap()).unwrap();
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
            publisher_key: "connectors-test".into(),
            signature: Keys::sign(&keys.publisher, digest.as_bytes()),
            requires_moss: manifest.requires_moss.clone(),
            abi: manifest.abi.clone(),
            capabilities: manifest.capabilities.clone(),
            migrations: manifest.database.migrations.clone(),
            requires: manifest.requires.clone(),
            changelog: "Connectors live gate".into(),
            channel: Channel::Stable,
            urgent: false,
        }
    })
    .collect();
    let identity = RegistryIdentity {
        id: "connectors-test-registry".into(),
        name: "Connectors test registry".into(),
        root_fingerprint: trust::digest(ring::signature::KeyPair::public_key(&keys.root).as_ref()),
        index_keys: BTreeMap::from([("online".into(), Keys::public(&keys.index))]),
        publishers: BTreeMap::from([(
            "connectors-test".into(),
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
            "connectors-test-registry",
        )
        .unwrap();
    for artifact in &artifacts {
        installer.install(&access, &source, artifact, true).unwrap();
    }
    drop(installer);
    let _ = (&owner, &access);
    let imap_port: u16 = std::env::var("GREENMAIL_IMAP_PORT")
        .unwrap_or("3143".into())
        .parse()
        .unwrap();
    let smtp_port: u16 = std::env::var("GREENMAIL_SMTP_PORT")
        .unwrap_or("3025".into())
        .parse()
        .unwrap();
    let username = "probe@greenmail.test";
    let password = "probe-pw";
    let run = format!("{:x}", std::process::id());
    private(
        &root.join("modules.json"),
        &json!({"data":root.join("data"),"admin_user_id":owner,"migrations_url":bootstrap_url,"producer_url":app_url,"worker_url":worker_url,"connector_key":connector_key,
            "test_only_mail":{"imap_port":imap_port,"imap_tls":false,"smtp_port":smtp_port,"smtp_security":"none"}}),
    );
    let _server = start(true);
    let log = || fs::read_to_string(root.join("server.log")).unwrap_or_default();
    let call = |method: reqwest::Method, path: &str, cookie: Option<&str>, body: Option<Value>| {
        let mut request = client
            .request(method, format!("{origin}/api/m/connectors{path}"))
            .header("origin", &origin);
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .unwrap_or_else(|e| panic!("{path}: {e}\n{}", log()));
        let status = response.status().as_u16();
        let text = response.text().unwrap_or_default();
        println!("{path} -> {status}");
        (status, text)
    };
    let json_of = |text: &str| serde_json::from_str::<Value>(text).unwrap_or(Value::Null);
    use reqwest::Method;
    let get_email = |path: &str| {
        let r = client
            .get(format!("{origin}/api/m/email{path}"))
            .header("origin", &origin)
            .header("cookie", &cookie)
            .send()
            .unwrap();
        (r.status().as_u16(), r.text().unwrap_or_default())
    };
    let started = Instant::now();
    let (status, text) = loop {
        let answer = call(Method::GET, "/providers", Some(&cookie), None);
        if answer.0 != 503 || started.elapsed() > Duration::from_secs(60) {
            break answer;
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    assert_eq!(status, 200, "{text}\n{}", log());
    assert_eq!(get_email("/messages").0, 200, "warm the Email component");

    // Real sign-in state: connect the IMAP account the digest will send through.
    let good = json!({"providerId":"imap-fastmail","username":username,"password":password});
    let connected = call(Method::POST, "/imap/connect", Some(&cookie), Some(good));
    assert_eq!(connected.0, 201, "{}", connected.1);

    // Data: the owner, a second account, and notifications for both, through the real tables.
    let (db, connection) = runtime
        .block_on(tokio_postgres::connect(
            &bootstrap_url,
            tokio_postgres::NoTls,
        ))
        .unwrap();
    runtime.spawn(async move {
        let _ = connection.await;
    });
    let sql = |q: &'static str, params: Vec<&(dyn tokio_postgres::types::ToSql + Sync)>| {
        runtime.block_on(db.execute(q, &params)).unwrap()
    };
    let other: uuid::Uuid = runtime
        .block_on(db.query_one("SELECT gen_random_uuid()", &[]))
        .unwrap()
        .get(0);
    sql("INSERT INTO app.users (id, name, email, email_verified, created_at, updated_at, is_instance_admin, status) VALUES ($1,'Second','second-digest@example.test',false,now(),now(),false,'active')", vec![&other]);
    let (t1, t2, t3, tx) = (
        format!("DIGEST-ONE-{run}"),
        format!("DIGEST-TWO-{run}"),
        format!("DIGEST-AFTER-{run}"),
        format!("DIGEST-SECOND-ACCOUNT-{run}"),
    );
    let note = |who: &uuid::Uuid, title: &str, body: &str| {
        let id = uuid::Uuid::new_v4();
        runtime
            .block_on(db.execute("INSERT INTO app.notifications(id,actor_user_id,recipient_user_id,title,body,module_id) VALUES($1,NULL,$2,$3,$4,'calendar')", &[&id, who, &title, &body]))
            .unwrap();
    };
    note(&owner, &t1, "first body line");
    note(&owner, &t2, "second body line");
    note(&other, &tx, "must never reach the owner");
    // The digest is on, set for two minutes from now (UTC). The schedule appears when the owner opens the app.
    let when = chrono::Utc::now() + chrono::Duration::minutes(2);
    let at = when.format("%H:%M").to_string();
    let digest_route = |method: reqwest::Method, body: Option<Value>| {
        let mut request = client
            .request(
                method,
                format!("{origin}/api/me/notification-digest-preference"),
            )
            .header("origin", &origin)
            .header("cookie", &cookie);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = match request.send() {
            Ok(response) => response,
            Err(error) => {
                let text = fs::read_to_string(root.join("server.log")).unwrap_or_default();
                let tail: Vec<&str> = text.lines().rev().take(25).collect();
                panic!(
                    "digest route request failed: {error:?}\nserver log tail:\n{}",
                    tail.into_iter().rev().collect::<Vec<_>>().join("\n")
                );
            }
        };
        (response.status().as_u16(), response.text().unwrap())
    };
    let put_digest = |enabled: bool, cadence: &str, at: &str| {
        digest_route(
            reqwest::Method::PUT,
            Some(
                json!({"digest":{"enabled":enabled,"cadence":cadence,"scheduleMetadata":{"targetTime":at,"timezone":"UTC"}}}),
            ),
        )
    };
    let query =
        |q: &str| -> Vec<tokio_postgres::Row> { runtime.block_on(db.query(q, &[&owner])).unwrap() };
    let schedules = || {
        query("SELECT cron, timezone FROM moss_queue.schedules WHERE actor_user_id=$1 AND queue='notifications.digest.compose'")
    };
    assert!(schedules().is_empty());
    let (status, text) = digest_route(reqwest::Method::GET, None);
    assert_eq!(status, 200, "{text}");
    let first_read = json_of(&text);
    assert_eq!(first_read["digest"]["enabled"], false, "{text}");
    assert_eq!(
        first_read["digest"]["available"], true,
        "mail account and notifying modules exist: {text}"
    );
    assert_eq!(
        first_read["digest"]["scheduleMetadata"],
        json!({"targetTime":"07:00","timezone":"UTC"}),
        "{text}"
    );
    println!("PASS the setting reads off, daily 07:00 UTC and available before it is saved");
    let (status, text) = put_digest(true, "monthly", &at);
    assert_eq!(status, 400, "{text}");
    assert_eq!(
        json_of(&text)["error"],
        "body/digest/cadence must be equal to one of the allowed values"
    );
    assert!(schedules().is_empty(), "a refused save changes nothing");
    println!("PASS a bad save is refused with the old message and changes nothing");
    let (status, text) = put_digest(true, "daily", &at);
    assert_eq!(status, 200, "{text}");
    assert_eq!(json_of(&text)["digest"]["enabled"], true, "{text}");
    let sched = schedules();
    assert_eq!(
        sched.len(),
        1,
        "saving the setting saves the digest schedule at once"
    );
    let cron: String = sched[0].get(0);
    println!("PASS saving the setting through the route saved one digest schedule at once: cron '{cron}' in {}", sched[0].get::<_, String>(1));
    assert_eq!(
        cron,
        format!("{} {} * * *", when.format("%-M"), when.format("%-H"))
    );
    let (_, text) = digest_route(reqwest::Method::GET, None);
    assert_eq!(json_of(&text)["digest"]["enabled"], true, "{text}");

    let done_jobs = || {
        query("SELECT id FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue='notifications.digest.compose' AND state='completed'").len()
    };
    let wait_jobs = |n: usize| {
        let began = Instant::now();
        while done_jobs() < n {
            assert!(
                began.elapsed() < Duration::from_secs(300),
                "digest job {n} did not finish\n{}",
                log()
            );
            std::thread::sleep(Duration::from_secs(1));
        }
    };
    let digests = |mark: &str| -> Vec<String> {
        // Refresh through the real route, then read every saved digest in full.
        let key = uuid::Uuid::new_v4().to_string();
        let (status, text) = call(
            Method::POST,
            "/email-refresh",
            Some(&cookie),
            Some(json!({"idempotencyKey": key})),
        );
        assert_eq!(status, 202, "{text}");
        let id = json_of(&text)["refreshId"].as_str().unwrap().to_owned();
        let began = Instant::now();
        loop {
            let (_, text) = call(
                Method::GET,
                &format!("/email-refresh/{id}"),
                Some(&cookie),
                None,
            );
            if !matches!(
                json_of(&text)["status"].as_str(),
                Some("queued" | "running")
            ) {
                break;
            }
            assert!(
                began.elapsed() < Duration::from_secs(120),
                "refresh did not settle"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
        let list = json_of(&get_email("/messages").1)["messages"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        list.iter()
            .filter(|m| m["subject"] == "Moss notification digest")
            .filter_map(|m| {
                m["id"]
                    .as_str()
                    .map(|i| get_email(&format!("/messages/{i}")).1)
            })
            .filter(|full| full.contains(mark))
            .collect()
    };

    // Run 1: the scheduled run fires by itself.
    wait_jobs(1);
    let mails = digests(&t1);
    assert_eq!(
        mails.len(),
        1,
        "exactly one digest names the owner's notifications\n{}",
        log()
    );
    let mail = &mails[0];
    assert!(mail.contains(&t1) && mail.contains(&t2), "{mail}");
    assert!(
        mail.contains("first body line") && mail.contains("second body line"),
        "{mail}"
    );
    assert!(
        !mail.contains(&tx),
        "the second account's notification must not appear"
    );
    println!("PASS the scheduled run sent one digest to the owner naming both notifications; the second account's notification is absent");
    println!("DIGEST-MAIL-BEGIN\n{mail}\nDIGEST-MAIL-END");
    let pref = || {
        query("SELECT value_json::text FROM app.preferences WHERE owner_user_id=$1 AND key='notifications:digest'")[0].get::<_, String>(0)
    };
    let after_first = json_of(&pref());
    assert!(
        after_first["lastDigestSentAt"]
            .as_str()
            .unwrap()
            .ends_with('Z'),
        "{after_first}"
    );
    println!(
        "PASS the preference now holds the last-sent time {}",
        after_first["lastDigestSentAt"]
    );

    // The queue row for the next run: same job as the schedule made, queued again by hand.
    let rerun = || {
        let n = done_jobs();
        sql(
            "INSERT INTO moss_queue.jobs (id, actor_user_id, queue, idempotency_key, payload, state, run_at, retry_limit, retry_delay_seconds, retry_backoff, lease_seconds)
             SELECT gen_random_uuid(), actor_user_id, queue, gen_random_uuid(), payload, 'pending', now(), retry_limit, retry_delay_seconds, retry_backoff, lease_seconds
               FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue='notifications.digest.compose' LIMIT 1",
            vec![&owner],
        );
        wait_jobs(n + 1);
    };
    // Run 2: nothing new.
    rerun();
    assert_eq!(
        digests(&t1).len(),
        1,
        "a run with nothing new sends nothing"
    );
    assert_eq!(json_of(&pref()), after_first, "the watermark did not move");
    println!("PASS a second run with nothing new sent nothing and left the preference alone");

    // Run 3: a new notification goes out alone.
    note(&owner, &t3, "third body line");
    rerun();
    let third = digests(&t3);
    assert_eq!(third.len(), 1);
    assert!(
        !third[0].contains(&t1) && !third[0].contains(&t2),
        "only the new notification"
    );
    println!("PASS a later run sent only the new notification");

    // Control: the digest turned off. New notification, run, no mail, schedule removed on next open.
    let off_title = format!("DIGEST-WHILE-OFF-{run}");
    let (status, text) = put_digest(false, "daily", &at);
    assert_eq!(status, 200, "{text}");
    note(&owner, &off_title, "should wait");
    rerun();
    assert!(
        digests(&off_title).is_empty(),
        "a digest that is off must not send"
    );
    assert!(
        schedules().is_empty(),
        "turning the digest off removes the schedule at once"
    );
    println!("PASS with the digest off through the route a run sent nothing and the schedule was removed at once");

    let passwords = [password];
    for p in passwords {
        assert!(!log().contains(p), "mail password in the server log");
        let jobs: Vec<String> =
            query("SELECT payload::text FROM moss_queue.jobs WHERE actor_user_id=$1")
                .iter()
                .map(|r| r.get(0))
                .collect();
        assert!(
            jobs.iter().all(|j| !j.contains(p) && !j.contains(&t1)),
            "job payloads hold no secret or text"
        );
    }
    println!("PASS no mail password in the server log and no notification text in any job payload");
    println!("NOT PROVEN: the shipping release binary (it refuses the mail test setting by design), Google sending, a second person's own digest over HTTP, real provider mail servers");
}
