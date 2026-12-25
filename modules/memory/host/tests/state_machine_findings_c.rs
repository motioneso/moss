//! Reproductions for the state machine audit, part C. Each test fails until its finding is fixed.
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

    fn correct(&self, fact: &str, text: &str) {
        let reply = self.set(
            "memory.lifecycle",
            json!({"action":"correct","factId":fact,"replacementText":text}),
        );
        assert!(reply.get("refused").is_none(), "{reply}");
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
#[ignore = "JS-785: F-14-1 correcting a fact twice leaves two live answers"]
fn correcting_a_replaced_fact_leaves_one_live_answer() {
    let f = Fixture::new();
    let old = f.remember("tea");
    f.correct(&old, "coffee");
    assert_eq!(f.count("status = 'active'"), 1);

    // A second tab still shows the first text and sends its own correction.
    let _ = f.set(
        "memory.lifecycle",
        json!({"action":"correct","factId":old,"replacementText":"water"}),
    );
    assert_eq!(f.count("status = 'active'"), 1);
}

#[test]
#[ignore = "JS-785: F-14-1 confirming a replaced fact makes it live again"]
fn confirming_a_replaced_fact_does_not_make_it_live() {
    let f = Fixture::new();
    let old = f.remember("tea");
    f.correct(&old, "coffee");
    assert_eq!(f.count("status = 'superseded'"), 1);

    let _ = f.set("memory.lifecycle", json!({"action":"confirm","factId":old}));
    assert_eq!(
        f.count("status = 'active' AND superseded_by_fact_id IS NOT NULL"),
        0
    );
}
