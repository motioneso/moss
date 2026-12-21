//! Digest mail: Google before IMAP, no sender, no reply-path gates, CRLF MIME.
use moss_connectors::digest_mail::send;
use moss_module_sdk::{Host, Result};
use serde_json::{json, Value};
use std::cell::RefCell;

struct Script {
    accounts: Value,
    wrote: Value,
    calls: RefCell<Vec<(String, Value)>>,
}

impl Host for Script {
    fn call(&self, _: &str, op: &str, resource: &str, p: Value) -> Result<Value> {
        self.calls.borrow_mut().push((resource.to_string(), p));
        Ok(match (op, resource) {
            ("get", "connectors.context-setup") => json!({"accounts":self.accounts,"grants":{}}),
            _ => self.wrote.clone(),
        })
    }
}

fn script(accounts: Value) -> Script {
    Script {
        accounts,
        wrote: json!({"result":"ok"}),
        calls: RefCell::default(),
    }
}

fn input() -> Value {
    json!({"to":"ann@example.com","subject":"Moss notification digest","body":"line one\nline two"})
}

fn write(h: &Script) -> Option<(String, Value)> {
    h.calls
        .borrow()
        .iter()
        .find(|c| c.0.starts_with("connectors.write-"))
        .cloned()
}

#[test]
fn google_is_chosen_before_imap_even_when_listed_later() {
    let h = script(json!([
        {"id":"i1","providerType":"imap","status":"active"},
        {"id":"g1","providerType":"google","status":"active","scopes":[]},
    ]));
    assert_eq!(send(&h, &input()).unwrap(), json!({"sent":true}));
    let (resource, p) = write(&h).unwrap();
    assert_eq!(resource, "connectors.write-gmail-send");
    assert_eq!(p["accountId"], "g1");
}

#[test]
fn calendar_only_google_falls_back_to_active_imap_sender() {
    let h = script(json!([
        {"id":"g1","providerType":"google","status":"active","scopes":["https://www.googleapis.com/auth/calendar"]},
        {"id":"i1","providerType":"imap","status":"active","scopes":["email.read"]},
    ]));
    assert_eq!(send(&h, &input()).unwrap(), json!({"sent":true}));
    let (resource, p) = write(&h).unwrap();
    assert_eq!(resource, "connectors.write-imap-send");
    assert_eq!(p["accountId"], "i1");
}

#[test]
fn first_active_imap_sends_when_no_google_is_active() {
    let h = script(json!([
        {"id":"g0","providerType":"google","status":"disconnected"},
        {"id":"i0","providerType":"imap","status":"error"},
        {"id":"i1","providerType":"imap","status":"active"},
        {"id":"i2","providerType":"imap","status":"active"},
    ]));
    assert_eq!(send(&h, &input()).unwrap(), json!({"sent":true}));
    let (resource, p) = write(&h).unwrap();
    assert_eq!(resource, "connectors.write-imap-send");
    assert_eq!(p["accountId"], "i1");
    assert_eq!(p["to"], "ann@example.com");
}

#[test]
fn no_active_account_means_no_send() {
    let h = script(json!([{"id":"i0","providerType":"imap","status":"error"}]));
    assert_eq!(
        send(&h, &input()).unwrap(),
        json!({"sent":false,"reason":"no-sender"})
    );
    assert!(write(&h).is_none());
}

#[test]
fn a_refused_write_reports_failed() {
    let mut h = script(json!([{"id":"i1","providerType":"imap","status":"active"}]));
    h.wrote = json!({"result":"auth_failed"});
    assert_eq!(
        send(&h, &input()).unwrap(),
        json!({"sent":false,"reason":"failed"})
    );
}

#[test]
fn the_message_is_crlf_plain_text_and_needs_no_scope_or_grant() {
    let h = script(json!([{"id":"g1","providerType":"google","status":"active","scopes":[]}]));
    send(&h, &input()).unwrap();
    let mime = write(&h).unwrap().1["mime"].as_str().unwrap().to_string();
    assert!(mime.starts_with(
        "To: ann@example.com\r\nSubject: Moss notification digest\r\nMIME-Version: 1.0\r\n"
    ));
    assert!(mime.ends_with("\r\n\r\nline one\r\nline two"));
}

#[test]
fn a_missing_field_is_refused() {
    let h = script(json!([]));
    assert!(send(&h, &json!({"to":"a@b.c","subject":"s","body":" "})).is_err());
    assert!(send(&h, &json!({"subject":"s","body":"x"})).is_err());
}

#[test]
fn other_modules_cannot_reach_the_send_through_the_api_path() {
    let h = script(json!([{"id":"i1","status":"active","providerType":"imap"}]));
    let request = json!({"name":"sendDigestMail","parameters":input()}).to_string();
    assert!(moss_connectors::handle(&h, "api", &request).is_err());
    assert!(write(&h).is_none());
    let manifest =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../moss.module.json"))
            .unwrap();
    assert!(!manifest.contains("sendDigestMail"));
}

#[test]
fn the_host_job_address_sends() {
    let h = script(json!([{"id":"i1","status":"active","providerType":"imap"}]));
    let out = moss_connectors::handle(
        &h,
        "job",
        &{
            let mut v = input();
            v["queue"] = json!("connectors.digest-mail");
            v
        }
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({"sent":true})
    );
    assert!(write(&h).is_some());
}

#[test]
fn the_sender_question_says_whether_any_account_can_send() {
    let ask = json!({"queue":"connectors.digest-sender"}).to_string();
    let some = script(json!([{"id":"i1","status":"active","providerType":"imap"}]));
    let out = moss_connectors::handle(&some, "job", &ask).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({"available":true})
    );
    let none = script(json!([{"id":"i1","status":"paused","providerType":"imap"}]));
    let out = moss_connectors::handle(&none, "job", &ask).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({"available":false})
    );
}
