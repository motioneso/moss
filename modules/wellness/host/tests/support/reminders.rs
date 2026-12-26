use super::{rows_as, World};
use serde_json::{json, Value};

fn job(w: &World, actor: uuid::Uuid, id: &str) -> anyhow::Result<String> {
    w.app.installer.call(
        "wellness",
        w.f.access(actor),
        "job",
        &json!({
            "queue":"wellness-medication-reminder","parameters":{"medication-id":id}
        })
        .to_string(),
    )
}

#[test]
#[ignore = "Only through verify-gate"]
fn reminders_post_once_to_the_owner_and_roll_back_with_the_watermark() {
    let w = World::new();
    let (a, b) = (w.f.a, w.f.b);
    let row = w.f.rt.block_on(w.f.root.query_one(
        "SELECT to_char(now() AT TIME ZONE 'UTC','HH24:MI'), to_char(date_trunc('minute',now()) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\".000Z\"')", &[])).unwrap();
    let (time, due): (String, String) = (row.get(0), row.get(1));
    let made = w.call(
        a,
        "POST",
        "/wellness/medications",
        json!({
            "name":"PRIVATE-REMINDER-MEDICATION","dosage":"PRIVATE-DOSE","notes":"PRIVATE-NOTE",
            "frequencyType":"once_daily","scheduleTimes":[time],"remindersEnabled":true
        }),
    );
    assert_eq!(made["status"], 201, "{made}");
    let id = made["body"]["medication"]["id"].as_str().unwrap();
    let mid: uuid::Uuid = id.parse().unwrap();
    // The route arms tomorrow's slot because this minute has already begun.
    job(&w, a, id).unwrap();
    assert!(rows_as(
        &w.f,
        a,
        "SELECT id FROM app.notifications WHERE module_id='wellness'"
    )
    .is_empty());
    job(&w, b, id).unwrap();
    let visible = w.f.rt.block_on(async {
        let cx = safety_core::db::DataContext::open(&w.f.db, &w.f.access(b))
            .await
            .unwrap();
        cx.db()
            .batch_execute(&format!(
                "SET LOCAL ROLE {}",
                moss_module_host::database::runtime_role("wellness")
            ))
            .await
            .unwrap();
        cx.db()
            .query("SELECT id FROM app.wellness_medication_reminders", &[])
            .await
            .unwrap()
    });
    assert!(visible.is_empty());
    // Advance only this synthetic slot, preserving a real scheduled medication.
    w.f.rt.block_on(w.f.root.execute(
        "UPDATE app.wellness_medication_reminders SET state=jsonb_set(state,'{pending,scheduledFor}',to_jsonb($2::text)) WHERE id=$1",
        &[&mid, &due])).unwrap();
    // A database failure after notify.post must roll back the notification too.
    w.f.rt.block_on(w.f.root.batch_execute(
        "CREATE FUNCTION public.f33_refuse_watermark() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.state->>'lastSentFor' IS NOT NULL THEN RAISE EXCEPTION 'synthetic watermark fault'; END IF; RETURN NEW; END $$;
         CREATE TRIGGER f33_refuse_watermark BEFORE UPDATE ON app.wellness_medication_reminders FOR EACH ROW EXECUTE FUNCTION public.f33_refuse_watermark();"
    )).unwrap();
    let failed = job(&w, a, id);
    w.f.rt.block_on(w.f.root.batch_execute(
        "DROP TRIGGER f33_refuse_watermark ON app.wellness_medication_reminders; DROP FUNCTION public.f33_refuse_watermark();"
    )).unwrap();
    assert!(failed.is_err(), "the injected failure was not reached");
    assert!(rows_as(
        &w.f,
        a,
        "SELECT id FROM app.notifications WHERE module_id='wellness'"
    )
    .is_empty());
    job(&w, a, id).unwrap();
    let notices = rows_as(
        &w.f,
        a,
        "SELECT id,title,body,href FROM app.notifications WHERE module_id='wellness'",
    );
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].get::<_, String>(1), "Medication reminder");
    assert_eq!(
        notices[0].get::<_, String>(2),
        "It's time for your scheduled medication."
    );
    assert_eq!(notices[0].get::<_, String>(3), "/wellness");
    assert!(rows_as(
        &w.f,
        b,
        "SELECT id FROM app.notifications WHERE module_id='wellness'"
    )
    .is_empty());
    let notice_id: uuid::Uuid = notices[0].get(0);
    // Mark it read, then retry: a deduplicated send must not reset its read state.
    w.f.rt
        .block_on(w.f.root.execute(
            "INSERT INTO app.notification_reads(notification_id,user_id) VALUES($1,$2)",
            &[&notice_id, &a],
        ))
        .unwrap();
    job(&w, a, id).unwrap();
    assert_eq!(
        rows_as(
            &w.f,
            a,
            "SELECT id FROM app.notifications WHERE module_id='wellness'"
        )
        .len(),
        1
    );
    assert_eq!(
        rows_as(
            &w.f,
            a,
            "SELECT notification_id FROM app.notification_reads"
        )
        .len(),
        1
    );
    let payloads = w.f.rt.block_on(w.f.root.query(
        "SELECT payload FROM moss_queue.jobs WHERE payload->>'actorUserId'=$1 AND queue LIKE '%.wellness-medication-reminder'", &[&a.to_string()])).unwrap();
    assert!(!payloads.is_empty());
    for row in payloads {
        let payload: Value = row.get(0);
        assert_eq!(payload["params"], json!({"medication-id":id}));
        assert!(!payload.to_string().contains("PRIVATE-"));
    }
    let schedules = || -> i64 {
        w.f.rt.block_on(w.f.root.query_one(
            "SELECT count(*) FROM moss_queue.schedules WHERE payload->>'actorUserId'=$1 AND payload->'params'->>'medication-id'=$2", &[&a.to_string(), &id]
        )).unwrap().get(0)
    };
    assert_eq!(schedules(), 1);
    assert_eq!(
        w.call(
            a,
            "PATCH",
            &format!("/wellness/medications/{id}"),
            json!({"remindersEnabled":false})
        )["status"],
        200
    );
    assert_eq!(
        schedules(),
        0,
        "disabling reminders must remove the real schedule"
    );
    assert_eq!(
        w.call(
            a,
            "PATCH",
            &format!("/wellness/medications/{id}"),
            json!({"remindersEnabled":true})
        )["status"],
        200
    );
    assert_eq!(schedules(), 1);
    w.app
        .installer
        .call(
            "wellness",
            w.f.access(a),
            "api",
            r#"{"name":"deleteWellnessAccountData","parameters":{}}"#,
        )
        .unwrap();
    assert_eq!(
        schedules(),
        0,
        "account deletion must remove the real schedule"
    );
    println!("PASS reminders: future and foreign-owner fires do not post; a fault after notification rolls back; retry posts once to the owner; repeated fire preserves read state; queued parameters hold only the medication id; disabling reminders and account deletion remove the real schedule");
}
