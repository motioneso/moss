//! Activity shows each person only their own model calls, and the server log is for
//! administrators only and names who did what without private content. Real PostgreSQL; run
//! through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).

use super::{note_version, read_activity, read_server_log};
use safety_core::access::AccessContext;
use safety_core::db::{Database, RuntimeRole};
use safety_core::server_log::{self, Target};
use serde_json::{json, Value};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} not set"))
}

async fn add_call(root: &Client, owner: Option<Uuid>, kind: &str, action: &str, model: &str) {
    root.execute(
        "INSERT INTO app.moss_model_activity_log \
           (owner_user_id, kind, action, outcome, model_name, result, duration_ms) \
         VALUES ($1, $2, $3, 'ok', $4, 'private words never shown', 1200)",
        &[&owner, &kind, &action, &model],
    )
    .await
    .unwrap();
}

/// The model names of the activity lines one person sees.
async fn models(app: &Database, person: Uuid, show: &str) -> Vec<String> {
    let read = read_activity(
        app,
        &AccessContext::new(person, "activity-gate"),
        Some(show),
    )
    .await
    .unwrap_or_else(|_| panic!("activity read failed for {show}"));
    read["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["model"].as_str().unwrap().to_owned())
        .collect()
}

fn texts(log: &Value) -> Vec<String> {
    log["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["text"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn activity_is_own_only_and_the_server_log_is_admin_only() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, conn) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let member = Uuid::new_v4();
    let other = Uuid::new_v4();
    let admin = Uuid::new_v4();
    for (id, name, is_admin) in [
        (member, "Marta", false),
        (other, "Otto", false),
        (admin, "Ada", true),
    ] {
        root.execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,$3,$4,'active')",
            &[&id, &format!("activity-{id}@example.test"), &name, &is_admin],
        )
        .await
        .unwrap();
    }
    add_call(&root, Some(member), "chat", "chat.answer", "member-chat").await;
    add_call(
        &root,
        Some(member),
        "structured",
        "structured.summarization",
        "member-job",
    )
    .await;
    add_call(&root, Some(other), "chat", "chat.answer", "other-chat").await;
    add_call(&root, Some(admin), "chat", "chat.answer", "admin-chat").await;
    add_call(&root, None, "embedding", "embed document", "ownerless-job").await;
    let app = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();

    // 1. A member sees only their own calls, and the filter splits chat from jobs.
    let mut seen = models(&app, member, "all").await;
    seen.sort();
    assert_eq!(seen, ["member-chat", "member-job"]);
    assert_eq!(models(&app, member, "chat").await, ["member-chat"]);
    assert_eq!(models(&app, member, "jobs").await, ["member-job"]);

    // 2. An administrator sees only their own calls too, not other people's or ownerless ones.
    assert_eq!(models(&app, admin, "all").await, ["admin-chat"]);
    assert!(models(&app, admin, "jobs").await.is_empty());

    // 3. The activity reply never carries the stored result text.
    let reply = read_activity(&app, &AccessContext::new(member, "activity-gate"), None)
        .await
        .unwrap();
    assert!(!reply.to_string().contains("private words"));

    // 4. The hooks write events under the acting person; the log names them.
    let as_member = AccessContext::new(member, "activity-gate");
    let as_admin = AccessContext::new(admin, "activity-gate");
    server_log::note(
        &app,
        &as_member,
        server_log::SIGN_IN,
        Target::User(member),
        json!({}),
    )
    .await;
    server_log::note(
        &app,
        &as_admin,
        server_log::MODULE_INSTALL,
        Target::Module("finance"),
        json!({ "name": "Finance", "version": "1.2.0" }),
    )
    .await;
    server_log::note(
        &app,
        &as_admin,
        server_log::SHARING,
        Target::Setting("sharing"),
        json!({ "on": true }),
    )
    .await;
    root.execute(
        "INSERT INTO app.admin_audit_events(id, actor_user_id, action, target_type, target_id, metadata) \
         VALUES ($1, $2, 'user.promote', 'user', $3, '{}'::jsonb)",
        &[&Uuid::new_v4(), &admin, &other.to_string()],
    )
    .await
    .unwrap();

    // 5. A server update is noted once, when the recorded version changes.
    let folder = std::env::temp_dir().join(format!("activity-gate-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    note_version(&app, Some(&folder), "0.9.3").await;
    note_version(&app, Some(&folder), "0.9.3").await;
    note_version(&app, Some(&folder), "0.9.4").await;
    std::fs::remove_dir_all(&folder).unwrap();

    let log = read_server_log(&app, &as_admin).await.unwrap();
    let lines = texts(&log);
    for expected in [
        "Marta signed in",
        "Ada installed Finance 1.2.0",
        "Ada turned on access from other devices",
        "Ada made Otto an administrator",
        "Moss updated to 0.9.4",
    ] {
        assert!(
            lines.iter().any(|line| line == expected),
            "missing {expected:?} in {lines:?}"
        );
    }
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.starts_with("Moss updated"))
            .count(),
        1
    );
    assert!(!log.to_string().contains("@example.test"));

    // 6. A member is refused the server log.
    let refused = read_server_log(&app, &as_member).await;
    let (status, _) = refused
        .expect_err("a member read the server log")
        .status_and_body();
    assert_eq!(status, 403);
}
