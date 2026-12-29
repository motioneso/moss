//! Proofs that a replaced fact stays replaced.
//! Run only through scripts/run-gate.sh.
use access_context::AccessContext;
use moss_memory_host::{lifecycle, store};
use moss_module_host::runtime::Request;
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::{json, Value};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

struct Fixture {
    rt: tokio::runtime::Runtime,
    root: Client,
    db: Database,
    owner: Uuid,
}

impl Fixture {
    fn new() -> Self {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let rt = tokio::runtime::Runtime::new().unwrap();
        let owner = Uuid::new_v4();
        let (root, db) = rt.block_on(async {
            let (root, connection) =
                tokio_postgres::connect(&std::env::var("JS48_BOOTSTRAP_URL").unwrap(), NoTls)
                    .await
                    .unwrap();
            tokio::spawn(async move {
                let _ = connection.await;
            });
            root.execute(
                "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Mem C',false)",
                &[&owner, &format!("{owner}@example.test")],
            )
            .await
            .unwrap();
            let url = std::env::var("JS48_APP_URL").unwrap();
            let db = Database::connect(&url, 4, RuntimeRole::App).await.unwrap();
            (root, db)
        });
        Self {
            rt,
            root,
            db,
            owner,
        }
    }

    /// One committed host call as the owner.
    fn set(&self, resource: &str, parameters: Value) -> Value {
        self.rt.block_on(async {
            let cx = DataContext::open(&self.db, &AccessContext::new(self.owner, "findings-c"))
                .await
                .unwrap();
            let request = Request {
                operation: "set".into(),
                resource: resource.into(),
                parameters,
            };
            let vector = format!("[1{}]", ",0".repeat(767));
            let out = if resource == "memory.lifecycle" {
                lifecycle::run(&cx, &request).await.unwrap()
            } else {
                store::run(&cx, &request, Some(&vector)).await.unwrap()
            };
            cx.commit().await.unwrap();
            out
        })
    }

    fn remember(&self, text: &str) -> String {
        let saved = self.set(
            "memory.fact",
            json!({"predicate":"prefers","objectText":text,"recordKind":"preference","confidence":0.9,
                "provenance":"volunteered","importance":0.5,"pinned":false,
                "source":{"sourceKind":"chat","sourceRef":"t","sourceLabel":"","excerpt":"said so"}}),
        );
        saved["fact"]["id"].as_str().unwrap().to_owned()
    }

    fn act(&self, fact: &str, action: &str, extra: Value) -> Value {
        let mut parameters = json!({"action":action,"factId":fact});
        parameters
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        self.set("memory.lifecycle", parameters)
    }

    fn correct(&self, fact: &str, text: &str) -> String {
        let reply = self.act(fact, "correct", json!({"replacementText":text}));
        reply["fact"]["id"].as_str().expect("corrected").to_owned()
    }

    /// Every action that would make the fact an answer again is refused.
    fn assert_stays_replaced(&self, fact: &str) {
        for (action, extra, status) in [
            ("correct", json!({"replacementText":"water"}), 409),
            ("confirm", json!({}), 409),
            ("status", json!({"status":"active"}), 400),
            ("status", json!({"status":"stale"}), 400),
        ] {
            let reply = self.act(fact, action, extra.clone());
            assert_eq!(
                reply["refused"]["status"], status,
                "{action} {extra}: {reply}"
            );
            let message = reply["refused"]["message"].as_str().unwrap();
            assert!(!message.contains("conflict-group"), "{message}");
        }
        assert_eq!(
            self.count(&format!("id = '{fact}' AND status = 'superseded'")),
            1
        );
    }

    fn count(&self, condition: &str) -> i64 {
        let sql = format!(
            "SELECT count(*) FROM app.memory_facts WHERE owner_user_id = $1 AND {condition}"
        );
        self.rt
            .block_on(self.root.query_one(&sql, &[&self.owner]))
            .unwrap()
            .get(0)
    }
}

#[test]
#[ignore = "Only through verify-gate"]
fn correcting_a_replaced_fact_leaves_one_live_answer() {
    let f = Fixture::new();
    let old = f.remember("tea");
    f.correct(&old, "coffee");
    assert_eq!(f.count("status = 'active'"), 1);

    // A second tab still shows the first text and sends its own correction.
    f.act(&old, "correct", json!({"replacementText":"water"}));
    assert_eq!(f.count("status = 'active'"), 1);
    f.assert_stays_replaced(&old);
}

