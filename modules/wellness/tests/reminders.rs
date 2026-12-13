mod common;
use common::{Fake, A, B};
use serde_json::{json, Value};

const QUEUE: &str = "wellness-medication-reminder";
const PRIVATE: &str = "PRIVATE-MEDICATION-21b91";

fn medicine(f: &Fake, on: bool) -> String {
    f.set_clock("2026-11-11T17:59:00.000Z");
    let (status, made) = f.route(
        "POST",
        "/wellness/medications",
        &[],
        json!({
            "name":PRIVATE,"notes":PRIVATE,"dosage":PRIVATE,"frequencyType":"once_daily",
            "scheduleTimes":["18:00"],"remindersEnabled":on
        }),
    );
    assert_eq!(status, 201, "{made}");
    made["medication"]["id"].as_str().unwrap().to_owned()
}

fn run(f: &Fake, id: &str) -> moss_module_sdk::Result<String> {
    moss_wellness_module::handle(
        f,
        "job",
        &json!({"queue":QUEUE,"parameters":{"medication-id":id}}).to_string(),
    )
}

#[test]
fn due_slot_posts_one_generic_owner_notification_and_arms_the_next() {
    let f = Fake::new();
    let id = medicine(&f, true);
    f.set_clock("2026-11-11T18:00:00.000Z");
    run(&f, &id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
    let (owner, notice) = f.notifications.borrow()[0].clone();
    assert_eq!(owner, A);
    assert_eq!(notice["text"], "Medication reminder");
    assert_eq!(notice["body"], "It's time for your scheduled medication.");
    assert_eq!(notice["href"], "/wellness");
    assert!(notice["eventKey"].as_str().unwrap().contains(&id));
    assert!(f
        .queued
        .borrow()
        .iter()
        .any(|(q, r)| q == QUEUE && r["availableAt"] == "2026-11-12T18:00:00.000Z"));
    for (port, _, _, params) in f.calls.borrow().iter().filter(|(p, _, _, _)| p != "db") {
        assert!(
            !params.to_string().contains(PRIVATE),
            "private text in {port}"
        );
    }
    for (_, request) in f.queued.borrow().iter() {
        assert_eq!(request["params"], json!({"medication-id":id}));
    }
}

#[test]
fn future_and_repeated_jobs_do_not_send_or_reopen_a_notice() {
    let f = Fake::new();
    let id = medicine(&f, true);
    run(&f, &id).unwrap();
    assert!(f.notifications.borrow().is_empty());
    f.set_clock("2026-11-11T18:00:00.000Z");
    run(&f, &id).unwrap();
    run(&f, &id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
}

#[test]
fn a_two_week_outage_handles_the_saved_slot_once_and_arms_a_future_slot() {
    let f = Fake::new();
    let id = medicine(&f, true);
    // No calls occur during the outage, which exceeds the four-date lookahead.
    f.set_clock("2026-11-25T18:05:00.000Z");
    run(&f, &id).unwrap();
    let notices = f.notifications.borrow();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].0, A);
    let old_slot = chrono::DateTime::parse_from_rfc3339("2026-11-11T18:00:00Z")
        .unwrap()
        .timestamp_millis();
    assert_eq!(
        notices[0].1["eventKey"],
        format!("medication:{id}:{old_slot}")
    );
    drop(notices);
    let tables = f.tables.borrow();
    let state = &tables["app.wellness_medication_reminders"][0]["state"];
    assert_eq!(state["lastSentFor"], "2026-11-11T18:00:00.000Z");
    assert_eq!(state["pending"]["scheduledFor"], "2026-11-26T18:00:00.000Z");
    drop(tables);
    run(&f, &id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
    f.set_clock("2026-11-26T18:00:00.000Z");
    run(&f, &id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 2);
}

#[test]
fn a_long_outage_keeps_a_failed_notice_retryable_and_foreign_jobs_inactive() {
    let f = Fake::new();
    let id = medicine(&f, true);
    f.set_clock("2026-11-25T18:05:00.000Z");
    f.as_actor(B);
    run(&f, &id).unwrap();
    assert!(f.notifications.borrow().is_empty());
    f.as_actor(A);
    f.notify_failure.set(true);
    assert!(run(&f, &id).is_err());
    assert_eq!(
        f.tables.borrow()["app.wellness_medication_reminders"][0]["state"]["lastSentFor"],
        Value::Null
    );
    f.notify_failure.set(false);
    run(&f, &id).unwrap();
    run(&f, &id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
    assert_eq!(f.notifications.borrow()[0].0, A);
}

#[test]
fn disabled_taken_skipped_and_changed_slots_send_nothing() {
    for change in ["off", "inactive", "taken", "skipped", "rescheduled"] {
        let f = Fake::new();
        let id = medicine(&f, true);
        match change {
            "taken" | "skipped" => {
                let (status, _) = f.route(
                    "POST",
                    "/wellness/medications/:id/logs",
                    &[("id", &id)],
                    json!({"status":change,"scheduledFor":"2026-11-11T18:00:00.000Z"}),
                );
                assert_eq!(status, 201);
            }
            _ => {
                let body = match change {
                    "off" => json!({"remindersEnabled":false}),
                    "inactive" => json!({"active":false}),
                    _ => json!({"frequencyType":"once_daily","scheduleTimes":["20:00"]}),
                };
                assert_eq!(
                    f.route("PATCH", "/wellness/medications/:id", &[("id", &id)], body)
                        .0,
                    200
                );
            }
        }
        f.set_clock("2026-11-11T18:00:00.000Z");
        run(&f, &id).unwrap();
        assert!(f.notifications.borrow().is_empty(), "{change}");
    }
}

#[test]
fn opt_in_and_owner_scope_are_required() {
    let f = Fake::new();
    let off = medicine(&f, false);
    f.set_clock("2026-11-11T18:00:00.000Z");
    run(&f, &off).unwrap();
    assert!(f.notifications.borrow().is_empty());
    let on = medicine(&f, true);
    f.as_actor(B);
    f.set_clock("2026-11-11T18:00:00.000Z");
    run(&f, &on).unwrap();
    assert!(f.notifications.borrow().is_empty());
}

#[test]
fn failed_notification_leaves_the_slot_retryable() {
    let f = Fake::new();
    let id = medicine(&f, true);
    f.set_clock("2026-11-11T18:00:00.000Z");
    f.notify_failure.set(true);
    assert!(run(&f, &id).is_err());
    f.notify_failure.set(false);
    run(&f, &id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
}

#[test]
fn an_already_handled_slot_is_not_reposted_even_if_rearmed() {
    let f = Fake::new();
    let id = medicine(&f, true);
    f.set_clock("2026-11-11T18:00:00.000Z");
    run(&f, &id).unwrap();
    {
        let mut tables = f.tables.borrow_mut();
        let record = tables
            .get_mut("app.wellness_medication_reminders")
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == id)
            .unwrap();
        record["state"]["pending"] = json!({"scheduledFor":"2026-11-11T18:00:00.000Z", "key":id});
    }
    run(&f, &id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
}

#[test]
fn daily_maintenance_arms_a_sparse_schedule_and_account_delete_stops_it() {
    let f = Fake::new();
    f.set_clock("2026-11-11T17:59:00.000Z");
    let (status, made) = f.route(
        "POST",
        "/wellness/medications",
        &[],
        json!({
            "name":"Sparse medicine","frequencyType":"specific_weekdays","weekdays":[1],
            "scheduleTimes":["18:00"],"remindersEnabled":true
        }),
    );
    assert_eq!(status, 201, "{made}");
    let id = made["medication"]["id"].as_str().unwrap();
    assert!(f.queued.borrow().is_empty());
    assert_eq!(f.schedules.borrow().len(), 1);
    f.set_clock("2026-11-16T00:00:00.000Z");
    run(&f, id).unwrap();
    assert!(f
        .queued
        .borrow()
        .iter()
        .any(|(_, r)| r["availableAt"] == "2026-11-16T18:00:00.000Z"));
    f.set_clock("2026-11-16T18:00:00.000Z");
    run(&f, id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
    moss_wellness_module::handle(
        &f,
        "api",
        r#"{"name":"deleteWellnessAccountData","parameters":{}}"#,
    )
    .unwrap();
    assert!(f.schedules.borrow().is_empty());
    assert!(f.rows("app.wellness_medication_reminders").is_empty());
    run(&f, id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
}

#[test]
fn export_jobs_still_build_the_requested_export() {
    let f = Fake::new();
    let (status, out) = f.route(
        "POST",
        "/wellness/export",
        &[],
        json!({
            "from":"2026-11-01","to":"2026-11-30","categories":["checkins"]
        }),
    );
    assert_eq!(status, 202);
    f.run_queued();
    let (status, out) = f.route(
        "GET",
        "/wellness/export/:id",
        &[("id", out["jobId"].as_str().unwrap())],
        Value::Null,
    );
    assert_eq!(status, 200);
    assert_eq!(out["status"], "ready");
    assert!(f.notifications.borrow().is_empty());
}

#[test]
fn a_stale_list_row_cannot_reenable_disabled_reminders() {
    let f = Fake::new();
    let id = medicine(&f, true);
    let stale = f
        .rows("app.medications")
        .into_iter()
        .find(|row| row["id"] == id)
        .unwrap();
    let (status, _) = f.route(
        "PATCH",
        "/wellness/medications/:id",
        &[("id", &id)],
        json!({"remindersEnabled":false}),
    );
    assert_eq!(status, 200);
    moss_wellness_module::reminders::reconcile(&f, &stale).unwrap();
    assert!(f.schedules.borrow().is_empty());
}

#[test]
fn adding_an_earlier_dose_rearms_it_and_preserves_the_later_dose() {
    let f = Fake::new();
    f.set_clock("2026-11-11T07:00:00.000Z");
    let (status, made) = f.route("POST", "/wellness/medications", &[], json!({
        "name":"Scheduled medicine","frequencyType":"once_daily","scheduleTimes":["18:00"],"remindersEnabled":true
    }));
    assert_eq!(status, 201);
    let id = made["medication"]["id"].as_str().unwrap();
    let (status, _) = f.route(
        "PATCH",
        "/wellness/medications/:id",
        &[("id", id)],
        json!({
            "frequencyType":"times_per_day","timesPerDay":2,"scheduleTimes":["08:00","18:00"]
        }),
    );
    assert_eq!(status, 200);
    assert_eq!(
        f.queued.borrow().last().unwrap().1["availableAt"],
        "2026-11-11T08:00:00.000Z"
    );
    f.set_clock("2026-11-11T08:05:00.000Z");
    run(&f, id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 1);
    assert_eq!(
        f.queued.borrow().last().unwrap().1["availableAt"],
        "2026-11-11T18:00:00.000Z"
    );
    f.set_clock("2026-11-11T18:00:00.000Z");
    run(&f, id).unwrap();
    run(&f, id).unwrap();
    assert_eq!(f.notifications.borrow().len(), 2);
}
