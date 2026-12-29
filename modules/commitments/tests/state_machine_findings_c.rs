//! Proofs that follow-ups are not missed and answered ones are closed.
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

fn read_notes(f: &Fake) -> Value {
    f.clock.set(f.clock.get() + 3_600_000);
    f.job("commitments-extraction", json!({"source-kind":"notes"}))
        .unwrap();
    f.rows("app.commitment_extraction_state")[0].clone()
}

#[test]
fn only_a_failed_model_call_holds_the_reading_place() {
    let f = fake();
    f.api_says(
        "notes.listCommitmentText",
        json!({"boundaries":[
            {"text":"I will send Sarah the budget by Friday","occurredAt":"2026-11-09T09:00:00.000Z","sourceRef":"note-1","sourceVersion":3},
            {"text":"I will call the bank by Monday","occurredAt":"2026-11-09T10:00:00.000Z","sourceRef":"note-2","sourceVersion":1}
        ]}),
    );

    // The model answers for the first note only.
    f.model_says(PROMISE);
    let first = read_notes(&f);
    assert!(first["last_extracted_at"].is_null());
    assert!(first["last_run_at"].is_string());
    assert_eq!(f.rows(CAND).len(), 1);

    // Both answer. An unreadable answer counts as read, so one bad note cannot block the rest.
    f.model_says(PROMISE);
    f.model_says("not an answer");
    let second = read_notes(&f);
    assert_eq!(second["last_extracted_at"], "2026-11-10T14:00:00.000Z");
    assert_eq!(f.rows(CAND).len(), 1, "a note read twice adds no copy");

    // A later outage keeps the place already reached.
    let third = read_notes(&f);
    assert_eq!(third["last_extracted_at"], second["last_extracted_at"]);
    assert_ne!(third["last_run_at"], second["last_run_at"]);
}

/// Judges a thread whose newest message has this id and author.
fn judge(f: &Fake, newest_id: &str, from_user: bool) {
    let from = if from_user {
        "me@example.test"
    } else {
        "sarah@example.test"
    };
    thread(
        f,
        json!([
            {"externalId":"e1","fromIsUser":true,"fromAddress":"me@example.test","subject":"Budget","receivedAt":"2026-11-09T08:00:00.000Z","bodyExcerpt":"Hello"},
            {"externalId":newest_id,"fromIsUser":from_user,"fromAddress":from,"subject":"Budget","receivedAt":"2026-11-09T09:00:00.000Z","bodyExcerpt":"Please send it by Friday."}
        ]),
    );
    f.job("commitments-email-judgement", json!({"message-id":MSG}))
        .unwrap();
}

fn owed(f: &Fake) {
    f.model_says(OWED);
    judge(f, "e2", false);
    assert_eq!(f.rows(CAND)[0]["status"], "pending_review");
}

#[test]
fn a_thread_that_owes_nothing_more_closes_and_can_open_again() {
    let f = fake();
    owed(&f);
    f.model_says(r#"{"owed":false}"#);
    judge(&f, "e3", false);
    assert_eq!(f.rows(CAND)[0]["status"], "expired");

    f.model_says(OWED);
    judge(&f, "e4", false);
    assert_eq!(f.rows(CAND).len(), 1);
    assert_eq!(f.rows(CAND)[0]["status"], "pending_review");
}

#[test]
fn an_unreadable_answer_leaves_the_suggestion_open() {
    let f = fake();
    owed(&f);
    f.model_says("not an answer");
    judge(&f, "e3", false);
    assert_eq!(f.rows(CAND)[0]["status"], "pending_review");
}

#[test]
fn a_reply_closes_only_a_suggestion_still_open_on_that_thread() {
    for (before, after) in [
        ("snoozed", "expired"),
        ("accepted", "accepted"),
        ("rejected", "rejected"),
        ("explicit_non_action", "explicit_non_action"),
    ] {
        let f = fake();
        owed(&f);
        let other =
            json!({"candidate_signature":"other","thread_ref":"th-2","status":"pending_review"});
        f.seed(CAND, common::A, other);
        {
            let mut tables = f.tables.borrow_mut();
            let row = &mut tables.get_mut(CAND).unwrap()[0];
            row["status"] = json!(before);
            row["snoozed_until"] = json!("2026-11-12T09:00:00.000Z");
        }
        judge(&f, "e3", true);
        let rows = f.rows(CAND);
        assert_eq!(rows[0]["status"], after);
        assert_eq!(rows[0]["snoozed_until"].is_null(), after == "expired");
        assert_eq!(rows[1]["status"], "pending_review");
    }
}
