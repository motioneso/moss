//! A morning run follows the person's saved Calendar choices. A signal set to automatic gets its
//! task and its time block attached, and the run then reserves the day plan by itself.
mod common;
use common::*;
use moss_briefings_module::{
    gather::{CALENDAR, EMAIL, TASKS},
    morning::MorningComposer,
    queue::SCHEDULED,
};
use serde_json::{json, Value};

/// A meeting later today that reads as needing prep.
fn meeting() -> Value {
    json!({"id":"e1","title":"Client demo prep","startsAt":"2026-11-11T14:00:00.000Z","endsAt":"2026-11-11T15:00:00.000Z",
        "attendeeCount":6,"location":"","summary":"","bodyExcerpt":""})
}

fn feed(fake: &Fake, person: &str) {
    fake.answer(
        person,
        "tasks",
        "listBriefingTasks",
        Some(json!({"items": []})),
    );
    fake.answer(
        person,
        "connectors",
        "listCalendarContext",
        Some(json!({"items": [meeting()], "accounts": [], "gaps": []})),
    );
    fake.answer(
        person,
        "connectors",
        "listEmailContext",
        Some(json!({"items": [], "accounts": [], "gaps": []})),
    );
    fake.answer(
        person,
        "tasks",
        "createCalendarTask",
        Some(json!({"task": {"id": "task-1"}})),
    );
    fake.answer(
        person,
        "calendar",
        "reserveAutoPlan",
        Some(json!({"reservation": {"planId":"plan-1","autoBlockIds":["b1"],"suggestBlockIds":[],"operationId":"op-1","batchKey":"key-1","revisionRace":false}})),
    );
}

fn choices(fake: &Fake, person: &str, prep: &str, block: &str) {
    fake.answer(
        person,
        "calendar",
        "getBriefingSettings",
        Some(
            json!({"settings": {"lookaheadDays": 2, "prepTaskMode": prep, "timeBlockMode": block}}),
        ),
    );
}

fn run(fake: &Fake) {
    *fake.ai_reply.borrow_mut() = Some(Ok("Calm day.\n\n## Prepare\nBring the deck.".into()));
    let (status, out) = fake.route("POST", "/definitions", &[], json!({"title":"Morning","cadence":"daily","enabled":true,"selectedToolNames":[TASKS, CALENDAR, EMAIL]}));
    assert_eq!(status, 201, "{out}");
    let id = out["definition"]["id"].as_str().unwrap().to_owned();
    let result = fake.deliver(
        &MorningComposer,
        SCHEDULED,
        json!({"definition-id":id,"run-kind":"scheduled","briefing-type":"morning"}),
    );
    assert!(result.is_ok(), "{result:?}");
}

fn calls(fake: &Fake, module: &str, name: &str) -> Vec<(String, Value)> {
    fake.api_calls
        .borrow()
        .iter()
        .filter(|(_, m, n, _)| m == module && n == name)
        .map(|(p, _, _, v)| (p.clone(), v.clone()))
        .collect()
}

fn base() -> Fake {
    let fake = Fake::new();
    fake.zone(A, "UTC");
    fake.zone(B, "UTC");
    fake
}

