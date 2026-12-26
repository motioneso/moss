//! Live read tools: one active Google account, grant check, plain failures, capped bodies.
use moss_connectors::live_tools::{events, message, search};
use moss_module_sdk::{Error, Host, Result};
use serde_json::{json, Value};
use std::cell::RefCell;

struct Script {
    accounts: Value,
    grants: Value,
    live: Value,
    routes: Value,
    calls: RefCell<Vec<(String, Value)>>,
}

impl Host for Script {
    fn call(&self, port: &str, _: &str, resource: &str, p: Value) -> Result<Value> {
        self.calls.borrow_mut().push((resource.to_string(), p));
        Ok(match (port, resource) {
            ("context", _) => json!({"now":"2026-03-02T08:00:00.000Z"}),
            ("kv", "connectors.context-setup") => {
                json!({"accounts":self.accounts,"grants":self.grants})
            }
            ("kv", r) if self.routes[r].is_object() => self.routes[r].clone(),
            ("kv", _) => self.live.clone(),
            _ => return Err(Error::new("unexpected call")),
        })
    }
}

fn host(live: Value) -> Script {
    Script {
        accounts: json!([
            {"id":"old","providerId":"google","status":"revoked"},
            {"id":"g1","providerId":"google","status":"active"},
            {"id":"g2","providerId":"google","status":"active"}]),
        grants: json!({}),
        live,
        routes: json!({}),
        calls: RefCell::default(),
    }
}

#[test]
fn search_uses_the_first_active_google_account_and_clamps_the_limit() {
    let h = host(json!({"messages":[{"id":"m"}],"skipped":1}));
    let out = search(&h, &json!({"limit":500,"query":"  from:ann "})).unwrap();
    assert_eq!(out["data"]["messages"][0]["id"], "m");
    let calls = h.calls.borrow();
    let read = calls
        .iter()
        .find(|c| c.0 == "connectors.live-gmail-list")
        .unwrap();
    assert_eq!(
        read.1,
        json!({"accountId":"g1","limit":20,"query":"from:ann"})
    );
}

#[test]
fn a_switched_off_feature_answers_with_the_refusal_and_reads_nothing() {
    let mut h = host(json!({}));
    h.grants = json!({"g1":{"email":false},"g2":{"email":false}});
    let out = search(&h, &json!({})).unwrap();
    assert_eq!(out["data"]["code"], "CONNECTOR_FEATURE_GRANT_DISABLED");
    assert!(h
        .calls
        .borrow()
        .iter()
        .all(|c| !c.0.starts_with("connectors.live-")));
}

#[test]
fn calendar_only_google_scope_refuses_live_gmail_search_even_without_saved_grants() {
    let mut h = host(
        json!({"events":[{"externalId":"e1","event":{"title":"Standup","startsAt":"2026-03-02T10:00:00Z","endsAt":"2026-03-02T10:30:00Z","externalMetadata":{}}}]}),
    );
    h.accounts = json!([{
        "id": "g1",
        "providerId": "google",
        "status": "active",
        "scopes": ["https://www.googleapis.com/auth/calendar"],
    }]);
    let mail = search(&h, &json!({})).unwrap();
    assert_eq!(mail["data"]["code"], "CONNECTOR_FEATURE_GRANT_DISABLED");
    assert!(h
        .calls
        .borrow()
        .iter()
        .all(|c| c.0 != "connectors.live-gmail-list"));
    let cal = events(&h, &json!({})).unwrap();
    assert_eq!(cal["data"]["events"][0]["title"], "Standup");
}

#[test]
fn no_active_account_or_a_sign_in_failure_gives_a_plain_reason_not_an_error() {
    let mut h = host(json!({"result":"auth_failed"}));
    let out = message(&h, &json!({"id":"m"})).unwrap();
    assert!(out["data"]["error"].as_str().unwrap().contains("revoked"));
    h.accounts = json!([]);
    let out = search(&h, &json!({})).unwrap();
    let said = out["data"]["error"].as_str().unwrap();
    assert!(
        said.contains("isn't connected") && said.contains("Connect Google"),
        "{said}"
    );
}

fn imap_host() -> Script {
    let mut h = host(json!({}));
    h.accounts = json!([
        {"id":"old","providerId":"google","providerType":"google","status":"revoked"},
        {"id":"mail","providerId":"imap-gmail","providerType":"imap","status":"active"}]);
    h.routes = json!({
        "connectors.imap-list": {"uidValidity":7,"truncated":false,
            "keys":[{"uid":1,"size":9},{"uid":2,"size":9},{"uid":3,"size":9}]},
        "connectors.imap-fetch": {"failed":[],"messages":[
            {"uid":1,"sender":"Ann <ann@example.test>","recipients":["me@example.test"],
             "subject":"Lunch","receivedAt":"2026-03-01T10:00:00Z","snippet":"noon?"},
            {"uid":2,"sender":"Bob <bob@example.test>","recipients":["me@example.test"],
             "subject":"Invoice","receivedAt":"2026-03-02T10:00:00Z","snippet":"due friday"},
            {"uid":3,"sender":"Ann <ann@example.test>","recipients":["me@example.test"],
             "subject":"Re: Lunch","receivedAt":"2026-03-02T11:00:00Z","snippet":"ok"}]},
    });
    h
}

