//! The drawer's saved conversations (Main and side chats), over the real database. Run only
//! through scripts/run-gate.sh.
#[path = "support/registry.rs"]
mod registry;
mod support;
use moss_chat_store as chat;
use safety_core::db::{DataContext, Database, RuntimeRole};
use support::Fixture;
use uuid::Uuid;

async fn new_owner(f: &Fixture) -> Uuid {
    let id = Uuid::new_v4();
    f.root
        .execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Saved',false)",
            &[&id, &format!("{id}@example.test")],
        )
        .await
        .unwrap();
    id
}

/// A second pool on the same database, as a restarted server would have.
async fn restarted() -> Database {
    Database::connect(&std::env::var("JS48_APP_URL").unwrap(), 4, RuntimeRole::App)
        .await
        .unwrap()
}

async fn say(db: &Database, f: &Fixture, owner: Uuid, thread: Uuid, role: chat::Role, body: &str) {
    let cx = DataContext::open(db, &f.access(owner)).await.unwrap();
    chat::insert_message(
        cx.db(),
        &chat::NewMessage {
            id: Uuid::new_v4(),
            thread,
            role,
            status: chat::Status::Stored,
            body,
            origin: None,
            tool_metadata: None,
            created_at: None,
        },
    )
    .await
    .unwrap();
    cx.commit().await.unwrap();
}

async fn bodies(db: &Database, f: &Fixture, owner: Uuid, thread: Uuid) -> Vec<String> {
    let cx = DataContext::open(db, &f.access(owner)).await.unwrap();
    let rows = chat::messages(cx.db(), thread).await.unwrap();
    cx.commit().await.unwrap();
    rows.into_iter().map(|m| m.body).collect()
}

#[test]
#[ignore = "Only through verify-gate"]
fn main_and_side_chats_survive_a_restart() {
    let f = Fixture::new();
    f.rt.block_on(async {
        let owner = new_owner(&f).await;
        let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
        let main = chat::ensure_current(cx.db()).await.unwrap();
        cx.commit().await.unwrap();
        say(&f.db, &f, owner, main, chat::Role::User, "hello main").await;
        say(
            &f.db,
            &f,
            owner,
            main,
            chat::Role::Assistant,
            "hi from main",
        )
        .await;

        let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
        let side = chat::open_side_chat(cx.db()).await.unwrap();
        chat::name_from_first_question(cx.db(), side, "plan the trip. and more")
            .await
            .unwrap();
        cx.commit().await.unwrap();
        say(&f.db, &f, owner, side, chat::Role::User, "side question").await;

        let after = restarted().await;
        let cx = DataContext::open(&after, &f.access(owner)).await.unwrap();
        assert_eq!(
            chat::find_current(cx.db()).await.unwrap(),
            Some(side),
            "a new side chat is current"
        );
        let list = chat::list_threads(cx.db(), 50).await.unwrap();
        assert_eq!(list.len(), 2);
        assert!(
            list[0].is_main && list[0].id == main,
            "Main is listed first"
        );
        assert_eq!(list[1].title, "Plan the trip");
        assert!(chat::select_thread(cx.db(), main).await.unwrap());
        cx.commit().await.unwrap();
        assert_eq!(
            bodies(&after, &f, owner, main).await,
            ["hello main", "hi from main"]
        );
        assert_eq!(bodies(&after, &f, owner, side).await, ["side question"]);

        let after_again = restarted().await;
        let cx = DataContext::open(&after_again, &f.access(owner))
            .await
            .unwrap();
        assert_eq!(
            chat::find_current(cx.db()).await.unwrap(),
            Some(main),
            "the switch is saved"
        );
        cx.commit().await.unwrap();
    });
}

