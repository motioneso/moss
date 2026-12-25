//! Reproductions for the state machine audit, part C. Each test fails until its finding is fixed.
mod common;
use common::Fake;
use serde_json::{json, Value};

const CAND: &str = "app.commitment_candidates";
const MSG: &str = "00000000-0000-4000-8000-0000000000f1";
const PROMISE: &str = r#"{"candidates":[{"kind":"promise","title":"Send Sarah the budget","dueLocalDate":"2026-11-14","counterpartyLabel":"Sarah","evidenceExcerpt":"I will send Sarah the budget by Friday","confidence":"high"}]}"#;
const OWED: &str = r#"{"owed":true,"title":"Send Sarah the budget","counterpartyLabel":"Sarah","counterpartyAddress":"sarah@example.test","dueLocalDate":"2026-11-14","confidence":"high","why":["She asked for it by Friday."],"actions":[{"kind":"task","title":"Send budget","dueLocalDate":"2026-11-14"},{"kind":"dismiss"}]}"#;

fn fake() -> Fake {
    let f = Fake::new();
    f.clock.set(1_794_312_000_000); // 2026-11-10T12:00:00Z
    f
}

fn last_since(f: &Fake) -> Value {
    f.calls
        .borrow()
        .iter()
        .rev()
        .find(|(port, _, _, v)| port == "api" && v["name"] == "listCommitmentText")
        .map(|(_, _, _, v)| v["parameters"]["since"].clone())
        .expect("the notes module was asked for text")
}

#[test]
#[ignore = "JS-785: F-18-1 notes read while the model is down are never read again"]
fn notes_read_while_the_model_is_down_are_read_again() {
    let f = fake();
    f.api_says(
        "notes.listCommitmentText",
        json!({"boundaries":[{"text":"I will send Sarah the budget by Friday","occurredAt":"2026-11-09T09:00:00.000Z","sourceRef":"note-1","sourceVersion":3}]}),
    );

    // No model answer is set, so the model call fails.
    let out = f
        .job("commitments-extraction", json!({"source-kind":"notes"}))
        .unwrap();
    assert!(out.contains("commitment-extraction-adapter-error"));
    assert!(f.rows(CAND).is_empty());

    f.clock.set(f.clock.get() + 3_600_000);
    f.model_says(PROMISE);
    f.job("commitments-extraction", json!({"source-kind":"notes"}))
        .unwrap();
    let since = last_since(&f);
    assert!(
        since.is_null() || since.as_str().unwrap() < "2026-11-09T09:00:00.000Z",
        "the next run asks only for notes changed since {since}, so the unread note is skipped"
    );
}

fn thread(f: &Fake, messages: Value) {
    f.api_says(
        "email.replyContext",
        json!({"threadId":"th-1","accountId":"acc","externalId":"e1"}),
    );
    f.api_says(
        "email.emailTriageContext",
        json!({"today":"2026-11-10","ownAddresses":["me@example.test"]}),
    );
    f.api_says("email.listThreadMessages", json!({"messages": messages}));
    f.api_says("people.resolve", json!({"person":null}));
    f.api_says("tasks.listBriefingTasks", json!({"items":[]}));
}

#[test]
#[ignore = "JS-785: F-18-2 a suggestion stays open after the person has replied"]
fn replying_to_the_thread_closes_its_open_suggestion() {
    let f = fake();
    let first = json!({"externalId":"e1","fromIsUser":true,"fromAddress":"me@example.test","subject":"Budget","receivedAt":"2026-11-09T08:00:00.000Z","bodyExcerpt":"Hello"});
    let asked = json!({"externalId":"e2","fromIsUser":false,"fromAddress":"sarah@example.test","subject":"Budget","receivedAt":"2026-11-09T09:00:00.000Z","bodyExcerpt":"Please send it by Friday."});
    thread(&f, json!([first, asked]));
    f.model_says(OWED);
    f.job("commitments-email-judgement", json!({"message-id":MSG}))
        .unwrap();
    assert_eq!(f.rows(CAND)[0]["status"], "pending_review");

    let replied = json!({"externalId":"e3","fromIsUser":true,"fromAddress":"me@example.test","subject":"Re: Budget","receivedAt":"2026-11-10T09:00:00.000Z","bodyExcerpt":"Here it is."});
    thread(&f, json!([first, asked, replied]));
    f.job("commitments-email-judgement", json!({"message-id":MSG}))
        .unwrap();
    assert_eq!(
        f.rows("app.commitment_email_thread_judgements")[0]["outcome"],
        "no_item"
    );
    let row = &f.rows(CAND)[0];
    assert!(
        row["status"] != "pending_review" || row["stale"] == true,
        "the thread owes nothing, but the suggestion is still {}",
        row["status"]
    );
}
