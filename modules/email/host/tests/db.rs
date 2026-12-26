//! Database proofs for the Email adapter. Run only through scripts/run-gate.sh.
use access_context::AccessContext;
use moss_email_host::{alert, store, threads, understand};
use moss_module_host::runtime::Request;
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::{json, Value};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

struct Fixture {
    rt: tokio::runtime::Runtime,
    root: Client,
    db: Database,
    a: Uuid,
    b: Uuid,
    account_a: Uuid,
}

impl Fixture {
    fn new() -> Self {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (a, b, account_a) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (root, db) = rt.block_on(async {
            let (root, c) =
                tokio_postgres::connect(&std::env::var("JS48_BOOTSTRAP_URL").unwrap(), NoTls)
                    .await
                    .unwrap();
            tokio::spawn(async move {
                let _ = c.await;
            });
            // The delete rule the host adds when it installs the Email package.
            let mut root = root;
            let tx = root.transaction().await.unwrap();
            moss_module_host::rls::emit_owner_delete(&tx, "app.email_messages").await.unwrap();
            tx.commit().await.unwrap();
            root.execute(
                "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$3,'Mail A',false),($2,$4,'Mail B',false)",
                &[&a, &b, &format!("{a}@example.test"), &format!("{b}@example.test")],
            )
            .await
            .unwrap();
            root.execute(
                "INSERT INTO app.connector_accounts(id,provider_id,owner_user_id,scopes,status,encrypted_secret,created_at,updated_at)
                 VALUES($1,'google',$2,ARRAY['https://www.googleapis.com/auth/gmail.modify'],'active','{}'::jsonb,now(),now())",
                &[&account_a, &a],
            )
            .await
            .unwrap();
            let db = Database::connect(&std::env::var("JS48_APP_URL").unwrap(), 8, RuntimeRole::App)
                .await
                .unwrap();
            (root, db)
        });
        Self {
            rt,
            root,
            db,
            a,
            b,
            account_a,
        }
    }

    /// One committed call as `actor`.
    fn call(&self, actor: Uuid, op: &str, resource: &str, parameters: Value) -> Value {
        self.rt.block_on(async {
            let cx = DataContext::open(&self.db, &AccessContext::new(actor, "email-proof"))
                .await
                .unwrap();
            let request = Request {
                operation: op.into(),
                resource: resource.into(),
                parameters,
            };
            let out = if resource == "email.alert-settings" {
                match op {
                    "get" => alert::read_settings(&cx).await.unwrap(),
                    "set" => alert::write_settings(&cx, &request.parameters)
                        .await
                        .unwrap(),
                    _ => panic!("unknown op {op}"),
                }
            } else if resource == "email.chat-alert" {
                alert::process_alerts(&cx, actor).await.unwrap().response
            } else if resource == "email.suppression"
                || resource == "email.triage-feedback"
                || resource.starts_with("email.understand")
            {
                understand::run(&cx, &request).await.unwrap()
            } else if resource == "email.thread" || resource == "email.recent" {
                threads::run(&cx, &request).await.unwrap()
            } else {
                store::run(&cx, &request).await.unwrap()
            };
            cx.commit().await.unwrap();
            out
        })
    }

    /// The fixture writer for tests: a cached message as the account's owner.
    fn cache(&self, external: &str, subject: &str) -> Value {
        self.call(
            self.a,
            "set",
            "email.cache-write",
            json!({"action":"insert","connectorAccountId":self.account_a.to_string(),"externalId":external,
                   "fields":{"sender":"sender@example.test","recipients":["me@example.test"],"subject":subject,
                             "receivedAt":"2026-01-02T03:04:05.678Z","snippet":"snip","bodyExcerpt":"body","signals":{"a":1}}}),
        )
    }

    fn sql(&self, statement: &str) {
        self.rt
            .block_on(self.root.batch_execute(statement))
            .unwrap();
    }
}

#[test]
#[ignore = "Only through verify-gate"]
fn insert_returns_the_old_shape_and_a_repeat_replaces_the_content() {
    let f = Fixture::new();
    let message = f.cache("ext-1", "First");
    assert_eq!(message["ownerUserId"], f.a.to_string());
    assert_eq!(message["receivedAt"], "2026-01-02T03:04:05.678Z");
    assert_eq!(message["recipients"], json!(["me@example.test"]));
    assert_eq!(message["summary"], Value::Null);
    assert_eq!(message.as_object().unwrap().len(), 13);
    let again = f.cache("ext-1", "Renamed");
    assert_eq!(again["id"], message["id"]);
    let rows = f.call(f.a, "get", "email.messages", json!({}));
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["subject"], "Renamed");
    let detail = f.call(f.a, "get", "email.messages", json!({"id":message["id"]}));
    assert_eq!(detail[0]["id"], message["id"]);
}

#[test]
#[ignore = "Only through verify-gate"]
fn list_is_newest_first() {
    let f = Fixture::new();
    f.cache("old", "Old");
    f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"new",
               "fields":{"sender":"s","subject":"New","receivedAt":"2026-02-01T00:00:00.000Z"}}),
    );
    let rows = f.call(f.a, "get", "email.messages", json!({}));
    assert_eq!(rows[0]["subject"], "New");
    assert_eq!(rows[1]["subject"], "Old");
}

