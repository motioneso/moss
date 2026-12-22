//! The suggestion-settings route against the real database with row-level security.
//! Run only through the proactive settings gate.
use access_context::AccessContext;
use moss_module_host::{proactive_settings as settings, quiet_hours_write as quiet};
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::{json, Value};
use uuid::Uuid;

/// Runs a handler as one person and commits only when it succeeded, like a real request.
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
                Ok(outcome) => {
                    opened.commit().await.unwrap();
                    (outcome.status, outcome.body, outcome.reconcile)
                }
                Err(error) => {
                    let (status, body) = error.status_and_body();
                    (status, body, false)
                }
            }
        })
    }};
}

#[test]
#[ignore = "Only through the proactive settings gate"]
fn settings_save_merge_refuse_and_stay_private() {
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
                "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Settings proof')",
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
    let pref = |actor: Uuid, key: &str| -> Option<(Value, i32)> {
        rt.block_on(bootstrap.query_opt(
            "SELECT value_json, revision FROM app.preferences WHERE owner_user_id=$1 AND key=$2",
            &[&actor, &key],
        ))
        .unwrap()
        .map(|r| (r.get(0), r.get(1)))
    };

    // A first read saves the default email choice.
    let (status, body, _) = call!(rt, database, owner, |cx| settings::get(cx));
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["automaticEmailAlerts"], json!(true));
    assert!(pref(owner, "proactive.monitoring.v1").is_some());

    // A save turns a source on, sets quiet hours, and asks for a schedule rebuild.
    let patch = json!({"enabled":true,"sources":{"tasks":{"enabled":true}},
                       "quietHours":{"enabled":true,"startLocalTime":"21:30","endLocalTime":"06:45"}});
    let (status, body, reconcile) = call!(rt, database, owner, |cx| settings::patch(cx, &patch));
    assert_eq!(status, 200, "{body}");
    assert!(reconcile, "a save must ask for the schedule rebuild");
    assert_eq!(body["settings"]["sources"]["tasks"]["enabled"], json!(true));
    assert_eq!(
        body["settings"]["quietHours"]["startLocalTime"],
        json!("21:30")
    );
    let (saved, _) = pref(owner, "proactive.monitoring.v1").unwrap();
    assert_eq!(saved["sources"]["tasks"]["enabled"], json!(true));

    // Refusals use the old messages.
    let refused = |body: Value| call!(rt, database, owner, |cx| settings::patch(cx, &body));
    let (status, body, _) = refused(json!({"bogus":1}));
    assert_eq!(
        (status, body["error"].as_str().unwrap_or_default()),
        (400, "Unknown fields: bogus"),
        "{body}"
    );
    let (status, _, _) = refused(json!([1]));
    assert_eq!(status, 400);
    let (status, body, _) = refused(json!({"dailyCardCap":99}));
    assert_eq!(status, 400, "{body}");

    // A stale revision is refused and leaves the row alone.
    let (_, revision) = pref(owner, "quiet-hours")
        .or_else(|| pref(owner, "proactive.monitoring.v1"))
        .unwrap();
    let key = if pref(owner, "quiet-hours").is_some() {
        "quiet-hours"
    } else {
        "proactive.monitoring.v1"
    };
    let stale = i64::from(revision) - 1;
    let before = pref(owner, key).unwrap();
    let error = rt.block_on(async {
        let opened = DataContext::open(&database, &AccessContext::new(owner, "proof"))
            .await
            .unwrap();
        quiet::upsert_with_revision(&opened, key, &json!({"x":1}), Some(stale)).await
    });
    assert!(error.is_err(), "a stale revision must be refused");
    assert_eq!(pref(owner, key).unwrap(), before);

    // Another account sees only its own settings and cannot write the owner's.
    let (status, body, _) = call!(rt, database, other, |cx| settings::get(cx));
    assert_eq!(status, 200);
    assert_eq!(
        body["settings"]["sources"]["tasks"]["enabled"],
        json!(false),
        "{body}"
    );
    let (status, _, _) = call!(rt, database, other, |cx| settings::patch(
        cx,
        &json!({"dailyCardCap":2})
    ));
    assert_eq!(status, 200);
    let (saved, _) = pref(owner, "proactive.monitoring.v1").unwrap();
    assert_ne!(
        saved["dailyCardCap"],
        json!(2),
        "the other account's save must not reach the owner"
    );

    // A lower-case zone is read as the same zone, and an unknown one is still refused as before.
    let zone = |actor: Uuid, name: &str| {
        rt.block_on(bootstrap.execute(
            "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'locale',$2)
             ON CONFLICT(owner_user_id,key) DO UPDATE SET value_json=$2",
            &[
                &actor,
                &json!({"timezone": name, "region": "en-US", "dateFormat": "24"}),
            ],
        ))
        .unwrap();
    };
    let window = |actor: Uuid| {
        rt.block_on(async {
            let opened = DataContext::open(&database, &AccessContext::new(actor, "proof"))
                .await
                .unwrap();
            let read = quiet::read(&opened).await.unwrap();
            opened.commit().await.unwrap();
            read.authority().owner_zone
        })
    };
    zone(owner, "europe/paris");
    assert_eq!(
        window(owner),
        "europe/paris",
        "a lower-case zone must be known"
    );
    zone(owner, "nowhere/land");
    assert_ne!(window(owner), "nowhere/land");
}
