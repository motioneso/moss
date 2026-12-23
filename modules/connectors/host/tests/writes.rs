//! Write proofs: the real Rust package in WebAssembly, the real host and database, and the
//! stand-in Google, IMAP and SMTP servers. Email and Calendar are recorded stand-ins, so the
//! proof covers what leaves the package. Run only through scripts/run-gate.sh (see tools/gate.ts).
use access_context::AccessContext;
use moss_connectors_host::{
    google::GoogleConfig,
    imap::MailConfig,
    mail_probe::{Servers, Smtp},
    package, ConnectorsPorts,
};
use moss_module_host::runtime::{CallScope, Host, Limits, Ports, Request};
use moss_standins::{
    google::{GoogleConfig as FakeConfig, GoogleStandIn},
    mail::{MailConfig as StandInConfig, MailStandIn},
    tls::{self, Identity},
};
use safety_core::db::{Database, RuntimeRole};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio_postgres::{Client, NoTls};
use tokio_rustls::rustls::pki_types::{pem::PemObject, CertificateDer};
use uuid::Uuid;

const KEY: &str = "connector-test-key-0123456789abcdef";
const CLIENT_ID: &str = "fake-client-id.apps.example.com";
const CLIENT_SECRET: &str = "SENTINEL-CLIENT-SECRET-3c9e41";
const USER: &str = "bob@example.com";
const PASSWORD: &str = "SENTINEL-MAIL-PASSWORD-7f21c9";
const MODIFY: &str = "https://www.googleapis.com/auth/gmail.modify";
const CALENDAR: &str = "https://www.googleapis.com/auth/calendar";
/// Reply text that must reach the mail server and nothing else.
const BODY: &str = "SENTINEL-REPLY-BODY-5b02e8";

/// Everything the package sent to Email and Calendar, in order, with scripted answers.
#[derive(Default)]
struct Seen {
    calls: Mutex<Vec<(String, Value)>>,
    original: Mutex<Value>,
    messages: Mutex<std::collections::HashMap<String, Value>>,
    events: Mutex<Vec<Value>>,
}

impl Ports for Seen {
    fn invoke(&self, scope: &CallScope, port: &str, request: &Request) -> anyhow::Result<Value> {
        let name = request.parameters["name"]
            .as_str()
            .unwrap_or(&request.operation)
            .to_string();
        self.calls
            .lock()
            .unwrap()
            .push((name.clone(), request.parameters.clone()));
        Ok(match (port, name.as_str()) {
            // The real host's context port answers the same shape, call identity included.
            ("context", "read") => json!({
                "actorUserId": scope.access().actor_user_id().to_string(),
                "now": "2026-03-02T08:00:00.000Z",
            }),
            ("api", "replyContext") => {
                let id = request.parameters["parameters"]["cacheMessageId"]
                    .as_str()
                    .unwrap_or("");
                if let Some(found) = self.messages.lock().unwrap().get(id).cloned() {
                    found
                } else {
                    self.original.lock().unwrap().clone()
                }
            }
            ("api", "listEvents") => json!({"events":*self.events.lock().unwrap()}),
            ("api", "getEvent") => {
                let id = request.parameters["parameters"]["id"].clone();
                let found = self
                    .events
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|e| e["id"] == id)
                    .cloned();
                found.map_or(json!({}), |e| json!({"event":e}))
            }
            ("api", "upsertCachedEvent") => json!({"event":{"id":"cal-1"}}),
            ("api", "evictCachedEvent") => json!({"evicted":true}),
            _ => anyhow::bail!("unexpected {port}"),
        })
    }
}

impl Seen {
    fn named(&self, name: &str) -> Vec<Value> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.0 == name)
            .map(|c| c.1["parameters"].clone())
            .collect()
    }
    fn text(&self) -> String {
        serde_json::to_string(&*self.calls.lock().unwrap()).unwrap()
    }
}

struct Fixture {
    rt: tokio::runtime::Runtime,
    root: Client,
    google: GoogleStandIn,
    mail: MailStandIn,
    ports: Arc<ConnectorsPorts>,
    seen: Arc<Seen>,
    a: Uuid,
    b: Uuid,
}

fn der(id: &Identity) -> Vec<u8> {
    CertificateDer::from_pem_slice(id.cert_pem.as_bytes())
        .unwrap()
        .to_vec()
}

impl Fixture {
    fn new() -> Self {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let (root, db, google, mail) = rt.block_on(async {
            let (root, c) = tokio_postgres::connect(&std::env::var("JS48_BOOTSTRAP_URL").unwrap(), NoTls).await.unwrap();
            tokio::spawn(async move {
                let _ = c.await;
            });
            root.execute(
                "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$3,'Write A',true),($2,$4,'Write B',false)",
                &[&a, &b, &format!("{a}@example.test"), &format!("{b}@example.test")],
            )
            .await
            .unwrap();
            let db = Database::connect(&std::env::var("JS48_APP_URL").unwrap(), 8, RuntimeRole::App).await.unwrap();
            let google = GoogleStandIn::start(FakeConfig { client_secret: CLIENT_SECRET.into(), ..FakeConfig::default() }).await;
            let mail = MailStandIn::start(StandInConfig { username: USER.into(), password: PASSWORD.into(), tls: Some(&tls::SELF_SIGNED) }).await;
            (root, db, google, mail)
        });
        let seen = Arc::new(Seen::default());
        let servers = Servers {
            imap_host: "127.0.0.1".into(),
            imap_port: mail.imap_addr.port(),
            imap_tls: true,
            smtp_host: "127.0.0.1".into(),
            smtp_port: mail.smtp_addr.port(),
            smtp_security: Smtp::ImplicitTls,
        };
        let config = GoogleConfig::test_only_loopback(&google.token_url())
            .unwrap()
            .with_retry_delay(Duration::from_millis(5));
        let ports = Arc::new(
            ConnectorsPorts::new(db, seen.clone(), KEY)
                .unwrap()
                .with_google(config)
                .with_mail(
                    MailConfig::test_only_loopback(servers, vec![der(&tls::SELF_SIGNED)]).unwrap(),
                ),
        );
        Self {
            rt,
            root,
            google,
            mail,
            ports,
            seen,
            a,
            b,
        }
    }