#[test]
fn a_revoked_google_connection_does_not_block_the_app_password_connection() {
    let h = imap_host();
    let out = search(&h, &json!({"query":"from:ann"})).unwrap();
    let ids: Vec<&str> = out["data"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["imap:mail:7:3", "imap:mail:7:1"], "{out}");
    assert!(h
        .calls
        .borrow()
        .iter()
        .all(|c| c.0 != "connectors.live-gmail-list"));
}

#[test]
fn the_app_password_connection_is_tried_before_an_active_google_one() {
    let mut h = imap_host();
    h.accounts = json!([
        {"id":"g1","providerId":"google","providerType":"google","status":"active"},
        {"id":"mail","providerId":"imap-gmail","providerType":"imap","status":"active"}]);
    let out = search(&h, &json!({})).unwrap();
    assert_eq!(out["data"]["messages"].as_array().unwrap().len(), 3);
    assert!(h
        .calls
        .borrow()
        .iter()
        .all(|c| c.0 != "connectors.live-gmail-list"));
}

#[test]
fn a_rejected_app_password_falls_back_to_a_working_google_connection() {
    let mut h = imap_host();
    h.accounts = json!([
        {"id":"g1","providerId":"google","providerType":"google","status":"active"},
        {"id":"mail","providerId":"imap-gmail","providerType":"imap","status":"active"}]);
    h.routes["connectors.imap-list"] = json!({"result":"auth_failed"});
    h.live = json!({"messages":[{"id":"gm"}],"skipped":0});
    let out = search(&h, &json!({})).unwrap();
    assert_eq!(out["data"]["messages"][0]["id"], "gm");
}

#[test]
fn only_a_rejected_app_password_says_to_connect_it_again() {
    let mut h = imap_host();
    h.routes["connectors.imap-list"] = json!({"result":"auth_failed"});
    let out = search(&h, &json!({})).unwrap();
    assert!(out["data"]["error"]
        .as_str()
        .unwrap()
        .contains("app password"));
}

#[test]
fn only_a_revoked_google_connection_says_to_reconnect_or_remove_it() {
    let mut h = imap_host();
    h.accounts =
        json!([{"id":"old","providerId":"google","providerType":"google","status":"revoked"}]);
    let out = search(&h, &json!({})).unwrap();
    let said = out["data"]["error"].as_str().unwrap();
    assert!(
        said.contains("revoked") && said.contains("remove"),
        "{said}"
    );
    assert!(said.contains("Connect Google"), "{said}");
}

#[test]
fn an_errored_connection_is_not_called_revoked_or_rejected() {
    let mut h = imap_host();
    h.accounts =
        json!([{"id":"old","providerId":"google","providerType":"google","status":"error"}]);
    let said = search(&h, &json!({})).unwrap()["data"]["error"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        said.contains("problem") && !said.contains("revoked"),
        "{said}"
    );
    h.accounts =
        json!([{"id":"mail","providerId":"imap-gmail","providerType":"imap","status":"error"}]);
    let said = search(&h, &json!({})).unwrap()["data"]["error"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        said.contains("problem") && !said.contains("rejected"),
        "{said}"
    );
}

#[test]
fn an_app_password_search_says_how_far_back_it_looked() {
    let mut h = imap_host();
    let keys: Vec<Value> = (1..=60).map(|u| json!({"uid":u,"size":9})).collect();
    h.routes["connectors.imap-list"] = json!({"uidValidity":7,"truncated":false,"keys":keys});
    let out = search(&h, &json!({})).unwrap();
    let note = out["data"]["note"].as_str().unwrap_or("");
    assert!(
        note.contains("newest 40") && note.contains("30 days"),
        "{out}"
    );
    let short = search(&imap_host(), &json!({})).unwrap();
    assert!(
        short["data"]["note"]
            .as_str()
            .unwrap_or("")
            .contains("30 days"),
        "{short}"
    );
}

#[test]
fn an_errored_google_connection_is_not_called_revoked_for_the_calendar() {
    let mut h = host(json!({}));
    h.accounts =
        json!([{"id":"old","providerId":"google","providerType":"google","status":"error"}]);
    let out = events(&h, &json!({})).unwrap();
    let said = out["data"]["error"].as_str().unwrap();
    assert!(
        said.contains("problem") && !said.contains("revoked"),
        "{said}"
    );
}

