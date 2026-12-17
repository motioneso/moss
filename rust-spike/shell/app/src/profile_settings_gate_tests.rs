//! One person cannot change another's profile, preferences or sessions, administrators
//! included. Real PostgreSQL; run through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).

use super::rename_self;
use chrono::{Duration, Utc};
use safety_core::access::AccessContext;
use safety_core::auth::{end_session, end_sessions_except};
use safety_core::db::{DataContext, Database, RuntimeRole};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} not set"))
}

async fn name_of(root: &Client, id: Uuid) -> String {
    root.query_one("SELECT name FROM app.users WHERE id = $1", &[&id])
        .await
        .unwrap()
        .get(0)
}

async fn add_session(root: &Client, user: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    let now = Utc::now();
    root.execute(
        "INSERT INTO app.better_auth_sessions (id, token, expires_at, created_at, updated_at, user_id)
         VALUES ($1, $2, $3, $4, $4, $5)",
        &[&id, &format!("gate-{id}"), &(now + Duration::days(1)), &now, &user],
    )
    .await
    .unwrap();
    id
}

async fn session_exists(root: &Client, id: Uuid) -> bool {
    root.query_one(
        "SELECT count(*) FROM app.better_auth_sessions WHERE id = $1",
        &[&id],
    )
    .await
    .unwrap()
    .get::<_, i64>(0)
        == 1
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn profile_settings_people_cannot_change_each_other() {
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
        (owner, "Owner Before", false),
        (other, "Other Before", false),
        (admin, "Admin Before", true),
    ] {
        root.execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,$3,$4,'active')",
            &[&id, &format!("profile-{id}@example.test"), &name, &is_admin],
        )
        .await
        .unwrap();
    }
    root.execute(
        "INSERT INTO app.preferences(owner_user_id, key, value_json) VALUES ($1, 'themes.active', '\"sage\"')",
        &[&owner],
    )
    .await
    .unwrap();
    let app = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let auth = Database::connect(&env("JS48_AUTH_URL"), 2, RuntimeRole::Auth)
        .await
        .unwrap();

    // 1. A member's rename changes their own row only.
    {
        let cx = DataContext::open(&app, &AccessContext::new(other, "profile-gate"))
            .await
            .unwrap();
        assert_eq!(rename_self(&cx, "Other After").await.unwrap(), 1);
        cx.commit().await.unwrap();
    }
    assert_eq!(name_of(&root, other).await, "Other After");
    assert_eq!(name_of(&root, owner).await, "Owner Before");

    // 2. An administrator's rename changes their own row only; the admin update policy would
    //    otherwise let it reach every account.
    {
        let cx = DataContext::open(&app, &AccessContext::new(admin, "profile-gate"))
            .await
            .unwrap();
        assert_eq!(rename_self(&cx, "Admin After").await.unwrap(), 1);
        cx.commit().await.unwrap();
    }
    assert_eq!(name_of(&root, admin).await, "Admin After");
    assert_eq!(name_of(&root, owner).await, "Owner Before");
    assert_eq!(name_of(&root, other).await, "Other After");

    // 3. A member aiming SQL at someone else's name or preferences changes nothing.
    let aimed = |sql: &'static str| {
        let app = app.clone();
        async move {
            let cx = DataContext::open(&app, &AccessContext::new(other, "profile-gate"))
                .await
                .unwrap();
            let changed = cx.db().execute(sql, &[&owner]).await;
            let _ = cx.commit().await;
            changed.unwrap_or(0)
        }
    };
    const RENAME_OWNER: &str = "UPDATE app.users SET name = 'Taken' WHERE id = $1";
    const THEME_OWNER: &str =
        "UPDATE app.preferences SET value_json = '\"dusk\"' WHERE owner_user_id = $1";
    const INSERT_OWNER: &str = "INSERT INTO app.preferences(owner_user_id, key, value_json)
         VALUES ($1, 'themes.color-mode', '\"dark\"')";
    assert_eq!(aimed(RENAME_OWNER).await, 0);
    assert_eq!(aimed(THEME_OWNER).await, 0);
    assert_eq!(aimed(INSERT_OWNER).await, 0);
    assert_eq!(name_of(&root, owner).await, "Owner Before");
    let theme: serde_json::Value = root
        .query_one(
            "SELECT value_json FROM app.preferences WHERE owner_user_id = $1 AND key = 'themes.active'",
            &[&owner],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(theme, "sage");
    let modes: i64 = root
        .query_one(
            "SELECT count(*) FROM app.preferences WHERE owner_user_id = $1 AND key = 'themes.color-mode'",
            &[&owner],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(modes, 0);

    // Row security is what stops step 3: without it the same statement renames the owner.
    root.batch_execute("ALTER TABLE app.users DISABLE ROW LEVEL SECURITY")
        .await
        .unwrap();
    let unguarded = aimed(RENAME_OWNER).await;
    root.batch_execute(
        "ALTER TABLE app.users ENABLE ROW LEVEL SECURITY; ALTER TABLE app.users FORCE ROW LEVEL SECURITY",
    )
    .await
    .unwrap();
    assert_eq!(unguarded, 1, "without row security the aimed rename lands");
    root.execute(
        "UPDATE app.users SET name = 'Owner Before' WHERE id = $1",
        &[&owner],
    )
    .await
    .unwrap();

    // 4. Sessions: ending someone else's session id matches nothing.
    let owner_session = add_session(&root, owner).await;
    let other_kept = add_session(&root, other).await;
    let other_old = add_session(&root, other).await;
    assert_eq!(end_session(&auth, other, owner_session).await.unwrap(), 0);
    assert!(session_exists(&root, owner_session).await);
    assert_eq!(
        end_sessions_except(&auth, other, other_kept).await.unwrap(),
        1
    );
    assert!(session_exists(&root, owner_session).await);
    assert!(session_exists(&root, other_kept).await);
    assert!(!session_exists(&root, other_old).await);
    assert_eq!(end_session(&auth, owner, owner_session).await.unwrap(), 1);
    assert!(!session_exists(&root, owner_session).await);

    root.execute(
        "DELETE FROM app.better_auth_sessions WHERE user_id = ANY($1)",
        &[&vec![owner, other, admin]],
    )
    .await
    .unwrap();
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
