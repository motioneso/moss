use moss_connectors::{handle, testing::Fake};
use serde_json::{json, Value};

fn call(host: &Fake, method: &str, path: &str, id: Option<&str>, body: Value) -> (u64, Value) {
    let request = json!({"method":method,"path":path,"params":id.map(|i| json!({"id":i})).unwrap_or(json!({})),"body":body});
    let reply: Value =
        serde_json::from_str(&handle(host, "route", &request.to_string()).unwrap()).unwrap();
    (reply["status"].as_u64().unwrap(), reply["body"].clone())
}

#[test]
fn create_returns_201_and_a_safe_account() {
    let host = Fake::default();
    let (status, body) = call(
        &host,
        "POST",
        "/accounts",
        None,
        json!({"providerId":"google","tokenPayload":{"refresh":"SENTINEL-TOKEN"}}),
    );
    assert_eq!(status, 201);
    assert_eq!(body["account"]["hasSecret"], true);
    assert!(!body.to_string().contains("SENTINEL-TOKEN"));
}
#[test]
fn every_response_hides_planted_secrets() {
    let host = Fake::default();
    let secret = json!({"password":"SENTINEL-PASSWORD","access":"SENTINEL-ACCESS"});
    let mut seen = Vec::new();
    seen.push(call(
        &host,
        "POST",
        "/accounts",
        None,
        json!({"providerId":"google","tokenPayload":secret}),
    ));
    seen.push(call(
        &host,
        "POST",
        "/accounts",
        None,
        json!({"providerId":"nope","tokenPayload":secret}),
    ));
    seen.push(call(
        &host,
        "POST",
        "/accounts",
        None,
        json!({"providerId":"outlook-browser-calendar","tokenPayload":secret}),
    ));
    seen.push(call(
        &host,
        "POST",
        "/accounts",
        None,
        json!({"tokenPayload":secret}),
    ));
    seen.push(call(
        &host,
        "PATCH",
        "/accounts/:id",
        Some("acct-1"),
        json!({"tokenPayload":secret,"status":"error"}),
    ));
    seen.push(call(
        &host,
        "PATCH",
        "/accounts/:id",
        Some("missing"),
        json!({"tokenPayload":secret}),
    ));
    seen.push(call(
        &host,
        "POST",
        "/accounts/:id/revoke",
        Some("acct-1"),
        Value::Null,
    ));
    seen.push(call(&host, "GET", "/accounts", None, Value::Null));
    seen.push(call(&host, "GET", "/admin/accounts", None, Value::Null));
    seen.push(call(
        &host,
        "GET",
        "/accounts/:id/feature-grants",
        Some("acct-1"),
        Value::Null,
    ));
    let text = serde_json::to_string(&seen).unwrap();
    assert!(!text.contains("SENTINEL"), "{text}");
}
#[test]
fn a_host_failure_becomes_a_scrubbed_500() {
    let mut host = Fake::default();
    host.failing = true;
    let (status, body) = call(&host, "GET", "/accounts", None, Value::Null);
    assert_eq!(
        (status, body),
        (500, json!({"error":"Internal server error"}))
    );
}
#[test]
fn unknown_routes_are_404() {
    assert_eq!(
        call(&Fake::default(), "GET", "/nothing", None, Value::Null).0,
        404
    );
}
#[test]
fn a_grants_put_sends_one_audit_entry_per_named_feature() {
    let host = Fake::default().with_account(
        "acct-9",
        "google",
        &["https://www.googleapis.com/auth/gmail.modify"],
    );
    let (status, body) = call(
        &host,
        "PUT",
        "/accounts/:id/feature-grants",
        Some("acct-9"),
        json!({"email":false}),
    );
    assert_eq!(
        (status, body),
        (200, json!({"email":false,"calendar":false}))
    );
    let writes = host.writes.borrow();
    let audit = &writes.last().unwrap()["parameters"]["audit"];
    assert_eq!(audit, &json!([{"feature":"email","enabled":false}]));
}

#[test]
fn deleting_a_connection_removes_it_from_the_list() {
    let host = Fake::default();
    call(
        &host,
        "POST",
        "/accounts",
        None,
        json!({"providerId":"google","tokenPayload":{"refresh":"x"}}),
    );
    let (status, body) = call(
        &host,
        "GET",
        "/accounts/:id/removal-preview",
        Some("acct-1"),
        Value::Null,
    );
    assert_eq!((status, body), (200, json!({"emails":1240,"events":85})));
    let (status, body) = call(
        &host,
        "DELETE",
        "/accounts/:id",
        Some("acct-1"),
        Value::Null,
    );
    assert_eq!((status, body["deleted"].clone()), (200, json!(true)));
    let (_, list) = call(&host, "GET", "/accounts", None, Value::Null);
    assert_eq!(list["accounts"], json!([]));
}

