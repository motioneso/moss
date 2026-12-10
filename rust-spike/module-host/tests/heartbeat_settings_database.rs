//! The check-in settings, status and mute handlers against the real database with row-level security.
//! Run only through the check-in settings gate.
use access_context::AccessContext;
use moss_module_host::heartbeat_settings as hb;
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::{json, Value};
use uuid::Uuid;

macro_rules! call {
    ($rt:expr, $db:expr, $actor:expr, |$cx:ident| $body:expr) => {{
        $rt.block_on(async {
            let opened = DataContext::open(&$db, &AccessContext::new($actor, "proof")).await.unwrap();
            let result = {
                let $cx = &opened;
                $body.await
            };
            match result {
                Ok(reply) => {
                    opened.commit().await.unwrap();
                    (reply.status, reply.body)
                }
                Err(error) => error.status_and_body(),
            }
        })
    }};
}

#[test]
#[ignore = "Only through the check-in settings gate"]
fn settings_save_conflict_off_mutes_and_privacy() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (owner, other) = (Uuid::new_v4(), Uuid::new_v4());
    let bootstrap = rt.block_on(async {
        let (db, conn) =
            tokio_postgres::connect(&std::env::var("JS43_BOOTSTRAP_URL").unwrap(), tokio_postgres::NoTls)
                .await
                .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });
        for id in [owner, other] {
            db.execute(
                "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Check-in proof')",
                &[&id, &format!("{id}@example.test")],
            )
            .await
            .unwrap();
        }
        db
    });
    let database = rt
        .block_on(Database::connect(&std::env::var("JS43_APP_URL").unwrap(), 4, RuntimeRole::App))
        .unwrap();
    let due = |actor: Uuid| -> bool {
        rt.block_on(bootstrap.query_one(
            "SELECT EXISTS (SELECT 1 FROM app.list_heartbeat_due_owners(1000) d WHERE d::text LIKE '%' || $1::text || '%')",
            &[&actor.to_string()],
        ))
        .unwrap()
        .get(0)
    };
    let all = |on: bool, cad: i64, memory: bool, rev: i64| {
        json!({"enabled":on,"cadenceMinutes":cad,
               "sources":{"calendar":true,"tasks":true,"memory":memory,"sports":true,"news":false},
               "expectedRevision":rev})
    };

    // A new account reads the defaults without writing a row.
    let (status, body) = call!(rt, database, owner, |cx| hb::get_settings(cx));
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["revision"], json!(0));
    assert_eq!(body["settings"]["enabled"], json!(true));
    let rows: i64 = rt
        .block_on(bootstrap.query_one("SELECT count(*) FROM app.heartbeat_settings WHERE owner_user_id=$1", &[&owner]))
        .unwrap()
        .get(0);
    assert_eq!(rows, 0, "a read must not write");

    // The first save creates the row, and the owner is then due at once.
    let first = all(true, 30, false, 0);
    let (status, body) = call!(rt, database, owner, |cx| hb::put_settings(cx, &first));
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["revision"], json!(1));
    assert_eq!(body["settings"]["sources"]["memory"], json!(false));
    assert_eq!(body["settings"]["sources"]["news"], json!(false), "hidden flags must round trip");
    assert!(due(owner), "an enabled owner with a saved row is due");

    // It reads back the same.
    let (_, body) = call!(rt, database, owner, |cx| hb::get_settings(cx));
    assert_eq!(body["settings"]["cadenceMinutes"], json!(30));
    assert_eq!(body["settings"]["origin"], json!("saved"));

    // A save based on an old revision is refused with the current settings.
    let stale = all(true, 60, true, 0);
    let (status, body) = call!(rt, database, owner, |cx| hb::put_settings(cx, &stale));
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], json!("Check-in settings were changed somewhere else."));
    assert_eq!(body["settings"]["cadenceMinutes"], json!(30));

    // Bad bodies are refused.
    let bad = all(true, 45, true, 1);
    let (status, _) = call!(rt, database, owner, |cx| hb::put_settings(cx, &bad));
    assert_eq!(status, 400);

    // Switching off clears the due time, so the sweep skips the owner.
    let off = all(false, 30, false, 1);
    let (status, body) = call!(rt, database, owner, |cx| hb::put_settings(cx, &off));
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["revision"], json!(2));
    assert!(!due(owner), "an owner who switched off is never due");
    let (_, body) = call!(rt, database, owner, |cx| hb::get_status(cx));
    assert_eq!(body["status"]["outcome"], json!("off"));
    assert_eq!(body["status"]["nextCheckAt"], Value::Null);

    // Mutes list, delete, and stay private.
    let mute: Uuid = rt
        .block_on(bootstrap.query_one(
            "INSERT INTO app.heartbeat_mutes(id,owner_user_id,scope,topic,label) VALUES(gen_random_uuid(),$1,'topic','dentist','Dentist reminders') RETURNING id",
            &[&owner],
        ))
        .unwrap()
        .get(0);
    let (_, body) = call!(rt, database, owner, |cx| hb::list_mutes(cx));
    assert_eq!(body["mutes"][0]["label"], json!("Dentist reminders"));
    let (_, body) = call!(rt, database, other, |cx| hb::list_mutes(cx));
    assert_eq!(body["mutes"], json!([]), "another account must see no mutes");
    let (status, _) = call!(rt, database, other, |cx| hb::delete_mute(cx, &mute.to_string()));
    assert_eq!(status, 404, "another account cannot unmute");
    let (status, _) = call!(rt, database, owner, |cx| hb::delete_mute(cx, &mute.to_string()));
    assert_eq!(status, 200);
    let (_, body) = call!(rt, database, owner, |cx| hb::list_mutes(cx));
    assert_eq!(body["mutes"], json!([]));
    let (status, _) = call!(rt, database, owner, |cx| hb::create_mute(cx, &json!({"findingId":Uuid::new_v4().to_string()})));
    assert_eq!(status, 404);

    // The other account's settings are its own.
    let (_, body) = call!(rt, database, other, |cx| hb::get_settings(cx));
    assert_eq!(body["settings"]["revision"], json!(0));
    assert_eq!(body["settings"]["enabled"], json!(true));
}
