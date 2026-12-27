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
            let opened = DataContext::open(&$db, &AccessContext::new($actor, "proof"))
                .await
                .unwrap();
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
        let (db, conn) = tokio_postgres::connect(
            &std::env::var("JS43_BOOTSTRAP_URL").unwrap(),
            tokio_postgres::NoTls,
        )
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
        .block_on(Database::connect(
            &std::env::var("JS43_APP_URL").unwrap(),
            4,
            RuntimeRole::App,
        ))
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
        .block_on(bootstrap.query_one(
            "SELECT count(*) FROM app.heartbeat_settings WHERE owner_user_id=$1",
            &[&owner],
        ))
        .unwrap()
        .get(0);
    assert_eq!(rows, 0, "a read must not write");

    // The first save creates the row, and the owner is then due at once.
    let first = all(true, 30, false, 0);
    let (status, body) = call!(rt, database, owner, |cx| hb::put_settings(cx, &first));
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["revision"], json!(1));
    assert_eq!(body["settings"]["sources"]["memory"], json!(false));
    assert_eq!(
        body["settings"]["sources"]["news"],
        json!(false),
        "hidden flags must round trip"
    );
    assert!(due(owner), "an enabled owner with a saved row is due");

    // It reads back the same.
    let (_, body) = call!(rt, database, owner, |cx| hb::get_settings(cx));
    assert_eq!(body["settings"]["cadenceMinutes"], json!(30));
    assert_eq!(body["settings"]["origin"], json!("saved"));

    // A save based on an old revision is refused with the current settings.
    let stale = all(true, 60, true, 0);
    let (status, body) = call!(rt, database, owner, |cx| hb::put_settings(cx, &stale));
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        body["error"],
        json!("Check-in settings were changed somewhere else.")
    );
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
    assert_eq!(
        body["mutes"],
        json!([]),
        "another account must see no mutes"
    );
    let (status, _) = call!(rt, database, other, |cx| hb::delete_mute(
        cx,
        &mute.to_string()
    ));
    assert_eq!(status, 404, "another account cannot unmute");
    let (status, _) = call!(rt, database, owner, |cx| hb::delete_mute(
        cx,
        &mute.to_string()
    ));
    assert_eq!(status, 200);
    let (_, body) = call!(rt, database, owner, |cx| hb::list_mutes(cx));
    assert_eq!(body["mutes"], json!([]));
    let (status, _) = call!(rt, database, owner, |cx| hb::create_mute(
        cx,
        &json!({"findingId":Uuid::new_v4().to_string()})
    ));
    assert_eq!(status, 404);

    // The other account's settings are its own.
    let (_, body) = call!(rt, database, other, |cx| hb::get_settings(cx));
    assert_eq!(body["settings"]["revision"], json!(0));
    assert_eq!(body["settings"]["enabled"], json!(true));
}

/// Seeds one check-in message with the given item titles. Returns the finding ids in order.
async fn seed_check_in(db: &tokio_postgres::Client, owner: Uuid, titles: &[&str]) -> Vec<Uuid> {
    let thread = Uuid::new_v4();
    db.execute(
        "INSERT INTO app.chat_threads(id,owner_user_id,title) VALUES($1,$2,'Check-in')",
        &[&thread, &owner],
    )
    .await
    .unwrap();
    let occurrence = Uuid::new_v4();
    let mut ids = Vec::new();
    let mut items = Vec::new();
    for (n, title) in titles.iter().enumerate() {
        let id = Uuid::new_v4();
        db.execute(
            "INSERT INTO app.heartbeat_findings(id,owner_user_id,source,entity_key,episode_key,state,occurrence_id,updated_at)
             VALUES($1,$2,'tasks',$3,'e1','published',$4,now())",
            &[&id, &owner, &format!("task-{n}-{id}"), &occurrence],
        )
        .await
        .unwrap();
        items.push(json!({"source":"tasks","title":title,"note":"due","at":null,"findingId":id.to_string()}));
        ids.push(id);
    }
    let origin = json!({"kind":"heartbeat","version":1,"occurrenceId":occurrence.to_string(),"intro":"Hi","items":items});
    db.execute(
        "INSERT INTO app.chat_messages(id,thread_id,owner_user_id,role,status,body,model_metadata)
         VALUES($1,$2,$3,'assistant','stored','Check-in',$4)",
        &[
            &Uuid::new_v4(),
            &thread,
            &owner,
            &json!({ "origin": origin }),
        ],
    )
    .await
    .unwrap();
    ids
}

