//! One person cannot change another's assistant or alert settings, and one person's name and
//! instructions never reach another person's chat. Real PostgreSQL; run through
//! `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).

use super::{put_preference, SENSITIVITY_KEY};
use crate::chat_instructions::{self, PERSONA_KEY};
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::{json, Value};
use tokio_postgres::error::SqlState;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} not set"))
}

async fn saved(root: &Client, owner: Uuid, key: &str) -> Option<Value> {
    root.query_opt(
        "SELECT value_json FROM app.preferences WHERE owner_user_id = $1 AND key = $2",
        &[&owner, &key],
    )
    .await
    .unwrap()
    .map(|r| r.get(0))
}

fn chat_text(app: &Database, person: Uuid) -> String {
    let source = chat_instructions::source(
        Default::default(),
        AccessContext::new(person, "assistant-gate"),
        app.clone(),
    );
    source.build(&[]).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn assistant_settings_people_cannot_change_or_read_each_other() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let owner = Uuid::new_v4();
    let other = Uuid::new_v4();
    let admin = Uuid::new_v4();
    for (id, name, is_admin) in [
        (owner, "Owner", false),
        (other, "Other", false),
        (admin, "Admin", true),
    ] {
        root.execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,$3,$4,'active')",
            &[&id, &format!("assistant-{id}@example.test"), &name, &is_admin],
        )
        .await
        .unwrap();
    }
    let app = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();

    // 1. Each person's save lands on their own rows only.
    for (person, name, lines, level) in [
        (owner, "Juniper", "Owner line: call me Captain.", "quiet"),
        (other, "Basil", "Other line: use metric units.", "proactive"),
    ] {
        let cx = DataContext::open(&app, &AccessContext::new(person, "assistant-gate"))
            .await
            .unwrap();
        let persona = json!({ "assistantName": name, "personaText": lines });
        put_preference(&cx, PERSONA_KEY, &persona).await.unwrap();
        put_preference(&cx, SENSITIVITY_KEY, &json!({ "sensitivity": level }))
            .await
            .unwrap();
        cx.commit().await.unwrap();
    }
    let owner_persona = saved(&root, owner, PERSONA_KEY).await.unwrap();
    assert_eq!(owner_persona["assistantName"], "Juniper");
    assert_eq!(
        saved(&root, owner, SENSITIVITY_KEY).await.unwrap()["sensitivity"],
        "quiet"
    );

    // 2. Each person's chat carries their own name and lines, and never the other's.
    let owner_chat = chat_text(&app, owner);
    let other_chat = chat_text(&app, other);
    assert!(owner_chat.starts_with("You are Juniper, Owner's personal assistant."));
    assert!(owner_chat.contains("Owner line: call me Captain."));
    assert!(!owner_chat.contains("Basil") && !owner_chat.contains("Other line"));
    assert!(other_chat.starts_with("You are Basil, Other's personal assistant."));
    assert!(other_chat.contains("Other line: use metric units."));
    assert!(!other_chat.contains("Juniper") && !other_chat.contains("Owner line"));
    let admin_chat = chat_text(&app, admin);
    assert!(admin_chat.starts_with("You are Moss, Admin's personal assistant."));
    assert!(!admin_chat.contains("Owner line") && !admin_chat.contains("Other line"));

    // 3. A member or an administrator aiming SQL at the owner's rows changes nothing.
    let aimed = |actor: Uuid, sql: &'static str| {
        let app = app.clone();
        async move {
            let cx = DataContext::open(&app, &AccessContext::new(actor, "assistant-gate"))
                .await
                .unwrap();
            let changed = cx.db().execute(sql, &[&owner]).await;
            let _ = cx.commit().await;
            // Row security either filters the rows out or refuses the new row; any other
            // error would hide a broken statement, so it fails the test.
            match changed {
                Ok(rows) => rows,
                Err(e) if e.code() == Some(&SqlState::INSUFFICIENT_PRIVILEGE) => 0,
                Err(e) => panic!("aimed write failed for another reason: {e:?}"),
            }
        }
    };
    const RENAME_ASSISTANT: &str = "UPDATE app.preferences
         SET value_json = jsonb_set(value_json, '{assistantName}', '\"Taken\"')
         WHERE owner_user_id = $1 AND key = 'persona.bundle'";
    const RAISE_LEVEL: &str = "UPDATE app.preferences
         SET value_json = '{\"sensitivity\":\"proactive\"}'
         WHERE owner_user_id = $1 AND key = 'notifications:sensitivity'";
    const TURN_ON_AUTO_APPROVE: &str = "INSERT INTO app.preferences(owner_user_id, key, value_json)
         VALUES ($1, 'yolo.enabled', 'true')";
    for actor in [other, admin] {
        assert_eq!(aimed(actor, RENAME_ASSISTANT).await, 0);
        assert_eq!(aimed(actor, RAISE_LEVEL).await, 0);
        assert_eq!(aimed(actor, TURN_ON_AUTO_APPROVE).await, 0);
    }
    assert_eq!(
        saved(&root, owner, PERSONA_KEY).await.unwrap()["assistantName"],
        "Juniper"
    );
    assert_eq!(
        saved(&root, owner, SENSITIVITY_KEY).await.unwrap()["sensitivity"],
        "quiet"
    );
    assert_eq!(saved(&root, owner, "yolo.enabled").await, None);

    // Row security is what stops step 3: without it the same statements land.
    root.batch_execute("ALTER TABLE app.preferences DISABLE ROW LEVEL SECURITY")
        .await
        .unwrap();
    let unguarded = [
        aimed(other, RENAME_ASSISTANT).await,
        aimed(other, RAISE_LEVEL).await,
        aimed(other, TURN_ON_AUTO_APPROVE).await,
    ];
    root.batch_execute(
        "ALTER TABLE app.preferences ENABLE ROW LEVEL SECURITY; ALTER TABLE app.preferences FORCE ROW LEVEL SECURITY",
    )
    .await
    .unwrap();
    assert_eq!(
        unguarded,
        [1, 1, 1],
        "without row security the aimed writes land"
    );

    root.execute(
        "DELETE FROM app.preferences WHERE owner_user_id = ANY($1)",
        &[&vec![owner, other, admin]],
    )
    .await
    .unwrap();
    root.execute(
        "DELETE FROM app.users WHERE id = ANY($1)",
        &[&vec![owner, other, admin]],
    )
    .await
    .unwrap();
}