#[test]
#[ignore = "Only through verify-gate"]
fn job_messages_show_in_main_and_failed_turns_leave_the_interrupted_note() {
    let f = Fixture::new();
    f.rt.block_on(async {
        let owner = new_owner(&f).await;
        // A job posts before the person ever opened the drawer.
        let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
        let main = chat::ensure_main(cx.db()).await.unwrap();
        chat::insert_assistant_message(
            cx.db(),
            main,
            Uuid::new_v4(),
            "Reminder: call the dentist",
            None,
            None,
        )
        .await
        .unwrap();
        cx.commit().await.unwrap();
        let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
        assert_eq!(chat::ensure_current(cx.db()).await.unwrap(), main);
        cx.commit().await.unwrap();
        let note =
            serde_json::json!({"selectedTools": [], "turnId": "t1", "interruptedTurn": true});
        let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
        chat::insert_message(
            cx.db(),
            &chat::NewMessage {
                id: Uuid::new_v4(),
                thread: main,
                role: chat::Role::Assistant,
                status: chat::Status::Error,
                body: chat::INTERRUPTED_REPLY_TEXT,
                origin: None,
                tool_metadata: Some(&note),
                created_at: None,
            },
        )
        .await
        .unwrap();
        cx.commit().await.unwrap();
        let shown = bodies(&f.db, &f, owner, main).await;
        assert_eq!(
            shown,
            ["Reminder: call the dentist", chat::INTERRUPTED_REPLY_TEXT]
        );
    });
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_credential_like_first_question_never_becomes_a_title() {
    let f = Fixture::new();
    f.rt.block_on(async {
        let owner = new_owner(&f).await;
        let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
        let side = chat::open_side_chat(cx.db()).await.unwrap();
        chat::name_from_first_question(cx.db(), side, "my password is hunter2")
            .await
            .unwrap();
        let list = chat::list_threads(cx.db(), 50).await.unwrap();
        cx.commit().await.unwrap();
        assert_eq!(
            list.iter().find(|t| t.id == side).unwrap().title,
            chat::DEFAULT_TITLE
        );
    });
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_account_sees_nothing_and_cannot_switch_or_write() {
    let f = Fixture::new();
    f.rt.block_on(async {
        let (a, b) = (new_owner(&f).await, new_owner(&f).await);
        let cx = DataContext::open(&f.db, &f.access(a)).await.unwrap();
        let main = chat::ensure_current(cx.db()).await.unwrap();
        cx.commit().await.unwrap();
        say(&f.db, &f, a, main, chat::Role::User, "private to a").await;

        let cx = DataContext::open(&f.db, &f.access(b)).await.unwrap();
        assert!(chat::list_threads(cx.db(), 50).await.unwrap().is_empty());
        assert_eq!(chat::find_current(cx.db()).await.unwrap(), None);
        assert!(!chat::owns_thread(cx.db(), main).await.unwrap());
        assert!(!chat::select_thread(cx.db(), main).await.unwrap());
        assert!(chat::messages(cx.db(), main).await.unwrap().is_empty());
        cx.commit().await.unwrap();
        let cx = DataContext::open(&f.db, &f.access(b)).await.unwrap();
        let theirs = chat::ensure_current(cx.db()).await.unwrap();
        cx.commit().await.unwrap();
        assert_ne!(theirs, main, "b gets their own Main");
        assert!(bodies(&f.db, &f, b, theirs).await.is_empty());
    });
}

/// Control for the explicit owner filter. With row security switched off on a throwaway
/// database, the store's read still hides the other account's message, and the same read with
/// the filter removed returns it.
#[test]
#[ignore = "Only through verify-gate"]
fn control_the_owner_filter_alone_keeps_messages_private() {
    let f = Fixture::new();
    f.rt.block_on(async {
        let (a, b) = (new_owner(&f).await, new_owner(&f).await);
        let cx = DataContext::open(&f.db, &f.access(a)).await.unwrap();
        let main = chat::ensure_current(cx.db()).await.unwrap();
        cx.commit().await.unwrap();
        say(&f.db, &f, a, main, chat::Role::User, "private to a").await;

        for t in ["chat_threads", "chat_messages"] {
            f.root.batch_execute(&format!("ALTER TABLE app.{t} NO FORCE ROW LEVEL SECURITY; ALTER TABLE app.{t} DISABLE ROW LEVEL SECURITY")).await.unwrap();
        }
        let outcome = async {
            let cx = DataContext::open(&f.db, &f.access(b)).await.unwrap();
            let guarded = chat::messages(cx.db(), main).await.unwrap().len();
            let stripped = cx
                .db()
                .query("SELECT body FROM app.chat_messages WHERE thread_id = $1 AND role IN ('user','assistant')", &[&main])
                .await
                .unwrap()
                .len();
            cx.commit().await.unwrap();
            (guarded, stripped)
        }
        .await;
        for t in ["chat_threads", "chat_messages"] {
            f.root.batch_execute(&format!("ALTER TABLE app.{t} ENABLE ROW LEVEL SECURITY; ALTER TABLE app.{t} FORCE ROW LEVEL SECURITY")).await.unwrap();
        }
        assert_eq!(outcome.0, 0, "the owner filter hides a's message even with row security off");
        assert_eq!(outcome.1, 1, "control: without the filter the message leaks, so the filter is what hid it");
    });
}

/// Posts a reminder and a recording notice into one signed-in person's Main, the way the jobs
/// do. The live proof runs it against the real server's database (CHAT_SAVED_OWNER).
#[test]
#[ignore = "Only through verify-gate"]
fn live_jobs_post_into_main() {
    let f = Fixture::new();
    f.rt.block_on(async {
        // The browser journey supplies its signed-in owner. The standalone named gate
        // owns a fresh database and creates its own synthetic account instead.
        let owner = match std::env::var("CHAT_SAVED_OWNER") {
            Ok(value) => value
                .parse::<Uuid>()
                .expect("CHAT_SAVED_OWNER must be a user UUID"),
            Err(std::env::VarError::NotPresent) => new_owner(&f).await,
            Err(error) => panic!("CHAT_SAVED_OWNER must be a user UUID: {error}"),
        };
        let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
        let main = chat::ensure_main(cx.db()).await.unwrap();
        chat::insert_assistant_message(
            cx.db(),
            main,
            Uuid::new_v4(),
            "Reminder: call the dentist at 3",
            None,
            None,
        )
        .await
        .unwrap();
        chat::insert_assistant_message(
            cx.db(),
            main,
            Uuid::new_v4(),
            "Recording notice: your 10am call was recorded",
            None,
            None,
        )
        .await
        .unwrap();
        cx.commit().await.unwrap();
    });
}

#[test]
#[ignore = "Only through verify-gate"]
fn chats_the_old_app_saved_are_listed_shown_and_replayable() {
    let f = Fixture::new();
    f.rt.block_on(async {
        let owner = new_owner(&f).await;
        // Rows as the old app wrote them: Main plus 60 older side chats, and one message with a
        // status the new app no longer writes.
        let main = Uuid::new_v4();
        f.root.execute("INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at) VALUES ($1,$2,'Main',false,'drawer',true,now() - interval '90 days')", &[&main, &owner]).await.unwrap();
        for i in 0..60i64 {
            let id = Uuid::new_v4();
            f.root.execute("INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at) VALUES ($1,$2,$3,false,'drawer',false,now() - ($4::text || ' days')::interval)", &[&id, &owner, &format!("Old chat {i}"), &(i + 1).to_string()]).await.unwrap();
        }
        for (role, status, body, at, tools) in [
            ("user", "stored", "what is on today", 1, "{}"),
            ("assistant", "no_model", "No model was set up", 2, "{}"),
            ("assistant", "stored", "Two meetings", 4, "{}"),
            ("user", "stored", "and tomorrow", 5, "{}"),
        ] {
            f.root.execute("INSERT INTO app.chat_messages (id, thread_id, owner_user_id, role, status, body, model_metadata, tool_metadata, created_at, updated_at) VALUES ($1,$2,$3,$4::text::app.chat_message_role,$5::text::app.chat_message_status,$6,'{}'::jsonb,$7::text::jsonb, now() - ($8::text || ' hours')::interval, now())", &[&Uuid::new_v4(), &main, &owner, &role, &status, &body, &tools, &(10 - at).to_string()]).await.unwrap();
        }
        let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
        let list = chat::list_threads(cx.db(), i64::MAX).await.unwrap();
        assert_eq!(list.len(), 61);
        assert!(list[0].is_main);
        assert_eq!(list[1].title, "Old chat 0");
        cx.commit().await.unwrap();
        assert_eq!(bodies(&f.db, &f, owner, main).await, ["what is on today", "No model was set up", "Two meetings", "and tomorrow"]);
    });
}
