//! The shared chat store, over the real database. Run only through scripts/run-gate.sh.
#[path = "support/registry.rs"]
mod registry;
mod support;
use safety_core::db::DataContext;
use std::sync::Arc;
use support::Fixture;
use uuid::Uuid;

const WRITERS: usize = 8;

async fn new_owner(f: &Fixture) -> Uuid {
    let id = Uuid::new_v4();
    f.root
        .execute(
            "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Store',false)",
            &[&id, &format!("{id}@example.test")],
        )
        .await
        .unwrap();
    id
}

#[test]
#[ignore = "Only through verify-gate"]
fn concurrent_first_posts_leave_one_main_thread() {
    let f = Arc::new(Fixture::new());
    f.rt.block_on(async {
        for _ in 0..10 {
            let owner = new_owner(&f).await;
            let barrier = Arc::new(tokio::sync::Barrier::new(WRITERS));
            let mut tasks = Vec::new();
            for i in 0..WRITERS {
                let (f, barrier) = (f.clone(), barrier.clone());
                tasks.push(tokio::spawn(async move {
                    let cx = DataContext::open(&f.db, &f.access(owner)).await.unwrap();
                    // All writers hold an open transaction before any of them looks for Main.
                    barrier.wait().await;
                    let thread = moss_chat_store::ensure_main(cx.db()).await.unwrap();
                    let message = Uuid::new_v4();
                    moss_chat_store::insert_assistant_message(cx.db(), thread, message, &format!("post {i}"), None, None).await.unwrap();
                    cx.commit().await.unwrap();
                    thread
                }));
            }
            let mut threads = Vec::new();
            for t in tasks {
                threads.push(t.await.unwrap());
            }
            let main: i64 = f
                .root
                .query_one("SELECT count(*) FROM app.chat_threads WHERE owner_user_id=$1 AND is_main AND surface='drawer' AND NOT incognito", &[&owner])
                .await
                .unwrap()
                .get(0);
            let messages: i64 = f.root.query_one("SELECT count(*) FROM app.chat_messages WHERE owner_user_id=$1", &[&owner]).await.unwrap().get(0);
            assert_eq!(main, 1, "{main} Main threads");
            assert!(threads.iter().all(|t| *t == threads[0]), "writers saw different threads: {threads:?}");
            assert_eq!(messages, WRITERS as i64);
        }
    });
}

#[test]
#[ignore = "Only through verify-gate"]
fn one_owner_never_sees_or_joins_another_owners_main() {
    let f = Fixture::new();
    f.rt.block_on(async {
        let (a, b) = (new_owner(&f).await, new_owner(&f).await);
        let cx = DataContext::open(&f.db, &f.access(a)).await.unwrap();
        let mine = moss_chat_store::ensure_main(cx.db()).await.unwrap();
        cx.commit().await.unwrap();
        let cx = DataContext::open(&f.db, &f.access(b)).await.unwrap();
        assert_eq!(moss_chat_store::find_main(cx.db()).await.unwrap(), None);
        let theirs = moss_chat_store::ensure_main(cx.db()).await.unwrap();
        cx.commit().await.unwrap();
        assert_ne!(mine, theirs);
        // A message cannot be written into another owner's thread.
        let cx = DataContext::open(&f.db, &f.access(b)).await.unwrap();
        let wrote = moss_chat_store::insert_assistant_message(
            cx.db(),
            mine,
            Uuid::new_v4(),
            "intrusion",
            None,
            None,
        )
        .await;
        let refused = wrote.err().and_then(|e| e.code().cloned());
        assert!(
            refused.is_some(),
            "wrote into another owner's thread, or failed without a database refusal"
        );
    });
}