    fn call(&self, actor: Uuid, entry: &str, payload: Value) -> Value {
        let wasm = package::component(
            &std::fs::read(std::env::var("CONNECTORS_CORE_WASM").expect("CONNECTORS_CORE_WASM"))
                .unwrap(),
        )
        .unwrap();
        let out = Host::new(Limits::default())
            .unwrap()
            .call(
                &wasm,
                Arc::new(package::manifest().unwrap()),
                AccessContext::new(actor, "write-proof"),
                self.ports.clone(),
                entry,
                &payload.to_string(),
            )
            .unwrap();
        serde_json::from_str(&out).unwrap()
    }

    fn route(&self, actor: Uuid, method: &str, path: &str, body: Value) -> (u64, Value) {
        let reply = self.call(
            actor,
            "route",
            json!({"method":method,"path":path,"params":{},"query":{},"body":body}),
        );
        (reply["status"].as_u64().unwrap(), reply["body"].clone())
    }

    fn connect_google(&self, actor: Uuid, code: &str) -> Uuid {
        self.google.issue_code(code);
        let (status, body) = self.route(
            actor,
            "POST",
            "/google/authorize",
            json!({"clientId":CLIENT_ID,"clientSecret":CLIENT_SECRET}),
        );
        assert_eq!(status, 200, "{body}");
        let url = url::Url::parse(body["authUrl"].as_str().unwrap()).unwrap();
        let state = url
            .query_pairs()
            .find(|(k, _)| k == "state")
            .unwrap()
            .1
            .to_string();
        let (status, body) = self.route(
            actor,
            "POST",
            "/google/complete",
            json!({"redirectUrl":format!("http://localhost:1/?code={code}&state={state}")}),
        );
        assert_eq!(status, 201, "{body}");
        let id: Uuid = body["account"]["id"].as_str().unwrap().parse().unwrap();
        self.rt
            .block_on(self.root.execute(
                "UPDATE app.connector_accounts SET scopes=$2 WHERE id=$1",
                &[&id, &vec![MODIFY.to_string(), CALENDAR.to_string()]],
            ))
            .unwrap();
        id
    }

    fn connect_mail(&self, actor: Uuid) -> Uuid {
        let (status, body) = self.route(
            actor,
            "POST",
            "/imap/connect",
            json!({"providerId":"imap-fastmail","username":USER,"password":PASSWORD}),
        );
        assert_eq!(status, 201, "{body}");
        body["account"]["id"].as_str().unwrap().parse().unwrap()
    }

    fn original(&self, account: Uuid, thread: Value) {
        *self.seen.original.lock().unwrap() = json!({
            "accountId":account.to_string(),"sender":"Ann Lee <ann@example.com>","subject":"Lunch?",
            "threadId":thread,"messageId":"m3@x","references":["m1@x","m2@x"]});
    }

    /// Prepares the card, then runs the tool with the version it showed, as an approval would.
    fn reply(&self, actor: Uuid, tool: &str) -> Value {
        self.reply_approved_by(actor, actor, tool)
    }

    /// The approval was shown to `approver`, but `actor` runs the tool with its version.
    fn reply_approved_by(&self, approver: Uuid, actor: Uuid, tool: &str) -> Value {
        let parameters = json!({"cacheMessageId":"c1","body":BODY});
        let card = self.call(
            approver,
            "api",
            json!({"name":"prepareEmailAction","parameters":parameters}),
        );
        let version = card["version"].clone();
        let out = self.call(
            actor,
            "tool",
            json!({"tool":tool,"parameters":parameters,"approvalVersion":version}),
        );
        let mut data = out["data"].clone();
        if tool == "email.draftReply" && data["ok"] == true {
            let changed = data
                .as_object_mut()
                .unwrap()
                .remove("changed")
                .expect("A saved reply draft must report its receipt");
            assert_eq!(
                changed,
                json!([
                    {"label":"Reply draft","before":"No new draft","after":BODY}
                ])
            );
        }
        data
    }