#[test]
#[ignore = "Only through verify-gate"]
fn update_changes_only_the_named_fields() {
    let f = Fixture::new();
    let id = f.cache("ext-1", "Keep")["id"].as_str().unwrap().to_string();
    let out = f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"update","id":id,"fields":{"summary":"Short","signals":{"b":2}}}),
    );
    assert_eq!(out["summary"], "Short");
    assert_eq!(out["signals"], json!({"b":2}));
    assert_eq!(out["subject"], "Keep");
    assert_eq!(out["snippet"], "snip");
    let missing = f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"update","id":Uuid::new_v4().to_string(),"fields":{"summary":"x"}}),
    );
    assert_eq!(missing, Value::Null);
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_malformed_id_is_not_found_and_a_foreign_account_is_refused() {
    let f = Fixture::new();
    assert_eq!(
        f.call(f.a, "get", "email.messages", json!({"id":"not-a-uuid"})),
        json!([])
    );
    let refused = f.call(
        f.b,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"x",
               "fields":{"sender":"s","subject":"t","receivedAt":"2026-01-01T00:00:00.000Z"}}),
    );
    assert_eq!(refused, json!({"rejected":true}));
    assert_eq!(f.call(f.a, "get", "email.messages", json!({})), json!([]));
}

fn foreign_reach(f: &Fixture, id: &str) -> Result<(), String> {
    let seen = f.call(f.b, "get", "email.messages", json!({"id":id}));
    let listed = f.call(f.b, "get", "email.messages", json!({}));
    let updated = f.call(
        f.b,
        "set",
        "email.cache-write",
        json!({"action":"update","id":id,"fields":{"subject":"hijacked"}}),
    );
    if seen.as_array().is_none_or(|rows| !rows.is_empty())
        || listed.as_array().is_none_or(|rows| !rows.is_empty())
        || !updated.is_null()
    {
        return Err("foreign person reached the message".into());
    }
    Ok(())
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_person_cannot_read_or_change_the_message() {
    let f = Fixture::new();
    let id = f.cache("ext-1", "Private")["id"]
        .as_str()
        .unwrap()
        .to_string();
    foreign_reach(&f, &id).unwrap();
    // Remove the protection, expect the same checks to fail, then restore it.
    let table = "app.email_messages";
    f.sql(&format!("ALTER TABLE {table} DISABLE ROW LEVEL SECURITY"));
    let red = foreign_reach(&f, &id);
    f.sql(&format!("ALTER TABLE {table} ENABLE ROW LEVEL SECURITY; ALTER TABLE {table} FORCE ROW LEVEL SECURITY"));
    println!("RED without row security: {red:?}");
    assert!(
        red.is_err(),
        "proof did not notice removed row-level security"
    );
    // The unprotected run changed the subject, so a fresh message proves the restored rules.
    let id = f.cache("ext-2", "Private again")["id"]
        .as_str()
        .unwrap()
        .to_string();
    foreign_reach(&f, &id).unwrap();
    assert_eq!(
        f.call(f.a, "get", "email.messages", json!({"id":id}))[0]["subject"],
        "Private again"
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_shared_message_is_readable_by_the_grantee_and_writable_only_with_manage() {
    let f = Fixture::new();
    let id = f.cache("ext-1", "Shared")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let uuid: Uuid = id.parse().unwrap();
    assert_eq!(
        f.call(f.b, "get", "email.messages", json!({"id":id})),
        json!([])
    );
    f.sql(&format!(
        "INSERT INTO app.shares(resource_type,resource_id,owner_user_id,grantee_user_id,level) VALUES('email_message','{uuid}','{}','{}','view')",
        f.a, f.b
    ));
    let seen = f.call(f.b, "get", "email.messages", json!({"id":id}));
    assert_eq!(seen[0]["subject"], "Shared");
    assert_eq!(
        f.call(f.b, "get", "email.messages", json!({}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let blocked = f.call(
        f.b,
        "set",
        "email.cache-write",
        json!({"action":"update","id":id,"fields":{"subject":"edited"}}),
    );
    assert_eq!(blocked, Value::Null, "a view share must not allow a write");
    f.sql(&format!(
        "UPDATE app.shares SET level='manage' WHERE resource_id='{uuid}' AND grantee_user_id='{}'",
        f.b
    ));
    let edited = f.call(
        f.b,
        "set",
        "email.cache-write",
        json!({"action":"update","id":id,"fields":{"subject":"edited"}}),
    );
    assert_eq!(edited["subject"], "edited");
    // Removing the share removes the access. Without the share rule the read would still work
    // only if row-level security were off, which the previous test proves is noticed.
    f.sql(&format!(
        "DELETE FROM app.shares WHERE resource_id='{uuid}' AND grantee_user_id='{}'",
        f.b
    ));
    assert_eq!(
        f.call(f.b, "get", "email.messages", json!({"id":id})),
        json!([])
    );
    assert_eq!(
        f.call(f.a, "get", "email.messages", json!({"id":id}))[0]["subject"],
        "edited"
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_share_with_the_protection_removed_would_leak_so_the_check_has_teeth() {
    let f = Fixture::new();
    let id = f.cache("ext-1", "Unshared")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let table = "app.email_messages";
    f.sql(&format!("ALTER TABLE {table} DISABLE ROW LEVEL SECURITY"));
    let leaked = f.call(f.b, "get", "email.messages", json!({"id":id}));
    f.sql(&format!("ALTER TABLE {table} ENABLE ROW LEVEL SECURITY; ALTER TABLE {table} FORCE ROW LEVEL SECURITY"));
    assert_eq!(
        leaked.as_array().unwrap().len(),
        1,
        "an unshared message was not exposed without row security"
    );
    assert_eq!(
        f.call(f.b, "get", "email.messages", json!({"id":id})),
        json!([])
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn preferences_default_save_and_stay_private() {
    let f = Fixture::new();
    let keys = json!([
        "email.signal_create_tasks",
        "email.signal_auto_send",
        "email.task_creation_mode"
    ]);
    assert_eq!(
        f.call(f.a, "get", "email.preferences", json!({"keys":keys})),
        json!({})
    );
    let after = f.call(
        f.a,
        "set",
        "email.preferences",
        json!({"values":{"email.signal_auto_send":true,"email.task_creation_mode":"auto_safe"}}),
    );
    assert_eq!(after["email.signal_auto_send"], true);
    assert_eq!(after["email.task_creation_mode"], "auto_safe");
    let again = f.call(
        f.a,
        "set",
        "email.preferences",
        json!({"values":{"email.signal_auto_send":false}}),
    );
    assert_eq!(again["email.signal_auto_send"], false);
    let revision: i32 = f.rt.block_on(f.root.query_one(
        "SELECT revision FROM app.preferences WHERE owner_user_id=$1 AND key='email.signal_auto_send'", &[&f.a])).unwrap().get(0);
    assert_eq!(revision, 2);
    assert_eq!(
        f.call(f.b, "get", "email.preferences", json!({"keys":keys})),
        json!({})
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn source_switch_keeps_other_entries_and_draft_policy_round_trips() {
    let f = Fixture::new();
    assert_eq!(
        f.call(f.a, "get", "email.source-behaviors", json!({})),
        json!({})
    );
    f.sql(&format!(
        "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES('{}','sourceBehaviors','{{\"calendar.briefings\":false}}')", f.a));
    // The second account has its own saved switch, which the first account's write must leave alone.
    f.call(
        f.b,
        "set",
        "email.source-behaviors",
        json!({"enabled":true}),
    );
    f.call(
        f.a,
        "set",
        "email.source-behaviors",
        json!({"enabled":false}),
    );
    // Read both stored rows directly, so the check does not depend on the reads being scoped.
    let row = |owner: Uuid| -> Value {
        f.rt.block_on(f.root.query_one(
            "SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key='sourceBehaviors'", &[&owner])).unwrap().get(0)
    };
    assert_eq!(
        row(f.a),
        json!({"calendar.briefings":false,"email.briefings":false})
    );
    assert_eq!(
        row(f.b),
        json!({"email.briefings":true}),
        "a write changed another account"
    );
    assert_eq!(
        f.call(f.a, "get", "email.source-behaviors", json!({})),
        json!({"enabled":false})
    );
    assert_eq!(
        f.call(f.b, "get", "email.source-behaviors", json!({})),
        json!({"enabled":true})
    );
    assert_eq!(
        f.call(f.a, "get", "email.draft-policy", json!({})),
        json!({})
    );
    f.call(
        f.a,
        "set",
        "email.draft-policy",
        json!({"tier":"trusted_auto"}),
    );
    assert_eq!(
        f.call(f.a, "get", "email.draft-policy", json!({})),
        json!({"tier":"trusted_auto"})
    );
    assert_eq!(
        f.call(f.b, "get", "email.draft-policy", json!({})),
        json!({})
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_large_mailbox_pages_under_the_response_limit_without_gaps_or_repeats() {
    let f = Fixture::new();
    let excerpt = "x".repeat(500);
    f.rt.block_on(async {
        f.root
            .execute(
                "INSERT INTO app.email_messages(id,connector_account_id,owner_user_id,sender,recipients,subject,snippet,body_excerpt,received_at,external_id)
                 SELECT gen_random_uuid(),$1,$2,'s',ARRAY['r'],'Bulk '||n,'snip',$3,now() - (n || ' seconds')::interval,'bulk-'||n
                 FROM generate_series(1,2400) n",
                &[&f.account_a, &f.a, &excerpt],
            )
            .await
            .unwrap();
    });
    let mut ids = std::collections::BTreeSet::new();
    let mut offset = 0;
    loop {
        let page = f.call(
            f.a,
            "get",
            "email.messages",
            json!({"limit":200,"offset":offset}),
        );
        let rows = page.as_array().unwrap();
        assert!(
            page.to_string().len() < 1024 * 1024 / 2,
            "a page must stay well under the limit"
        );
        for row in rows {
            assert!(
                ids.insert(row["id"].as_str().unwrap().to_string()),
                "repeated row"
            );
        }
        if rows.len() < 200 {
            break;
        }
        offset += 200;
    }
    assert_eq!(ids.len(), 2400);
    // The old unbounded read would not fit one host answer.
    let all = f.call(f.a, "get", "email.messages", json!({}));
    assert!(
        all.to_string().len() > 1024 * 1024,
        "the fixture must be big enough to prove the point"
    );
}

fn prune_params(f: &Fixture, keep: &[&str]) -> Value {
    json!({"action":"prune","connectorAccountId":f.account_a.to_string(),"prefix":"imap:",
           "since":"2026-01-01T00:00:00.000Z","keep":keep})
}

fn count(f: &Fixture, actor: Uuid) -> usize {
    f.call(actor, "get", "email.messages", json!({}))
        .as_array()
        .unwrap()
        .len()
}

#[test]
#[ignore = "Only through verify-gate"]
fn prune_removes_only_unlisted_in_window_mail_of_the_owner() {
    let f = Fixture::new();
    f.cache("imap:INBOX:1:1", "Kept");
    f.cache("imap:INBOX:1:2", "Gone");
    f.cache("gmail-3", "Other source");
    // An older message outside the window stays even when it is unlisted.
    f.call(f.a, "set", "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"imap:INBOX:1:3",
               "fields":{"sender":"s@example.test","recipients":["me@example.test"],"subject":"Old",
                         "receivedAt":"2020-01-01T00:00:00.000Z","snippet":"x"}}));
    let out = f.call(
        f.a,
        "set",
        "email.cache-write",
        prune_params(&f, &["imap:INBOX:1:1"]),
    );
    assert_eq!(out["deleted"], 1);
    let left: Vec<String> = f
        .call(f.a, "get", "email.messages", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["subject"].as_str().unwrap().to_string())
        .collect();
    assert!(
        left.contains(&"Kept".into())
            && left.contains(&"Other source".into())
            && left.contains(&"Old".into())
    );
    assert!(!left.contains(&"Gone".into()));
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_person_cannot_prune_and_the_delete_rule_has_teeth() {
    let f = Fixture::new();
    let first: Uuid = f.cache("imap:INBOX:1:1", "Private one")["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let second: Uuid = f.cache("imap:INBOX:1:2", "Private two")["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    // Without a share the second person cannot even see the mail.
    let refused = f.call(f.b, "set", "email.cache-write", prune_params(&f, &[]));
    assert_eq!(
        refused["deleted"], 0,
        "another person deleted mail: {refused}"
    );
    assert_eq!(count(&f, f.a), 2);
    // A view share lets the second person see the mail, so only the delete rule stands in the way.
    for id in [first, second] {
        f.sql(&format!(
            "INSERT INTO app.shares(resource_type,resource_id,owner_user_id,grantee_user_id,level) VALUES('email_message','{id}','{}','{}','view')",
            f.a, f.b
        ));
    }
    let shared = f.call(f.b, "set", "email.cache-write", prune_params(&f, &[]));
    assert_eq!(
        shared["deleted"], 0,
        "a view share let another person delete mail: {shared}"
    );
    assert_eq!(count(&f, f.a), 2);
    // With the delete rule loosened, the same call deletes, so the checks above notice.
    f.sql("DROP POLICY moss_module_delete ON app.email_messages");
    f.sql("CREATE POLICY moss_module_delete ON app.email_messages FOR DELETE TO jarvis_app_runtime, jarvis_worker_runtime USING (true)");
    let leaked = f.call(f.b, "set", "email.cache-write", prune_params(&f, &[]));
    println!("RED without the delete rule: {leaked}");
    assert_eq!(
        leaked["deleted"], 2,
        "the proof did not notice a missing delete rule"
    );
    assert_eq!(count(&f, f.a), 0);
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_share_never_grants_delete() {
    let f = Fixture::new();
    let id: Uuid = f.cache("imap:INBOX:1:1", "Shared")["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    f.sql(&format!(
        "INSERT INTO app.shares(resource_type,resource_id,owner_user_id,grantee_user_id,level) VALUES('email_message','{id}','{}','{}','manage')",
        f.a, f.b
    ));
    let refused = f.call(f.b, "set", "email.cache-write", prune_params(&f, &[]));
    assert_eq!(refused["deleted"], 0);
    assert_eq!(count(&f, f.a), 1);
}

#[test]
#[ignore = "Only through verify-gate"]
fn keys_report_sizes_and_an_overwrite_keeps_what_was_understood() {
    let f = Fixture::new();
    let account = f.account_a.to_string();
    f.call(f.a, "set", "email.cache-write",
        json!({"action":"insert","connectorAccountId":account,"externalId":"imap:INBOX:1:1",
               "fields":{"sender":"s@example.test","recipients":["me@example.test"],"subject":"First",
                         "receivedAt":"2026-01-02T00:00:00.000Z","snippet":"s","summary":"Understood","signals":{"urgent":true},
                         "externalMetadata":{"sizeBytes":100}}}));
    let keys = f.call(
        f.a,
        "get",
        "email.cache-keys",
        json!({"connectorAccountId":account,"externalIds":["imap:INBOX:1:1","imap:INBOX:1:9"]}),
    );
    assert_eq!(
        keys,
        json!([{"externalId":"imap:INBOX:1:1","sizeBytes":100,"historyId":null,"analysisAttempts":0,"finished":false}])
    );
    assert_eq!(
        f.call(
            f.b,
            "get",
            "email.cache-keys",
            json!({"connectorAccountId":account,"externalIds":["imap:INBOX:1:1"]})
        ),
        json!([])
    );
    // A sync overwrite carries no summary or signals, and the earlier ones stay.
    let again = f.call(f.a, "set", "email.cache-write",
        json!({"action":"insert","connectorAccountId":account,"externalId":"imap:INBOX:1:1",
               "fields":{"sender":"s@example.test","recipients":["me@example.test"],"subject":"Second",
                         "receivedAt":"2026-01-02T00:00:00.000Z","snippet":"t","externalMetadata":{"sizeBytes":200}}}));
    assert_eq!(again["subject"], "Second");
    assert_eq!(again["summary"], "Understood");
    assert_eq!(again["signals"], json!({"urgent":true}));
}

#[test]
#[ignore = "Only through verify-gate"]
fn count_counts_one_accounts_messages_and_hides_another_persons() {
    let f = Fixture::new();
    let account = f.account_a.to_string();
    for external in ["imap:INBOX:1:1", "imap:INBOX:1:2"] {
        f.call(f.a, "set", "email.cache-write",
            json!({"action":"insert","connectorAccountId":account,"externalId":external,
                   "fields":{"sender":"s@example.test","recipients":["me@example.test"],"subject":"S",
                             "receivedAt":"2026-01-02T00:00:00.000Z","snippet":"s"}}));
    }
    let count = |actor, id: &str| {
        f.call(
            actor,
            "get",
            "email.cache-write",
            json!({"action":"count","connectorAccountId":id}),
        )
    };
    assert_eq!(count(f.a, &account), json!({"count":2}));
    assert_eq!(count(f.b, &account), json!({"count":0}));
    assert_eq!(count(f.a, "not-an-id"), json!({"count":0}));
}

fn sent_mail(f: &Fixture, external: &str, to: &str) {
    f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":external,
               "fields":{"sender":"Me <me@example.test>","recipients":[to],"subject":"Sent",
                         "receivedAt":"2026-01-01T00:00:00.000Z","snippet":"s","bodyExcerpt":"b"}}),
    );
}

fn pending(f: &Fixture, actor: Uuid) -> Value {
    f.call(actor, "get", "email.understand", json!({"limit":50}))
}

#[test]
#[ignore = "Only through verify-gate"]
fn pending_mail_carries_the_local_day_own_addresses_and_known_senders() {
    let f = Fixture::new();
    sent_mail(&f, "s1", "Friend <friend@example.test>");
    sent_mail(&f, "s2", "friend@example.test");
    f.cache("e1", "Hello");
    let batch = pending(&f, f.a);
    assert_eq!(batch["today"].as_str().unwrap().len(), 10);
    assert!(batch["ownAddresses"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a == "friend@example.test"));
    let m = batch["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["subject"] == "Hello")
        .unwrap();
    assert_eq!(m["receivedDay"], "2026-01-02");
    assert_eq!(m["attempts"], 0);
}

/// The local day of the fixture mail (2026-01-02T03:04Z) with `locale` saved as `value`.
fn received_day_with_locale(f: &Fixture, value: Value) -> Value {
    f.rt.block_on(f.root.execute(
        "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,'locale',$2)
         ON CONFLICT(owner_user_id,key) DO UPDATE SET value_json=EXCLUDED.value_json",
        &[&f.a, &value],
    ))
    .unwrap();
    let batch = pending(f, f.a);
    assert_eq!(batch["today"].as_str().unwrap().len(), 10);
    batch["messages"][0]["receivedDay"].clone()
}

#[test]
#[ignore = "Only through verify-gate"]
fn pending_mail_reads_the_zone_from_the_saved_locale_else_utc() {
    let f = Fixture::new();
    f.cache("tz", "Zone");
    let cases = [
        (
            json!({"region":"en-US","timezone":"America/Los_Angeles","dateFormat":"12"}),
            "2026-01-01",
        ),
        (
            json!({"region":"en-US","timezone":"america/los_angeles","dateFormat":"24"}),
            "2026-01-01",
        ),
        (json!("America/Los_Angeles"), "2026-01-01"),
        (
            json!({"region":"en-US","timezone":"Mars/Olympus_Mons"}),
            "2026-01-02",
        ),
        (
            json!({"region":"en-US","timezone":"posix/America/Los_Angeles"}),
            "2026-01-02",
        ),
        (json!({"region":"en-US","timezone":7}), "2026-01-02"),
        (json!({"region":"en-US"}), "2026-01-02"),
        (json!("Mars/Olympus_Mons"), "2026-01-02"),
        (json!(""), "2026-01-02"),
        (json!(null), "2026-01-02"),
    ];
    for (locale, day) in cases {
        assert_eq!(
            received_day_with_locale(&f, locale.clone()),
            day,
            "locale {locale}"
        );
    }
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_stored_result_leaves_the_pending_list_and_failures_stop_at_five() {
    let f = Fixture::new();
    let id = f.cache("e2", "Result")["id"].as_str().unwrap().to_string();
    let other = f.cache("e3", "Failing")["id"].as_str().unwrap().to_string();
    let has = |b: &Value, id: &str| {
        b["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == id)
    };
    assert!(has(&pending(&f, f.a), &id));
    f.call(
        f.a,
        "set",
        "email.understand",
        json!({"action":"result","id":id,"summary":"A summary",
        "signals":{"actionability":{"category":"fyi"},"confidence":0.8}}),
    );
    assert!(!has(&pending(&f, f.a), &id));
    for n in 1..=5 {
        assert!(
            has(&pending(&f, f.a), &other),
            "still pending before failure {n}"
        );
        f.call(
            f.a,
            "set",
            "email.understand",
            json!({"action":"fail","id":other}),
        );
    }
    assert!(!has(&pending(&f, f.a), &other));
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_new_mail_revision_resets_attempts_and_the_judgement_stamp() {
    let f = Fixture::new();
    let put = |history: &str| {
        f.call(f.a, "set", "email.cache-write",
            json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"rev",
                   "fields":{"sender":"x@example.test","recipients":[],"subject":"Rev",
                             "receivedAt":"2026-01-02T00:00:00.000Z","externalMetadata":{"historyId":history}}}))
    };
    let id = put("1")["id"].as_str().unwrap().to_string();
    f.call(
        f.a,
        "set",
        "email.understand",
        json!({"action":"fail","id":id}),
    );
    f.sql(&format!(
        "UPDATE app.email_messages SET judgement_requested_at = now() WHERE id = '{id}'"
    ));
    put("1");
    let row = |col: &str| {
        f.rt.block_on(f.root.query_one(
            &format!("SELECT {col}::text FROM app.email_messages WHERE id = '{id}'"),
            &[],
        ))
        .unwrap()
        .get::<_, Option<String>>(0)
    };
    assert_eq!(row("analysis_attempts").as_deref(), Some("1"));
    assert!(row("judgement_requested_at").is_some());
    put("2");
    assert_eq!(row("analysis_attempts").as_deref(), Some("0"));
    assert!(row("judgement_requested_at").is_none());
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_person_neither_sees_nor_changes_the_mail_being_understood() {
    let f = Fixture::new();
    let id = f.cache("e4", "Private")["id"].as_str().unwrap().to_string();
    assert!(pending(&f, f.b)["messages"].as_array().unwrap().is_empty());
    let out = f.call(
        f.b,
        "set",
        "email.understand",
        json!({"action":"result","id":id,"summary":"Stolen","signals":{}}),
    );
    assert_eq!(out["changed"], 0);
    let own = pending(&f, f.a);
    assert!(own["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == id.as_str()));
}

fn signature() -> String {
    "ab".repeat(32)
}

#[test]
#[ignore = "Only through verify-gate"]
fn suppression_counts_dismissals_keeps_evidence_and_resets_only_existing_rows() {
    let f = Fixture::new();
    let sig = signature();
    f.call(
        f.a,
        "set",
        "email.suppression",
        json!({"action":"reset","signature":sig}),
    );
    assert_eq!(
        f.call(f.a, "get", "email.suppression", json!({"signatures":[sig]})),
        json!([])
    );
    f.call(
        f.a,
        "set",
        "email.suppression",
        json!({"action":"dismiss","signature":sig}),
    );
    f.call(
        f.a,
        "set",
        "email.suppression",
        json!({"action":"dismiss","signature":sig}),
    );
    f.call(
        f.a,
        "set",
        "email.suppression",
        json!({"action":"deadline","signature":sig,"key":"d1"}),
    );
    f.call(
        f.a,
        "set",
        "email.suppression",
        json!({"action":"context","signature":sig,"key":"c1"}),
    );
    let rows = f.call(f.a, "get", "email.suppression", json!({"signatures":[sig]}));
    assert_eq!(rows[0]["dismissalCount"], 2);
    assert_eq!(rows[0]["deadlineEvidenceKeys"], json!(["d1"]));
    assert_eq!(rows[0]["contextMessageKeys"], json!(["c1"]));
    f.call(
        f.a,
        "set",
        "email.suppression",
        json!({"action":"reset","signature":sig}),
    );
    let rows = f.call(f.a, "get", "email.suppression", json!({"signatures":[sig]}));
    assert_eq!(rows[0]["dismissalCount"], 0);
    assert_eq!(rows[0]["deadlineEvidenceKeys"], json!([]));
}

#[test]
#[ignore = "Only through verify-gate"]
fn feedback_keeps_a_capped_subject_prefix_and_counts_per_domain() {
    let f = Fixture::new();
    f.call(
        f.a,
        "set",
        "email.triage-feedback",
        json!({"verdict":"accepted","actionability":"needs_reply",
        "sender":"Ann <ann@Shop.Example>","subject":"s".repeat(300)}),
    );
    f.call(
        f.a,
        "set",
        "email.triage-feedback",
        json!({"verdict":"rejected","actionability":"needs_reply","sender":"ann@shop.example"}),
    );
    let counts = f.call(f.a, "get", "email.triage-feedback", json!({}));
    assert_eq!(
        counts,
        json!([{"domain":"shop.example","accepted":1,"rejected":1}])
    );
    let len: i32 =
        f.rt.block_on(f.root.query_one(
            "SELECT max(char_length(subject_prefix)) FROM app.email_triage_feedback",
            &[],
        ))
        .unwrap()
        .get(0);
    assert_eq!(len, 120);
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_person_sees_none_of_the_suppression_or_feedback_and_the_check_has_teeth() {
    let f = Fixture::new();
    let sig = signature();
    f.call(
        f.a,
        "set",
        "email.suppression",
        json!({"action":"dismiss","signature":sig}),
    );
    f.call(
        f.a,
        "set",
        "email.triage-feedback",
        json!({"verdict":"accepted","actionability":"fyi","sender":"a@one.example"}),
    );
    let list = |actor| {
        f.call(
            actor,
            "get",
            "email.suppression",
            json!({"signatures":[sig]}),
        )
    };
    let counts = |actor| f.call(actor, "get", "email.triage-feedback", json!({}));
    assert_eq!(list(f.b), json!([]));
    assert_eq!(counts(f.b), json!([]));
    f.sql("ALTER TABLE app.email_action_suppression NO FORCE ROW LEVEL SECURITY; ALTER TABLE app.email_action_suppression DISABLE ROW LEVEL SECURITY;
           ALTER TABLE app.email_triage_feedback NO FORCE ROW LEVEL SECURITY; ALTER TABLE app.email_triage_feedback DISABLE ROW LEVEL SECURITY;");
    let leaked = (list(f.b) != json!([])) && (counts(f.b) != json!([]));
    f.sql("ALTER TABLE app.email_action_suppression ENABLE ROW LEVEL SECURITY; ALTER TABLE app.email_action_suppression FORCE ROW LEVEL SECURITY;
           ALTER TABLE app.email_triage_feedback ENABLE ROW LEVEL SECURITY; ALTER TABLE app.email_triage_feedback FORCE ROW LEVEL SECURITY;");
    assert!(
        leaked,
        "with the protection removed the second person must see the rows"
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_second_person_reads_none_of_the_mail_through_thread_and_context_reads() {
    let f = Fixture::new();
    let id = f.call(f.a, "set", "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"t-1",
               "fields":{"sender":"s@example.test","subject":"Secret thread","receivedAt":"2026-03-01T00:00:00.000Z",
                         "snippet":"secret","externalMetadata":{"threadId":"th-1"}}}))["id"].as_str().unwrap().to_string();
    f.call(f.a, "set", "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"t-2",
               "fields":{"sender":"s@example.test","subject":"Later","receivedAt":"2026-03-02T00:00:00.000Z",
                         "externalMetadata":{"threadId":"th-1"}}}));
    let accounts = json!([f.account_a.to_string()]);
    let reads = |actor: Uuid| {
        vec![
            f.call(
                actor,
                "get",
                "email.thread",
                json!({"mode":"thread","threadRef":"th-1"}),
            ),
            f.call(
                actor,
                "get",
                "email.thread",
                json!({"mode":"thread","threadRef":"t-1"}),
            ),
            f.call(
                actor,
                "get",
                "email.thread",
                json!({"mode":"newer","threads":[{"threadRef":"th-1","afterExternalId":"t-1"}]}),
            ),
            f.call(
                actor,
                "get",
                "email.recent",
                json!({"mode":"recent","accountIds":accounts,"since":"2026-01-01T00:00:00.000Z"}),
            ),
            f.call(
                actor,
                "get",
                "email.thread",
                json!({"mode":"saved","accountIds":accounts,"limit":50}),
            ),
        ]
    };
    for (i, out) in reads(f.a).iter().enumerate() {
        assert!(
            !out.as_array().unwrap().is_empty(),
            "the owner read {i} came back empty"
        );
    }
    for (i, out) in reads(f.b).iter().enumerate() {
        assert_eq!(out, &json!([]), "another person read {i} saw mail: {out}");
    }
    // A view share does let the second person see the message in the ordinary list,
    // so the empty answers above come from the owner check in these reads.
    f.sql(&format!(
        "INSERT INTO app.shares(resource_type,resource_id,owner_user_id,grantee_user_id,level) VALUES('email_message','{id}','{}','{}','view')",
        f.a, f.b
    ));
    let listed = f.call(f.b, "get", "email.messages", json!({}));
    assert_eq!(
        listed.as_array().unwrap().len(),
        1,
        "the share did not take effect: {listed}"
    );
    for (i, out) in reads(f.b).iter().enumerate() {
        assert_eq!(
            out,
            &json!([]),
            "a view share let another person read {i}: {out}"
        );
    }
}

#[test]
#[ignore = "Only through verify-gate"]
fn recent_hours_and_daily_cap_bound_understanding() {
    let f = Fixture::new();
    let recent_id = f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"rec-1",
               "fields":{"sender":"alice@example.test","recipients":["me@example.test"],"subject":"Fresh mail",
                         "receivedAt":chrono::Utc::now().to_rfc3339(),"snippet":"hi","bodyExcerpt":"hi","signals":{}}}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let old_time = (chrono::Utc::now() - chrono::Duration::hours(48)).to_rfc3339();
    f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"old-1",
               "fields":{"sender":"alice@example.test","recipients":["me@example.test"],"subject":"Old mail",
                         "receivedAt":old_time,"snippet":"old","bodyExcerpt":"old","signals":{}}}),
    );
    let batch = f.call(
        f.a,
        "get",
        "email.understand",
        json!({"limit":10,"recentHours":24,"dailyCap":200}),
    );
    let ids: Vec<&str> = batch["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert_eq!(
        ids,
        vec![recent_id.as_str()],
        "only 24h mail should be picked"
    );
}

#[test]
#[ignore = "Only through verify-gate"]
fn chat_alerts_post_once_group_bursts_and_respect_quiet_hours_and_toggle() {
    let f = Fixture::new();
    let now = chrono::Utc::now().to_rfc3339();
    // Default alert settings: alerts on, quiet hours off.
    let defaults = f.call(f.a, "get", "email.alert-settings", json!({}));
    assert_eq!(defaults["enabled"], true);
    assert_eq!(defaults["quietHours"]["enabled"], false);

    // Insert two important recent emails and one ordinary FYI email.
    let m1 = f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"imp-1",
               "fields":{"sender":"Alice <alice@example.test>","recipients":["me@example.test"],"subject":"Contract due today",
                         "receivedAt":now,"snippet":"Please sign","bodyExcerpt":"Please sign","signals":{}}}),
    )["id"].as_str().unwrap().to_string();
    let m2 = f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"imp-2",
               "fields":{"sender":"Bob <bob@example.test>","recipients":["me@example.test"],"subject":"Flight gate change",
                         "receivedAt":now,"snippet":"Gate B4","bodyExcerpt":"Gate B4","signals":{}}}),
    )["id"].as_str().unwrap().to_string();
    let m3 = f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"fyi-1",
               "fields":{"sender":"News <news@example.test>","recipients":["me@example.test"],"subject":"Weekly digest",
                         "receivedAt":now,"snippet":"Digest","bodyExcerpt":"Digest","signals":{}}}),
    )["id"].as_str().unwrap().to_string();

    f.call(
        f.a,
        "set",
        "email.understand",
        json!({"action":"result","id":m1,"summary":"Alice needs the contract signed today.",
               "signals":{"actionability":{"category":"needs_reply"},"confidence":0.92}}),
    );
    f.call(
        f.a,
        "set",
        "email.understand",
        json!({"action":"result","id":m2,"summary":"Flight moved to Gate B4.",
               "signals":{"pendingJudgement":true,"confidence":0.88}}),
    );
    f.call(
        f.a,
        "set",
        "email.understand",
        json!({"action":"result","id":m3,"summary":"Weekly digest.",
               "signals":{"actionability":{"category":"fyi"},"confidence":0.95}}),
    );

    // First alert run posts ONE grouped Main-chat message for m1 & m2 (not fyi m3).
    let posted = f.call(f.a, "set", "email.chat-alert", json!({}));
    assert_eq!(posted["outcome"], "posted");
    assert_eq!(posted["count"], 2);

    let chat_rows: Vec<(String, Value)> = f.rt.block_on(async {
        f.root
            .query(
                "SELECT body, model_metadata FROM app.chat_messages WHERE owner_user_id = $1 ORDER BY created_at",
                &[&f.a],
            )
            .await
            .unwrap()
            .into_iter()
            .map(|r| (r.get(0), r.get(1)))
            .collect()
    });
    assert_eq!(chat_rows.len(), 1);
    assert!(chat_rows[0].0.contains("Contract due today"));
    assert!(chat_rows[0].0.contains("Flight gate change"));
    assert!(!chat_rows[0].0.contains("Weekly digest"));
    assert_eq!(chat_rows[0].1["origin"]["kind"], "email_alert");

    // Conversation provenance is marked as holding outside mail content.
    let tainted: i64 = f.rt.block_on(async {
        f.root
            .query_one(
                "SELECT count(*) FROM app.chat_conversation_provenance WHERE owner_user_id = $1 AND tainted_at IS NOT NULL AND first_admission_path = 'module.email'",
                &[&f.a],
            )
            .await
            .unwrap()
            .get(0)
    });
    assert_eq!(tainted, 1);

    // Second alert run does NOT raise them again (alertedAt watermark is set).
    let second = f.call(f.a, "set", "email.chat-alert", json!({}));
    assert_eq!(second["outcome"], "none");

    // User B saw nothing in their chat.
    let b_alert = f.call(f.b, "set", "email.chat-alert", json!({}));
    assert_eq!(b_alert["outcome"], "none");

    // Now enable quiet hours covering now in UTC (explicit locale so timezone is deterministic).
    f.sql(&format!(
        "INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES('{}','locale','{{\"timezone\":\"UTC\"}}'::jsonb)
         ON CONFLICT (owner_user_id,key) DO UPDATE SET value_json = EXCLUDED.value_json",
        f.a
    ));
    let utc_now = chrono::Utc::now();
    let start = (utc_now - chrono::Duration::hours(1))
        .format("%H:%M")
        .to_string();
    let end = (utc_now + chrono::Duration::hours(2))
        .format("%H:%M")
        .to_string();
    let qh_saved = f.call(
        f.a,
        "set",
        "email.alert-settings",
        json!({"quietHours":{"enabled":true,"start":start,"end":end}}),
    );
    assert_eq!(qh_saved["quietHours"]["enabled"], true);

    let m4 = f.call(
        f.a,
        "set",
        "email.cache-write",
        json!({"action":"insert","connectorAccountId":f.account_a.to_string(),"externalId":"imp-3",
               "fields":{"sender":"Carol <carol@example.test>","recipients":["me@example.test"],"subject":"Late night alert",
                         "receivedAt":now,"snippet":"Call me","bodyExcerpt":"Call me","signals":{}}}),
    )["id"].as_str().unwrap().to_string();
    f.call(
        f.a,
        "set",
        "email.understand",
        json!({"action":"result","id":m4,"summary":"Carol asked for a call.",
               "signals":{"actionability":{"category":"needs_action"},"confidence":0.90}}),
    );

    // Quiet hours holds m4 without posting or setting alertedAt.
    let deferred = f.call(f.a, "set", "email.chat-alert", json!({}));
    assert_eq!(deferred["outcome"], "deferred");
    assert!(deferred["releaseAt"].as_str().is_some());

    // Turning email alerts OFF disables posting even when quiet hours are turned off.
    f.call(
        f.a,
        "set",
        "email.alert-settings",
        json!({"enabled":false,"quietHours":{"enabled":false}}),
    );
    let disabled = f.call(f.a, "set", "email.chat-alert", json!({}));
    assert_eq!(disabled["outcome"], "disabled");

    // Re-enabling alerts delivers the held message m4!
    f.call(f.a, "set", "email.alert-settings", json!({"enabled":true}));
    let released = f.call(f.a, "set", "email.chat-alert", json!({}));
    assert_eq!(released["outcome"], "posted");
    assert_eq!(released["count"], 1);
}