#[test]
fn planning_on_and_automatic_choices_reserve_a_plan_with_the_attached_actions() {
    let fake = base();
    feed(&fake, A);
    choices(&fake, A, "auto", "auto");
    run(&fake);
    assert_eq!(calls(&fake, "tasks", "createCalendarTask").len(), 1);
    let made = &calls(&fake, "tasks", "createCalendarTask")[0].1;
    assert!(made["sourceRef"]
        .as_str()
        .unwrap()
        .starts_with("calendar:briefing-item:calendar:prep_needed:"));
    let reserve = calls(&fake, "calendar", "reserveAutoPlan");
    assert_eq!(reserve.len(), 1);
    let signal = reserve[0].1["signals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["type"] == "prep_needed")
        .expect("prep signal")
        .clone();
    assert_eq!(signal["followThrough"]["taskId"], "task-1");
    let intents = signal["followThrough"]["intents"].as_array().unwrap();
    assert_eq!(intents[0]["kind"], "create_task");
    assert_eq!(intents[1]["kind"], "block_time");
    assert_eq!(
        intents[1]["window"],
        json!({"start":"2026-11-11T13:00:00.000Z","end":"2026-11-11T14:00:00.000Z","durationMinutes":60})
    );
    assert_eq!(
        fake.runs.borrow()[0]["source_metadata"]["dayPlanAuto"]["operationId"],
        "op-1"
    );
    assert_eq!(calls(&fake, "calendar", "dispatchDayPlanApply").len(), 1);
}

#[test]
fn planning_off_reserves_no_plan() {
    let fake = base();
    feed(&fake, A);
    choices(&fake, A, "auto", "auto");
    fake.answer(
        A,
        "calendar",
        "getSourceSwitches",
        Some(json!({"briefings": true, "planning": false})),
    );
    run(&fake);
    assert!(calls(&fake, "calendar", "reserveAutoPlan").is_empty());
    assert!(fake.runs.borrow()[0]["source_metadata"]
        .get("dayPlanAuto")
        .is_none());
    assert!(calls(&fake, "calendar", "dispatchDayPlanApply").is_empty());
}

#[test]
fn another_accounts_choices_never_apply() {
    let fake = base();
    feed(&fake, A);
    feed(&fake, B);
    choices(&fake, B, "auto", "auto");
    run(&fake);
    assert!(
        fake.api_calls
            .borrow()
            .iter()
            .all(|(person, ..)| person == A),
        "only the run owner is asked"
    );
    assert!(
        calls(&fake, "tasks", "createCalendarTask").is_empty(),
        "A saved nothing, so no task is made"
    );
    let reserve = calls(&fake, "calendar", "reserveAutoPlan");
    for signal in reserve[0].1["signals"].as_array().unwrap() {
        assert!(signal["followThrough"].is_null(), "{signal}");
    }
}

#[test]
fn a_calendar_that_is_not_installed_or_switched_off_reads_as_the_suggest_only_defaults() {
    let fake = base();
    feed(&fake, A);
    fake.answer(A, "calendar", "getBriefingSettings", None);
    run(&fake);
    assert!(
        calls(&fake, "tasks", "createCalendarTask").is_empty(),
        "defaults only suggest, so no task is made"
    );
    assert_eq!(fake.runs.borrow()[0]["status"], "succeeded");
}

#[test]
fn a_calendar_that_cannot_read_the_saved_choices_fails_the_run() {
    let fake = base();
    feed(&fake, A);
    fake.answer(
        A,
        "calendar",
        "getBriefingSettings",
        Some(json!({"readFailed": true})),
    );
    *fake.ai_reply.borrow_mut() = Some(Ok("Calm day.".into()));
    let (_, out) = fake.route("POST", "/definitions", &[], json!({"title":"Morning","cadence":"daily","enabled":true,"selectedToolNames":[TASKS, CALENDAR, EMAIL]}));
    let id = out["definition"]["id"].as_str().unwrap().to_owned();
    let result = fake.deliver(
        &MorningComposer,
        SCHEDULED,
        json!({"definition-id":id,"run-kind":"scheduled","briefing-type":"morning"}),
    );
    assert!(
        result.as_ref().is_err_and(|e| e
            .message
            .contains("could not read the saved briefing choices")),
        "{result:?}"
    );
    assert!(fake.runs.borrow().is_empty(), "no run may be stored");
    assert!(
        calls(&fake, "calendar", "reserveAutoPlan").is_empty(),
        "no plan is reserved"
    );
}

#[test]
fn a_task_that_cannot_be_made_fails_the_run() {
    let fake = base();
    feed(&fake, A);
    choices(&fake, A, "auto", "suggest");
    fake.answer(A, "tasks", "createCalendarTask", None);
    *fake.ai_reply.borrow_mut() = Some(Ok("Calm day.".into()));
    let (_, out) = fake.route("POST", "/definitions", &[], json!({"title":"Morning","cadence":"daily","enabled":true,"selectedToolNames":[TASKS, CALENDAR, EMAIL]}));
    let id = out["definition"]["id"].as_str().unwrap().to_owned();
    let result = fake.deliver(
        &MorningComposer,
        SCHEDULED,
        json!({"definition-id":id,"run-kind":"scheduled","briefing-type":"morning"}),
    );
    assert!(result.is_err(), "{result:?}");
    assert!(fake.runs.borrow().is_empty(), "no run may be stored");
}