#[test]
#[ignore = "Only through the check-in settings gate"]
fn chat_mute_resolves_topics_choices_and_stays_private() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (owner, other) = (Uuid::new_v4(), Uuid::new_v4());
    let bootstrap = rt.block_on(async {
        let (db, conn) = tokio_postgres::connect(
            &std::env::var("JS43_BOOTSTRAP_URL").unwrap(),
            tokio_postgres::NoTls,
        )
        .await
        .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });
        for id in [owner, other] {
            db.execute(
                "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Chat mute proof')",
                &[&id, &format!("{id}@example.test")],
            )
            .await
            .unwrap();
        }
        db
    });
    let database = rt
        .block_on(Database::connect(
            &std::env::var("JS43_APP_URL").unwrap(),
            4,
            RuntimeRole::App,
        ))
        .unwrap();
    let resolve = |actor: Uuid, finding: Option<&str>, phrase: Option<&str>| -> Value {
        let (status, body) = call!(rt, database, actor, |cx| async {
            hb::resolve_mute(cx, finding, phrase)
                .await
                .map(|value| hb::Reply {
                    status: 200,
                    body: value,
                })
        });
        assert_eq!(status, 200, "{body}");
        body
    };

    let mine = rt.block_on(seed_check_in(
        &bootstrap,
        owner,
        &[
            "Pay the dentist invoice",
            "Call the dentist",
            "Water the plants",
        ],
    ));
    let theirs = rt.block_on(seed_check_in(
        &bootstrap,
        other,
        &["Renew passport", "Book the dentist"],
    ));

    // One matching title saves a topic mute with the capitalised phrase as its label.
    let body = resolve(owner, None, Some("plants"));
    assert_eq!(body["status"], json!("muted"), "{body}");
    assert_eq!(body["mute"]["scope"], json!("topic"));
    assert_eq!(body["mute"]["label"], json!("Plants"));
    let again = resolve(owner, None, Some("plants"));
    assert_eq!(
        again["mute"]["id"], body["mute"]["id"],
        "asking twice returns the same mute"
    );

    // Two different titles share a word, so nothing is saved and the owner gets choices.
    let body = resolve(owner, None, Some("dentist"));
    assert_eq!(body["status"], json!("choose"), "{body}");
    let labels: Vec<&str> = body["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels.len(), 2);
    assert!(labels.contains(&"Call the dentist") && labels.contains(&"Pay the dentist invoice"));
    assert!(
        !labels.contains(&"Book the dentist"),
        "another account's item must not be offered"
    );
    let saved: i64 = rt
        .block_on(bootstrap.query_one(
            "SELECT count(*) FROM app.heartbeat_mutes WHERE owner_user_id=$1",
            &[&owner],
        ))
        .unwrap()
        .get(0);
    assert_eq!(saved, 1, "a choice saves nothing");

    // Picking a choice by its finding id mutes that one item.
    let picked = resolve(owner, Some(&mine[1].to_string()), None);
    assert_eq!(picked["status"], json!("muted"), "{picked}");
    assert_eq!(picked["mute"]["scope"], json!("item"));
    assert_eq!(picked["mute"]["label"], json!("Call the dentist"));

    // A short phrase and an unknown finding id find nothing.
    assert_eq!(
        resolve(owner, None, Some("ab"))["status"],
        json!("not_found")
    );
    assert_eq!(
        resolve(owner, Some(&Uuid::new_v4().to_string()), None)["status"],
        json!("not_found")
    );

    // Another account's finding id is invisible, and its phrases never match its titles.
    assert_eq!(
        resolve(owner, Some(&theirs[0].to_string()), None)["status"],
        json!("not_found")
    );
    let body = resolve(owner, None, Some("passport"));
    assert_eq!(
        body["status"],
        json!("muted"),
        "no match among the owner's own titles: {body}"
    );
    let other_mutes: i64 = rt
        .block_on(bootstrap.query_one(
            "SELECT count(*) FROM app.heartbeat_mutes WHERE owner_user_id=$1",
            &[&other],
        ))
        .unwrap()
        .get(0);
    assert_eq!(
        other_mutes, 0,
        "the owner's requests never write to another account"
    );

    // The other account sees only its own titles and its own mutes.
    let body = resolve(other, None, Some("dentist"));
    assert_eq!(
        body["status"],
        json!("muted"),
        "one dentist title for this account: {body}"
    );
    let (_, listed) = call!(rt, database, other, |cx| hb::list_mutes(cx));
    assert_eq!(listed["mutes"].as_array().unwrap().len(), 1);
    assert_eq!(listed["mutes"][0]["label"], json!("Dentist"));
}