#[test]
fn deleting_a_missing_connection_is_a_404() {
    let host = Fake::default();
    assert_eq!(
        call(&host, "DELETE", "/accounts/:id", Some("nope"), Value::Null).0,
        404
    );
    assert_eq!(
        call(
            &host,
            "GET",
            "/accounts/:id/removal-preview",
            Some("nope"),
            Value::Null
        )
        .0,
        404
    );
}

#[test]
fn listing_calendar_only_google_account_never_schedules_email_monitor() {
    use moss_module_sdk::{Host, Result};
    use std::cell::RefCell;

    struct Recorder {
        jobs: RefCell<Vec<(String, String)>>,
    }
    impl Host for Recorder {
        fn call(&self, port: &str, op: &str, resource: &str, _p: Value) -> Result<Value> {
            if port == "jobs" {
                self.jobs
                    .borrow_mut()
                    .push((op.to_string(), resource.to_string()));
                return Ok(json!({"id":"row-1"}));
            }
            Ok(match (op, resource) {
                ("get", "connectors.accounts") => json!([{
                    "id": "g-cal",
                    "providerId": "google",
                    "status": "active",
                    "scopes": ["https://www.googleapis.com/auth/calendar"],
                }]),
                ("get", "connectors.feature-grants") => Value::Null,
                _ => Value::Null,
            })
        }
    }
    let host = Recorder {
        jobs: RefCell::default(),
    };
    let request = json!({"method":"GET","path":"/accounts","params":{},"body":Value::Null});
    let reply: Value =
        serde_json::from_str(&handle(&host, "route", &request.to_string()).unwrap()).unwrap();
    assert_eq!(reply["status"], 200);
    let jobs = host.jobs.borrow();
    assert!(
        jobs.iter()
            .any(|(op, q)| op == "schedule" && q == "calendar-monitor"),
        "expected calendar-monitor to be scheduled: {jobs:?}"
    );
    assert!(
        jobs.iter().all(|(_, q)| q != "email-monitor"),
        "GET /accounts must not schedule email-monitor for calendar-only Google: {jobs:?}"
    );
}

/// Records every host call and answers a generic IMAP connect.
struct ImapRecorder {
    calls: std::cell::RefCell<Vec<(String, String, String)>>,
}

impl moss_module_sdk::Host for ImapRecorder {
    fn call(
        &self,
        port: &str,
        op: &str,
        resource: &str,
        _p: Value,
    ) -> moss_module_sdk::Result<Value> {
        self.calls
            .borrow_mut()
            .push((port.to_string(), op.to_string(), resource.to_string()));
        if port == "context" {
            return Ok(json!({"now":"2026-01-01T00:00:00.000Z","id":"uuid-1"}));
        }
        Ok(match (op, resource) {
            ("set", "connectors.imap-connect") => {
                json!({"account": {"id":"imap-1","providerId":"imap-fastmail","status":"active"}})
            }
            _ => Value::Null,
        })
    }
}

fn imap_connect(provider: &str) -> (Value, ImapRecorder) {
    let host = ImapRecorder {
        calls: Default::default(),
    };
    let request = json!({
        "method": "POST",
        "path": "/imap/connect",
        "params": {},
        "body": {"providerId":provider,"username":"u@example.com","password":"abcd efgh ijkl mnop"},
    });
    let reply: Value =
        serde_json::from_str(&handle(&host, "route", &request.to_string()).unwrap()).unwrap();
    (reply, host)
}

#[test]
fn a_direct_imap_gmail_connect_is_refused_before_reaching_the_host() {
    let (reply, host) = imap_connect("imap-gmail");
    assert_eq!(reply["status"], 400, "{reply}");
    assert!(
        host.calls
            .borrow()
            .iter()
            .all(|(_, _, resource)| resource != "connectors.imap-connect"),
        "a refused connect must never reach the host: {:?}",
        host.calls.borrow()
    );
}

#[test]
fn generic_imap_presets_still_connect_and_no_connect_touches_the_google_email_grant() {
    for provider in ["imap-fastmail", "imap-icloud", "imap-yahoo", "imap-proton"] {
        let (reply, host) = imap_connect(provider);
        assert_eq!(reply["status"], 201, "{provider}: {reply}");
        assert!(
            host.calls
                .borrow()
                .iter()
                .all(|(port, op, r)| !r.contains("feature-grants")
                    && !(port == "jobs" && op == "unschedule")),
            "{provider} must not change a Google grant: {:?}",
            host.calls.borrow()
        );
    }
}