#[test]
fn an_app_password_message_is_read_by_its_search_id() {
    let h = imap_host();
    let out = message(&h, &json!({"id":"imap:mail:7:2"})).unwrap();
    let call = h
        .calls
        .borrow()
        .iter()
        .find(|c| c.0 == "connectors.imap-fetch")
        .cloned()
        .unwrap();
    assert_eq!(
        call.1,
        json!({"accountId":"mail","uids":[2],"uidValidity":7,"includeBody":true})
    );
    assert!(out["data"]["message"]["subject"].is_string(), "{out}");
    let other = message(&h, &json!({"id":"imap:stranger:7:2"})).unwrap();
    assert!(other["data"]["error"].is_string());
}

#[test]
fn the_calendar_says_why_without_a_google_connection() {
    let mut h = host(json!({}));
    h.accounts =
        json!([{"id":"old","providerId":"google","providerType":"google","status":"revoked"}]);
    let out = events(&h, &json!({})).unwrap();
    assert!(out["data"]["error"].as_str().unwrap().contains("revoked"));
}

#[test]
fn a_failed_read_gives_a_plain_message_without_the_reason() {
    let h = host(json!({"result":"failed","error":{"status":500,"reason":"SECRET-REASON"}}));
    let out = search(&h, &json!({})).unwrap();
    assert!(out["data"]["error"].is_string(), "{out}");
    assert!(!out.to_string().contains("SECRET"));
}

#[test]
fn a_message_needs_an_id_and_its_body_is_capped() {
    let h = host(json!({"message":{"id":"m","bodyText":"x".repeat(20000)}}));
    assert_eq!(message(&h, &json!({})).unwrap_err().status, 400);
    let out = message(&h, &json!({"id":"m"})).unwrap();
    assert_eq!(
        out["data"]["message"]["bodyText"].as_str().unwrap().len(),
        12000
    );
}

#[test]
fn events_default_to_a_fourteen_day_window_and_keep_the_old_fields() {
    let live = json!({"events":[{"externalId":"e1","event":{"title":"Lunch","startsAt":"a","endsAt":"b",
        "location":null,"externalMetadata":{"htmlLink":"L","status":"confirmed","attendeeCount":3}}}]});
    let h = host(live);
    let out = events(&h, &json!({})).unwrap();
    assert_eq!(
        out["data"]["events"][0],
        json!({"id":"e1","title":"Lunch","startsAt":"a","endsAt":"b",
        "location":null,"htmlLink":"L","status":"confirmed","attendeeCount":3})
    );
    let calls = h.calls.borrow();
    let read = calls
        .iter()
        .find(|c| c.0 == "connectors.live-calendar")
        .unwrap();
    assert_eq!(read.1["timeMin"], "2026-03-02T08:00:00.000Z");
    assert_eq!(read.1["timeMax"], "2026-03-16T08:00:00.000Z");
}

#[test]
fn an_unreadable_app_password_message_reads_as_nothing() {
    let mut h = imap_host();
    h.routes["connectors.imap-fetch"] =
        json!({"failed":[],"messages":[{"uid":2,"unreadable":true}]});
    let out = message(&h, &json!({"id":"imap:mail:7:2"})).unwrap();
    assert_eq!(out["data"]["message"], Value::Null);
}

#[test]
fn a_google_connection_without_mail_scope_is_not_asked_for_mail() {
    let mut h = imap_host();
    h.accounts = json!([{"id":"cal","providerId":"google","providerType":"google","status":"active",
        "scopes":["https://www.googleapis.com/auth/calendar"]}]);
    let out = search(&h, &json!({})).unwrap();
    assert!(out["data"]["error"].is_string(), "{out}");
    assert!(h
        .calls
        .borrow()
        .iter()
        .all(|c| c.0 != "connectors.live-gmail-list"));
}

#[test]
fn a_calendar_only_google_connection_does_not_hide_a_working_app_password_one() {
    let mut h = imap_host();
    h.accounts = json!([
        {"id":"cal","providerId":"google","providerType":"google","status":"active",
         "scopes":["https://www.googleapis.com/auth/calendar"]},
        {"id":"mail","providerId":"imap-gmail","providerType":"imap","status":"active"}]);
    let out = search(&h, &json!({})).unwrap();
    assert_eq!(
        out["data"]["messages"].as_array().unwrap().len(),
        3,
        "{out}"
    );
}

#[test]
fn a_calendar_failure_does_not_talk_about_mail() {
    let h = host(json!({"result":"failed"}));
    let out = events(&h, &json!({})).unwrap();
    let said = out["data"]["error"].as_str().unwrap();
    assert!(
        said.contains("Calendar") && !said.contains("mail"),
        "{said}"
    );
}