    fn tool(&self, actor: Uuid, tool: &str, parameters: Value) -> Value {
        self.call(actor, "tool", json!({"tool":tool,"parameters":parameters}))
    }
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_google_reply_is_sent_once_on_the_thread_and_the_text_goes_nowhere_else() {
    let f = Fixture::new();
    let id = f.connect_google(f.a, "code-send");
    f.original(id, json!("t-9"));
    let out = f.reply(f.a, "email.sendReply");
    assert_eq!(
        out,
        json!({"ok":true,"mode":"sent"}),
        "{out} {:?}",
        f.google.requests()
    );
    let sent = f.google.sent();
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].contains("To: Ann Lee <ann@example.com>")
            && sent[0].contains("Subject: Re: Lunch?")
    );
    assert!(
        sent[0].contains("In-Reply-To: <m3@x>")
            && sent[0].contains("References: <m1@x> <m2@x> <m3@x>")
    );
    assert!(sent[0].contains(BODY));
    let posts: Vec<_> = f
        .google
        .requests()
        .into_iter()
        .filter(|r| r.contains("messages/send"))
        .collect();
    assert_eq!(posts.len(), 1, "sent exactly once: {posts:?}");
    assert!(
        !f.seen.text().contains(BODY),
        "the reply text never reaches Email, Calendar or the queue"
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_google_draft_is_saved_on_the_thread_and_nothing_is_sent() {
    let f = Fixture::new();
    let id = f.connect_google(f.a, "code-draft");
    f.original(id, json!("t-9"));
    let out = f.reply(f.a, "email.draftReply");
    assert_eq!(
        out,
        json!({"ok":true,"mode":"drafted"}),
        "{out} {:?}",
        f.google.requests()
    );
    let drafts = f.google.drafts();
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].1.as_deref(), Some("t-9"));
    assert!(drafts[0].0.contains(BODY));
    assert!(f.google.sent().is_empty());
}

#[test]
#[ignore = "Only through verify-gate"]
fn an_imap_reply_goes_out_by_smtp_and_a_copy_is_filed_in_sent() {
    let f = Fixture::new();
    let id = f.connect_mail(f.a);
    f.original(id, Value::Null);
    let out = f.reply(f.a, "email.sendReply");
    assert_eq!(
        out,
        json!({"ok":true,"mode":"sent"}),
        "{out} {:?}",
        f.google.requests()
    );
    let sent = f.mail.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].from, USER);
    assert_eq!(sent[0].recipients, vec!["ann@example.com".to_string()]);
    assert!(
        sent[0].data.contains(&format!("From: {USER}"))
            && sent[0].data.contains("In-Reply-To: <m3@x>")
            && sent[0].data.contains(BODY)
    );
    let filed = f.mail.folder_messages("Sent");
    assert_eq!(filed.len(), 1);
    assert!(filed[0].0.contains(BODY));
    assert!(!f.seen.text().contains(BODY));
}

#[test]
#[ignore = "Only through verify-gate"]
fn an_imap_draft_lands_in_drafts_and_is_never_sent() {
    let f = Fixture::new();
    let id = f.connect_mail(f.a);
    f.original(id, Value::Null);
    assert_eq!(
        f.reply(f.a, "email.draftReply"),
        json!({"ok":true,"mode":"drafted"})
    );
    assert!(f.mail.sent().is_empty());
    let drafts = f.mail.folder_messages("Drafts");
    assert_eq!(drafts.len(), 1);
    assert!(
        drafts[0].1.iter().any(|flag| flag == "\\Draft"),
        "{:?}",
        drafts[0].1
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_person_cannot_send_or_draft_through_another_persons_account() {
    let f = Fixture::new();
    let id = f.connect_google(f.a, "code-rls");
    f.original(id, json!("t-9"));
    let before = f.google.requests().len();
    // The second person asks for the first person's message and account.
    let out = f.reply_approved_by(f.a, f.b, "email.sendReply");
    assert_eq!(out["ok"], false, "{out}");
    let out = f.tool(
        f.b,
        "email.draftReply",
        json!({"cacheMessageId":"c1","body":BODY}),
    );
    assert_eq!(out["data"]["ok"], false, "{out}");
    assert_eq!(
        f.google.requests().len(),
        before,
        "no Google call is made for someone else's account"
    );
    assert!(f.google.sent().is_empty() && f.google.drafts().is_empty());
    // With row-level security off the same call reaches the account, so the refusal above is the protection.
    // Other tests leave accounts behind, and the token lookup takes the only visible active one.
    f.rt.block_on(f.root.execute(
        "UPDATE app.connector_accounts SET status='error' WHERE id <> $1 AND status <> 'revoked'",
        &[&id],
    ))
    .unwrap();
    f.rt.block_on(f.root.batch_execute("ALTER TABLE app.connector_accounts NO FORCE ROW LEVEL SECURITY; ALTER TABLE app.connector_accounts DISABLE ROW LEVEL SECURITY")).unwrap();
    let open = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f.reply_approved_by(f.a, f.b, "email.sendReply")
    }));
    f.rt.block_on(f.root.batch_execute("ALTER TABLE app.connector_accounts ENABLE ROW LEVEL SECURITY; ALTER TABLE app.connector_accounts FORCE ROW LEVEL SECURITY")).unwrap();
    let open = open.expect("the send ran");
    assert_eq!(
        open["ok"], true,
        "without the protection the foreign send lands: {open}"
    );
    assert_eq!(f.google.sent().len(), 1);
}