#[test]
#[ignore = "Only through verify-gate"]
fn confirming_a_replaced_fact_does_not_make_it_live() {
    let f = Fixture::new();
    let old = f.remember("tea");
    f.correct(&old, "coffee");
    assert_eq!(f.count("status = 'superseded'"), 1);

    f.act(&old, "confirm", json!({}));
    assert_eq!(
        f.count("status = 'active' AND superseded_by_fact_id IS NOT NULL"),
        0
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_fact_retired_without_a_named_replacement_stays_replaced() {
    let f = Fixture::new();
    let old = f.remember("tea");
    f.act(&old, "supersede", json!({}));
    f.assert_stays_replaced(&old);

    // Any other status would erase the only record that it was replaced.
    for status in ["expired", "rejected"] {
        let reply = f.act(&old, "status", json!({"status":status}));
        assert_eq!(reply["refused"]["status"], 409, "{status}: {reply}");
    }
    f.assert_stays_replaced(&old);
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_rejected_replaced_fact_stays_replaced_after_its_replacement_is_deleted() {
    let f = Fixture::new();
    let old = f.remember("tea");
    let middle = f.correct(&old, "coffee");
    f.correct(&middle, "water");
    let reply = f.act(&old, "status", json!({"status":"rejected"}));
    assert_eq!(reply["fact"]["status"], "rejected");

    f.act(&middle, "delete", json!({}));
    f.assert_stays_replaced(&old);
    assert_eq!(f.count("status = 'active'"), 1);
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_replaced_fact_stays_replaced_after_its_replacement_is_deleted() {
    let f = Fixture::new();
    let old = f.remember("tea");
    let new = f.correct(&old, "coffee");
    f.act(&new, "delete", json!({}));
    f.assert_stays_replaced(&old);
}

#[test]
#[ignore = "Only through verify-gate"]
fn the_losing_side_of_a_settled_conflict_stays_replaced() {
    let f = Fixture::new();
    let (tea, coffee) = (f.remember("tea"), f.remember("coffee"));
    let owner = f.owner;
    f.rt.block_on(f.root.batch_execute(&format!(
        "WITH g AS (INSERT INTO app.memory_conflict_groups (owner_user_id) VALUES ('{owner}') RETURNING id)
         UPDATE app.memory_facts SET status = 'conflicting', conflict_group_id = (SELECT id FROM g)
         WHERE owner_user_id = '{owner}' AND id IN ('{tea}', '{coffee}')"
    )))
    .unwrap();
    assert_eq!(
        f.act(&coffee, "confirm", json!({}))["fact"]["status"],
        "active"
    );
    f.assert_stays_replaced(&tea);
    assert_eq!(f.count("status = 'active'"), 1);
}

#[test]
#[ignore = "Only through verify-gate"]
fn two_corrections_at_the_same_moment_leave_one_live_answer() {
    let f = Fixture::new();
    let old = f.remember("tea");
    let ask = |text: &str| Request {
        operation: "set".into(),
        resource: "memory.lifecycle".into(),
        parameters: json!({"action":"correct","factId":old,"replacementText":text}),
    };
    let access = AccessContext::new(f.owner, "findings-c");
    f.rt.block_on(async {
        let first = DataContext::open(&f.db, &access).await.unwrap();
        let second = DataContext::open(&f.db, &access).await.unwrap();
        lifecycle::run(&first, &ask("coffee")).await.unwrap();

        // The second waits on the row lock until the first commits.
        let request = ask("water");
        let (late, _) = tokio::join!(lifecycle::run(&second, &request), async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            first.commit().await.unwrap();
        });
        assert_eq!(late.unwrap()["refused"]["status"], 409);
        second.commit().await.unwrap();
    });
    assert_eq!(f.count("status = 'active'"), 1);
}

#[test]
#[ignore = "Only through verify-gate"]
fn rejecting_a_fact_while_its_replacement_is_deleted_keeps_it_replaced() {
    let f = Fixture::new();
    let old = f.remember("tea");
    let new = f.correct(&old, "coffee");
    let ask = |parameters: Value| Request {
        operation: "set".into(),
        resource: "memory.lifecycle".into(),
        parameters,
    };
    let access = AccessContext::new(f.owner, "findings-c");
    f.rt.block_on(async {
        let first = DataContext::open(&f.db, &access).await.unwrap();
        let second = DataContext::open(&f.db, &access).await.unwrap();
        let reject = ask(json!({"action":"status","factId":old,"status":"rejected"}));
        lifecycle::run(&first, &reject).await.unwrap();

        // The delete waits on the old fact until the rejection commits.
        let delete = ask(json!({"action":"delete","factId":new}));
        let (deleted, _) = tokio::join!(lifecycle::run(&second, &delete), async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            first.commit().await.unwrap();
        });
        assert_eq!(deleted.unwrap()["ok"], true);
        second.commit().await.unwrap();
    });
    f.assert_stays_replaced(&old);
}