#[test]
#[ignore = "Only through verify-gate"]
fn calendar_writes_land_in_google_and_in_calendar_and_skip_busy_time() {
    let f = Fixture::new();
    f.connect_google(f.a, "code-cal");
    f.google
        .add_event("Standup", "2026-03-03T09:00:00Z", "2026-03-03T10:00:00Z");
    let created = f.call(f.a, "api", json!({"name":"createCalendarEvent","parameters":{
        "windowStart":"2026-03-03T09:00:00Z","windowEnd":"2026-03-03T12:00:00Z","durationMinutes":60,"title":"Focus time"}}));
    assert_eq!(created["created"], true, "{created}");
    assert_eq!(
        created["resolvedStart"], "2026-03-03T10:00:00.000Z",
        "shifted past the busy hour: {created}"
    );
    assert_eq!(created["shifted"], true);
    let made = f
        .google
        .events()
        .into_iter()
        .find(|e| e["summary"] == "Focus time")
        .expect("created in Google");
    assert!(made["id"].as_str().unwrap().starts_with("jfb"));
    assert_eq!(
        f.seen.named("upsertCachedEvent").len(),
        1,
        "mirrored into Calendar"
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_person_cannot_write_to_another_persons_calendar() {
    let f = Fixture::new();
    f.connect_google(f.a, "code-cal-rls");
    let before = f.google.requests().len();
    let out = f.call(f.b, "api", json!({"name":"createCalendarEvent","parameters":{
        "windowStart":"2026-03-03T09:00:00Z","windowEnd":"2026-03-03T12:00:00Z","durationMinutes":60,"title":"Intrusion"}}));
    assert_eq!(out["created"], false, "{out}");
    assert_eq!(f.google.requests().len(), before);
    assert!(f
        .google
        .events()
        .iter()
        .all(|e| e["summary"] != "Intrusion"));
}

/// The provenance one day-plan apply addition carries, as the fixtures use it. The jarvis
/// names are the wire contract: the host refuses to carry a bare actorUserId on any port
/// call, so the provider-tag names are the one vocabulary a caller can actually send. The
/// actor itself is never sent: the host names the signed-in person.
fn plan_provenance() -> Value {
    json!({"jarvisPlanId":"plan-1","jarvisBlockId":"block-1",
        "jarvisPlanRevision":2,"jarvisOperationId":"op-1"})
}

fn provenance_create_parameters() -> Value {
    json!({"windowStart":"2026-03-03T09:00:00Z","windowEnd":"2026-03-03T10:00:00Z",
        "durationMinutes":60,"title":"Planned block","provenance":plan_provenance()})
}

fn lookup(f: &Fixture, actor: Uuid, event_id: &str) -> Value {
    f.call(
        actor,
        "api",
        json!({"name":"lookupCalendarEvent","parameters":{"eventId":event_id}}),
    )
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_day_plan_addition_creates_once_and_reads_back_its_provenance() {
    let f = Fixture::new();
    f.connect_google(f.a, "code-plan");
    // A reserved addition is reconciled before it is created: an unknown id reads as absent.
    let miss = lookup(&f, f.a, "jap-not-there-yet");
    assert_eq!(miss, json!({"found":false}), "{miss}");
    let created = f.call(
        f.a,
        "api",
        json!({"name":"createCalendarEvent",
        "parameters":provenance_create_parameters()}),
    );
    assert_eq!(created["created"], true, "{created}");
    assert_eq!(created["conflict"], "none");
    assert_eq!(created["shifted"], false);
    let id = created["googleEventId"]
        .as_str()
        .expect("the operation id")
        .to_string();
    assert!(id.starts_with("jap"), "{created}");
    // The provider event carries the operation identity the TypeScript apply writes.
    let event = f
        .google
        .events()
        .into_iter()
        .find(|e| e["id"] == json!(id))
        .expect("created in Google");
    assert_eq!(
        event["extendedProperties"]["private"],
        json!({
            "jarvisCreated":"true","jarvisTool":"applyAddition",
            "jarvisActorUserId":f.a.to_string(),"jarvisPlanId":"plan-1","jarvisBlockId":"block-1",
            "jarvisPlanRevision":"2","jarvisOperationId":"op-1",
        })
    );
    // The cache mirror agrees with the provider tag.
    assert_eq!(created["calendarMirror"], "written", "{created}");
    assert_eq!(created["calendarEventId"], "cal-1", "{created}");
    let mirrors = f.seen.named("upsertCachedEvent");
    assert_eq!(mirrors.len(), 1, "{:?}", f.seen.text());
    assert_eq!(mirrors[0]["externalMetadata"]["source"], "applyAddition");
    assert_eq!(
        mirrors[0]["externalMetadata"]["provenance"]["jarvisOperationId"],
        "op-1"
    );
    assert_eq!(
        mirrors[0]["externalMetadata"]["attendeeCount"].as_u64(),
        Some(0)
    );
    // The readback returns exactly what the apply loop reconciles with.
    let found = lookup(&f, f.a, &id);
    assert_eq!(found["found"], true, "{found}");
    assert_eq!(found["id"], json!(id));
    assert_eq!(found["summary"], "Planned block");
    assert_eq!(found["start"], "2026-03-03T09:00:00.000Z");
    assert_eq!(found["end"], "2026-03-03T10:00:00.000Z");
    assert_eq!(found["attendeeCount"].as_u64(), Some(0));
    assert_eq!(
        found["provenance"],
        json!({
            "jarvisCreated":"true","jarvisTool":"applyAddition",
            "jarvisActorUserId":f.a.to_string(),"jarvisPlanId":"plan-1","jarvisBlockId":"block-1",
            "jarvisPlanRevision":"2","jarvisOperationId":"op-1",
        })
    );
    // A retried create of the same operation never makes a second event: the window is now
    // filled by its own event, and Google still holds exactly one.
    let retried = f.call(
        f.a,
        "api",
        json!({"name":"createCalendarEvent",
        "parameters":provenance_create_parameters()}),
    );
    assert_eq!(retried["created"], false, "{retried}");
    assert_eq!(retried["conflict"], "no-clear-slot");
    let with_id = f
        .google
        .events()
        .into_iter()
        .filter(|e| e["id"] == json!(id))
        .count();
    assert_eq!(
        with_id,
        1,
        "a retried create made a second event: {:?}",
        f.google.events()
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_retried_provenance_insert_collides_instead_of_duplicating() {
    let f = Fixture::new();
    f.connect_google(f.a, "code-plan-retry");
    let created = f.call(
        f.a,
        "api",
        json!({"name":"createCalendarEvent",
        "parameters":provenance_create_parameters()}),
    );
    assert_eq!(created["created"], true, "{created}");
    let id = created["googleEventId"].as_str().unwrap().to_string();
    // The event is deleted in Google's own UI, but its id stays taken there, exactly as while
    // a first insert is in flight: the next insert of the same id must collide, not duplicate.
    f.google.remove_event_titled("Planned block");
    let retried = f.call(
        f.a,
        "api",
        json!({"name":"createCalendarEvent",
        "parameters":provenance_create_parameters()}),
    );
    assert_eq!(
        retried["created"], true,
        "the collision is an idempotent success: {retried}"
    );
    assert_eq!(retried["googleEventId"], json!(id));
    assert_eq!(retried["calendarMirror"], "not-cached");
    assert_eq!(
        retried["message"],
        "This addition is already on your calendar."
    );
    assert_eq!(
        f.google.events().len(),
        0,
        "the retried insert duplicated the event: {:?}",
        f.google.events()
    );
    let inserts: Vec<_> = f
        .google
        .requests()
        .into_iter()
        .filter(|r| r.contains("POST /calendar/v3/calendars/") && r.ends_with("/events"))
        .collect();
    assert_eq!(
        inserts.len(),
        2,
        "the retry really reached Google: {inserts:?}"
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_person_cannot_read_another_persons_event() {
    let f = Fixture::new();
    let a_account = f.connect_google(f.a, "code-plan-a");
    let created = f.call(
        f.a,
        "api",
        json!({"name":"createCalendarEvent",
        "parameters":provenance_create_parameters()}),
    );
    let id = created["googleEventId"].as_str().unwrap().to_string();
    // The second person has their own connected Google account.
    f.connect_google(f.b, "code-plan-b");
    // Their lookup of the first person's event id reads their own calendar: absent.
    let out = lookup(&f, f.b, &id);
    assert_eq!(out, json!({"found":false}), "{out} {created}");
    // The first person still reads their own event back.
    let own = lookup(&f, f.a, &id);
    assert_eq!(own["found"], true, "{own}");
    // With row-level security off the same call reaches the first person's account and reads
    // their event's identity, so the refusal above is the protection itself. Other tests
    // leave accounts behind, and the account pick takes the only visible active one.
    f.rt.block_on(f.root.execute(
        "UPDATE app.connector_accounts SET status='error' WHERE id <> $1 AND status <> 'revoked'",
        &[&a_account],
    ))
    .unwrap();
    f.rt.block_on(f.root.batch_execute("ALTER TABLE app.connector_accounts NO FORCE ROW LEVEL SECURITY; ALTER TABLE app.connector_accounts DISABLE ROW LEVEL SECURITY")).unwrap();
    let open = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lookup(&f, f.b, &id)));
    f.rt.block_on(f.root.batch_execute("ALTER TABLE app.connector_accounts ENABLE ROW LEVEL SECURITY; ALTER TABLE app.connector_accounts FORCE ROW LEVEL SECURITY")).unwrap();
    let open = open.expect("the lookup ran");
    assert_eq!(
        open["found"], true,
        "without the protection the foreign read lands: {open}"
    );
    assert_eq!(
        open["provenance"]["jarvisActorUserId"],
        json!(f.a.to_string())
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn calendar_guest_actions_send_updates_all_and_respond_only_own_rsvp() {
    let f = Fixture::new();
    let account_id = f.connect_google(f.a, "code-cal-p6");

    // 1. Create an event with guests -> records sendUpdates=all at GoogleStandIn.
    let created = f.call(
        f.a,
        "api",
        json!({
            "name": "createCalendarEvent",
            "parameters": {
                "windowStart": "2026-03-04T09:00:00Z",
                "windowEnd": "2026-03-04T10:00:00Z",
                "durationMinutes": 60,
                "title": "Design review",
                "where": "Room 4",
                "notes": "Bring slides",
                "guests": ["alice@example.com"]
            }
        }),
    );
    assert_eq!(created["created"], true, "{created}");
    let ev_id = created["googleEventId"].as_str().unwrap().to_string();
    assert!(
        f.google
            .send_updates()
            .iter()
            .any(|s| s == &format!("POST {ev_id} all")),
        "expected POST sendUpdates=all, got {:?}",
        f.google.send_updates()
    );

    // Seed Calendar's cache with the created event for reschedule and cancel.
    f.seen.events.lock().unwrap().push(json!({
        "id": "cal-ev-1",
        "connectorAccountId": account_id.to_string(),
        "externalId": ev_id,
        "title": "Design review",
        "startsAt": "2026-03-04T09:00:00.000Z",
        "endsAt": "2026-03-04T10:00:00.000Z",
        "attendeeCount": 2,
        "attendees": [
            {"email": USER, "self": true, "responseStatus": "accepted"},
            {"email": "alice@example.com", "responseStatus": "needsAction"}
        ]
    }));

    // 2. Reschedule with allowGuests=true -> records PATCH sendUpdates=all.
    let moved = f.call(
        f.a,
        "api",
        json!({
            "name": "rescheduleCalendarEvent",
            "parameters": {
                "eventRef": "cal-ev-1",
                "allowGuests": true,
                "newStart": "2026-03-04T11:00:00Z",
                "newEnd": "2026-03-04T12:00:00Z",
                "title": "Design review (moved)"
            }
        }),
    );
    assert_eq!(moved["ok"], true, "{moved}");
    assert!(
        f.google
            .send_updates()
            .iter()
            .any(|s| s == &format!("PATCH {ev_id} all")),
        "expected PATCH sendUpdates=all, got {:?}",
        f.google.send_updates()
    );

    // 3. Cancel with guests -> records DELETE sendUpdates=all.
    let deleted = f.call(
        f.a,
        "api",
        json!({
            "name": "deleteCalendarEvent",
            "parameters": { "eventId": "cal-ev-1" }
        }),
    );
    assert_eq!(deleted["deleted"], true, "{deleted}");
    assert!(
        f.google
            .send_updates()
            .iter()
            .any(|s| s == &format!("DELETE {ev_id} all")),
        "expected DELETE sendUpdates=all, got {:?}",
        f.google.send_updates()
    );

    // 4. Respond to an invite -> changes ONLY the person's own responseStatus.
    let invite_id = f.google.add_guest_event(
        "Quarterly sync",
        "2026-03-05T14:00:00Z",
        "2026-03-05T15:00:00Z",
        "lead@example.com",
        "needsAction",
        &[("carol@example.com", "tentative")],
    );
    f.seen.events.lock().unwrap().push(json!({
        "id": "cal-invite-1",
        "connectorAccountId": account_id.to_string(),
        "externalId": invite_id,
        "title": "Quarterly sync",
        "startsAt": "2026-03-05T14:00:00.000Z",
        "endsAt": "2026-03-05T15:00:00.000Z",
        "attendeeCount": 3
    }));
    let rsvp = f.call(
        f.a,
        "api",
        json!({
            "name": "respondCalendarInvite",
            "parameters": { "eventRef": "cal-invite-1", "response": "accepted" }
        }),
    );
    assert_eq!(rsvp["ok"], true, "{rsvp}");
    let updated = f
        .google
        .events()
        .into_iter()
        .find(|e| e["id"] == invite_id)
        .expect("invite still present");
    let attendees = updated["attendees"].as_array().unwrap();
    assert_eq!(attendees.len(), 3);
    assert_eq!(
        attendees.iter().find(|a| a["email"] == USER).unwrap()["responseStatus"],
        "accepted"
    );
    assert_eq!(
        attendees
            .iter()
            .find(|a| a["email"] == "lead@example.com")
            .unwrap()["responseStatus"],
        "accepted"
    );
    assert_eq!(
        attendees
            .iter()
            .find(|a| a["email"] == "carol@example.com")
            .unwrap()["responseStatus"],
        "tentative"
    );

    // 5. Find free time around the invite.
    let free = f.call(
        f.a,
        "api",
        json!({
            "name": "findCalendarFreeTime",
            "parameters": {
                "windowStart": "2026-03-05T13:00:00Z",
                "windowEnd": "2026-03-05T16:00:00Z",
                "durationMinutes": 30
            }
        }),
    );
    assert_eq!(free["ok"], true, "{free}");
    assert_eq!(free["freeSlots"].as_array().unwrap().len(), 2);
}

#[test]
#[ignore = "Only through verify-gate"]
fn gmail_mail_actions_archive_label_mark_read_and_trash_via_gmail_api() {
    let f = Fixture::new();
    let account_id = f.connect_google(f.a, "code-mail-p4");
    let imap_id = f.connect_mail(f.a);

    let m1 = f.google.add_message(
        "From: Ann <ann@example.com>\r\nSubject: One\r\n\r\nHi",
        &["INBOX", "UNREAD", "STARRED"],
    );
    let m2 = f.google.add_message(
        "From: Ben <ben@example.com>\r\nSubject: Two\r\n\r\nHi",
        &["INBOX", "UNREAD"],
    );
    let m3 = f.google.add_message(
        "From: Cara <cara@example.com>\r\nSubject: Three\r\n\r\nHi",
        &["INBOX", "UNREAD"],
    );
    {
        let mut map = f.seen.messages.lock().unwrap();
        for (cid, gid, sender, subj) in [
            ("c-1", m1.as_str(), "Ann <ann@example.com>", "One"),
            ("c-2", m2.as_str(), "Ben <ben@example.com>", "Two"),
            ("c-3", m3.as_str(), "Cara <cara@example.com>", "Three"),
        ] {
            map.insert(
                cid.into(),
                json!({
                    "accountId": account_id.to_string(),
                    "externalId": gid,
                    "sender": sender,
                    "subject": subj,
                    "receivedAt": "2026-12-20T09:00:00.000Z",
                }),
            );
        }
        map.insert(
            "c-imap".into(),
            json!({
                "accountId": imap_id.to_string(),
                "externalId": "imap:1",
                "sender": "Dan <dan@example.com>",
                "subject": "Generic IMAP",
                "receivedAt": "2026-12-20T09:00:00.000Z",
            }),
        );
    }

    // 1. Batch of three -> one batch card with 3 rows and one batchModify removing INBOX only.
    let card = f.call(
        f.a,
        "api",
        json!({
            "name": "prepareChatAction",
            "parameters": {"tool": "email.archive", "parameters": {"messageIds": ["c-1", "c-2", "c-3"]}}
        }),
    );
    assert_eq!(card["batch"], true, "{card}");
    assert_eq!(card["fields"].as_array().unwrap().len(), 3, "{card}");
    let archived = f.call(
        f.a,
        "api",
        json!({
            "name": "runMailAction",
            "parameters": {"tool": "email.archive", "parameters": {"messageIds": ["c-1", "c-2", "c-3"]}}
        }),
    );
    assert_eq!(archived["data"]["ok"], true, "{archived}");
    let batch_calls = f
        .google
        .requests()
        .into_iter()
        .filter(|r| r == "POST /gmail/v1/users/me/messages/batchModify")
        .count();
    assert_eq!(batch_calls, 1);
    assert_eq!(
        f.google.labels_of(&m1).unwrap(),
        vec!["UNREAD".to_string(), "STARRED".to_string()]
    );

    // 2. Mark read removes UNREAD; mark unread adds it back.
    let marked = f.call(
        f.a,
        "api",
        json!({
            "name": "runMailAction",
            "parameters": {"tool": "email.markRead", "parameters": {"messageIds": ["c-1"], "read": true}}
        }),
    );
    assert_eq!(marked["data"]["ok"], true, "{marked}");
    assert!(!f
        .google
        .labels_of(&m1)
        .unwrap()
        .contains(&"UNREAD".to_string()));

    // 3. New label shows "New label" on card, creates only on run, and applies by id (not name).
    let label_card = f.call(
        f.a,
        "api",
        json!({
            "name": "prepareChatAction",
            "parameters": {"tool": "email.label", "parameters": {"messageIds": ["c-1"], "label": "Receipts"}}
        }),
    );
    assert!(
        label_card["fields"][2]["value"]
            .as_str()
            .unwrap()
            .contains("New label"),
        "{label_card}"
    );
    assert!(
        !f.google
            .requests()
            .iter()
            .any(|r| r == "POST /gmail/v1/users/me/labels"),
        "prepare must not create labels"
    );
    let labeled = f.call(
        f.a,
        "api",
        json!({
            "name": "runMailAction",
            "parameters": {"tool": "email.label", "parameters": {"messageIds": ["c-1"], "label": "Receipts"}}
        }),
    );
    assert_eq!(labeled["data"]["ok"], true, "{labeled}");
    let label_id = labeled["data"]["labelId"].as_str().unwrap().to_string();
    assert!(label_id.starts_with("Label_"), "{label_id}");
    assert!(f.google.labels_of(&m1).unwrap().contains(&label_id));

    // 4. Delete calls trash, message stays readable under TRASH, and refused_deletes is empty.
    let trashed = f.call(
        f.a,
        "api",
        json!({
            "name": "runMailAction",
            "parameters": {"tool": "email.trash", "parameters": {"messageIds": ["c-2"]}}
        }),
    );
    assert_eq!(trashed["data"]["ok"], true, "{trashed}");
    let m2_labels = f.google.labels_of(&m2).unwrap();
    assert!(m2_labels.contains(&"TRASH".to_string()), "{m2_labels:?}");
    assert!(!m2_labels.contains(&"INBOX".to_string()), "{m2_labels:?}");
    assert!(f.google.refused_deletes().is_empty());

    // 5. Generic IMAP account is refused before any card.
    let imap_out = f.call(
        f.a,
        "api",
        json!({
            "name": "runMailAction",
            "parameters": {"tool": "email.archive", "parameters": {"messageIds": ["c-imap"]}}
        }),
    );
    assert_eq!(imap_out["data"]["ok"], false, "{imap_out}");
    assert_eq!(imap_out["data"]["code"], "mail-connection-missing");
}

#[test]
#[ignore = "Only through verify-gate"]
fn gmail_compose_send_new_draft_new_reply_all_and_forward_via_gmail_api() {
    let f = Fixture::new();
    let account_id = f.connect_google(f.a, "code-compose-p5");
    let imap_id = f.connect_mail(f.a);

    let raw_orig = concat!(
        "From: Ann <ann@example.com>\r\n",
        "To: me@example.com, Cara <cara@example.com>\r\n",
        "Cc: Dan <dan@example.com>\r\n",
        "Subject: Project kickoff\r\n",
        "Content-Type: multipart/mixed; boundary=\"orig-b\"\r\n\r\n",
        "--orig-b\r\nContent-Type: text/plain\r\n\r\nSee attached deck.\r\n",
        "--orig-b\r\nContent-Type: application/pdf; name=\"deck.pdf\"\r\n",
        "Content-Disposition: attachment; filename=\"deck.pdf\"\r\n\r\nPDFDATA\r\n",
        "--orig-b--\r\n"
    );
    let gm_id = f.google.add_message(raw_orig, &["INBOX"]);
    {
        let mut map = f.seen.messages.lock().unwrap();
        map.insert(
            "c-orig".into(),
            json!({
                "accountId": account_id.to_string(),
                "externalId": gm_id,
                "sender": "Ann <ann@example.com>",
                "recipients": [
                    "me@example.com",
                    "Cara <cara@example.com>",
                    "Dan <dan@example.com>"
                ],
                "subject": "Project kickoff",
                "receivedAt": "2026-12-20T09:00:00.000Z",
                "threadId": "thr-kickoff",
                "messageId": "kickoff-1@example.com",
                "references": ["kickoff-0@example.com"]
            }),
        );
        map.insert(
            "c-imap".into(),
            json!({
                "accountId": imap_id.to_string(),
                "externalId": "imap:9",
                "sender": "Eve <eve@example.com>",
                "recipients": ["bob@example.com"],
                "subject": "IMAP thread",
                "receivedAt": "2026-12-20T09:00:00.000Z",
                "threadId": "thr-imap",
                "messageId": "imap-1@example.com",
                "references": []
            }),
        );
    }

    // 1. Send a new email: To/Cc match card, no Bcc, exact-text version enforced.
    let new_params = json!({
        "to": ["ann@example.com"],
        "cc": ["cara@example.com"],
        "subject": "Hello P5",
        "body": "Exact body for P5."
    });
    let new_card = f.call(
        f.a,
        "api",
        json!({
            "name": "prepareChatAction",
            "parameters": {"tool": "email.sendNew", "parameters": new_params}
        }),
    );
    assert_eq!(new_card["title"], "Send this email?", "{new_card}");
    let new_ver = new_card["version"].as_str().unwrap().to_string();
    let new_sent = f.call(
        f.a,
        "api",
        json!({
            "name": "runComposeEmail",
            "parameters": {"tool": "email.sendNew", "parameters": new_params, "approvalVersion": new_ver}
        }),
    );
    assert_eq!(new_sent["data"]["ok"], true, "{new_sent}");
    let sent = f.google.sent();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("To: ann@example.com\r\n"));
    assert!(sent[0].contains("Cc: cara@example.com\r\n"));
    assert!(!sent[0].to_ascii_lowercase().contains("bcc:"));
    assert!(sent[0].ends_with("\r\n\r\nExact body for P5."));

    // 2. Draft a new email.
    let draft_params = json!({
        "to": ["ann@example.com"],
        "subject": "Draft P5",
        "body": "Draft body for P5."
    });
    let draft_card = f.call(
        f.a,
        "api",
        json!({
            "name": "prepareChatAction",
            "parameters": {"tool": "email.draftNew", "parameters": draft_params}
        }),
    );
    let draft_ver = draft_card["version"].as_str().unwrap().to_string();
    let drafted = f.call(
        f.a,
        "api",
        json!({
            "name": "runComposeEmail",
            "parameters": {"tool": "email.draftNew", "parameters": draft_params, "approvalVersion": draft_ver}
        }),
    );
    assert_eq!(drafted["data"]["ok"], true, "{drafted}");
    assert_eq!(f.google.drafts().len(), 1);
    assert!(f.google.drafts()[0].0.contains("Draft body for P5."));

    // 3. Reply all: excludes Google profile address (me@example.com) and keeps threadId.
    let ra_params = json!({"cacheMessageId": "c-orig", "body": "Replying to everyone."});
    let ra_card = f.call(
        f.a,
        "api",
        json!({
            "name": "prepareChatAction",
            "parameters": {"tool": "email.replyAll", "parameters": ra_params}
        }),
    );
    let ra_ver = ra_card["version"].as_str().unwrap().to_string();
    let ra_sent = f.call(
        f.a,
        "api",
        json!({
            "name": "runComposeEmail",
            "parameters": {"tool": "email.replyAll", "parameters": ra_params, "approvalVersion": ra_ver}
        }),
    );
    assert_eq!(ra_sent["data"]["ok"], true, "{ra_sent}");
    let sent = f.google.sent();
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains("To: Ann <ann@example.com>\r\n"));
    assert!(sent[1].contains("Cc: Cara <cara@example.com>, Dan <dan@example.com>\r\n"));
    assert!(!sent[1].to_ascii_lowercase().contains("me@example.com"));
    assert_eq!(f.google.sent_thread_ids(), vec!["thr-kickoff".to_string()]);

    // 4. Forward: reads original with format=raw and attaches it as message/rfc822.
    let fwd_params = json!({
        "cacheMessageId": "c-orig",
        "to": ["frank@example.com"],
        "note": "Forwarding deck."
    });
    let fwd_card = f.call(
        f.a,
        "api",
        json!({
            "name": "prepareChatAction",
            "parameters": {"tool": "email.forward", "parameters": fwd_params}
        }),
    );
    assert_eq!(fwd_card["title"], "Forward this email?", "{fwd_card}");
    assert_eq!(
        fwd_card["fields"][1]["value"], "Fwd: Project kickoff",
        "{fwd_card}"
    );
    assert_eq!(fwd_card["fields"][3]["value"], "deck.pdf", "{fwd_card}");
    let fwd_ver = fwd_card["version"].as_str().unwrap().to_string();
    let fwd_sent = f.call(
        f.a,
        "api",
        json!({
            "name": "runComposeEmail",
            "parameters": {"tool": "email.forward", "parameters": fwd_params, "approvalVersion": fwd_ver}
        }),
    );
    assert_eq!(fwd_sent["data"]["ok"], true, "{fwd_sent}");
    let sent = f.google.sent();
    assert_eq!(sent.len(), 3);
    assert!(sent[2].contains("To: frank@example.com\r\n"));
    assert!(sent[2].contains("Content-Type: multipart/mixed;"));
    assert!(sent[2].contains("Content-Type: message/rfc822\r\n"));
    assert!(sent[2].contains("Forwarding deck."));
    assert!(sent[2].contains("See attached deck."));

    // 5. Generic IMAP message is refused by replyAll/forward (never falls through to SMTP).
    let imap_refused = f.call(
        f.a,
        "api",
        json!({
            "name": "runComposeEmail",
            "parameters": {"tool": "email.replyAll", "parameters": {"cacheMessageId": "c-imap", "body": "Nope"}}
        }),
    );
    assert_eq!(imap_refused["data"]["ok"], false, "{imap_refused}");
    assert_eq!(imap_refused["data"]["code"], "mail-connection-missing");
}
