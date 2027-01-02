//! Database proofs for the per-person data export. Run only through scripts/run-gate.sh.
use access_context::AccessContext;
use chrono::Utc;
use moss_host_jobs::{
    enqueue_export, enqueue_now,
    export::{
        archive_path, build_archive, build_archive_with, ExportEnv, EXPORT_CLEANUP, FAILED_MESSAGE,
    },
    export_sql::QUERIES,
    export_vault::OwnedNotes,
    queue_specs, HostJobs,
};
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::Value;
use std::path::PathBuf;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

struct Person {
    id: Uuid,
    email: String,
    tag: String,
}

struct Fixture {
    root: Client,
    producer: Queue,
    worker: Queue,
    jobs: HostJobs,
    vaults: PathBuf,
    a: Person,
    b: Person,
}

async fn connect_root() -> Client {
    let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = c.await;
    });
    root
}

/// Export section, the field holding the mark, and the mark's prefix.
const ROUTER_MARKS: [(&str, &str, &str); 4] = [
    ("routingPolicies", "spaceId", "POLICY"),
    ("decisionReceipts", "taskType", "RECEIPT"),
    ("spendLedger", "externalCallId", "SPEND"),
    ("taskOutcomes", "taskType", "OUTCOME"),
];

async fn plant(root: &Client, who: &Person) {
    let id = who.id;
    let t = &who.tag;
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,$3,false)",
        &[&id, &who.email, &format!("Name {t}")],
    )
    .await
    .unwrap();
    root.execute(
        "WITH l AS (INSERT INTO app.task_lists(owner_user_id,name) VALUES($1,'List') RETURNING id) \
         INSERT INTO app.tasks(id,owner_user_id,title,list_id) SELECT gen_random_uuid(),$1,$2,l.id FROM l",
        &[&id, &format!("TASK-{t}-MARK")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.module_kv(module_id,namespace,scope,owner_user_id,key,value) VALUES('m','n','user',$1,'k',to_jsonb($2::text))",
        &[&id, &format!("KV-{t}-MARK")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.connector_accounts(id,provider_id,owner_user_id,encrypted_secret) \
         VALUES(gen_random_uuid(),(SELECT provider_id FROM app.connector_definitions ORDER BY provider_id LIMIT 1),$1,jsonb_build_object('v',$2::text))",
        &[&id, &format!("CONNSECRET-{t}")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,encrypted_credential) \
         VALUES(gen_random_uuid(),$1,(enum_range(NULL::app.ai_provider_kind))[1],$2,jsonb_build_object('v',$3::text))",
        &[&id, &format!("PROVIDER-{t}-MARK"), &format!("AICRED-{t}")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.auth_accounts(account_id,provider_id,user_id,password) VALUES($1,'credential',$2,$3)",
        &[&format!("acct-{id}"), &id, &format!("PWHASH-{t}")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.better_auth_sessions(expires_at,token,user_id) VALUES(now()+interval '1 day',$1,$2)",
        &[&format!("SESSTOKEN-{t}"), &id],
    )
    .await
    .unwrap();
    // Model router records, each carrying this person's mark.
    let (decision, route) = (Uuid::new_v4(), Uuid::new_v4());
    root.execute(
        "INSERT INTO app.ai_routing_policies(owner_user_id,space_id,max_privacy) VALUES($1,$2,'cloud')",
        &[&id, &format!("POLICY-{t}-MARK")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_decision_receipts(decision_id,owner_user_id,task_type,invocation_mode,policy_version,\
         effective_privacy_class,chosen_route_source,chosen_route_id,chosen_provider_model_id) \
         VALUES($1,$2,$3,'interactive',1,'cloud','agent_user',$4,'m')",
        &[&decision, &id, &format!("RECEIPT-{t}-MARK"), &route],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_spend_ledger(owner_user_id,route_source,route_id,estimated_usd,source,external_call_id) \
         VALUES($1,'agent_user',$2,1,'agent_runner',$3)",
        &[&id, &route, &format!("SPEND-{t}-MARK")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_task_outcomes(owner_user_id,decision_id,route_source,route_id,task_type,outcome) \
         VALUES($1,$2,'agent_user',$3,$4,'ok')",
        &[&id, &decision, &route, &format!("OUTCOME-{t}-MARK")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.ai_task_routes(owner_user_id,task_ref,space_id,decision_id) VALUES($1,$2,'s',$3)",
        &[&id, &format!("ROUTE-{t}-MARK"), &decision],
    )
    .await
    .unwrap();
    // Coordinator dispatch tables and space dispatch_mode, each carrying this person's mark.
    let main_thread = Uuid::new_v4();
    let main_turn = Uuid::new_v4();
    let dispatch_id = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.chat_threads(id,owner_user_id,title,incognito,surface,is_main,last_active_at) \
         VALUES($1,$2,'Main',false,'drawer',true,now())",
        &[&main_thread, &id],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.agent_spaces(owner_user_id,space_id,name,learn_facts,dispatch_mode) \
         VALUES($1,$2,'Space',false,'ask_first')",
        &[&id, &format!("SPACE-{t}-MARK")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.coordinator_dispatches(id,owner_user_id,main_thread_id,main_turn_id,space_id,dispatch_kind,status) \
         VALUES($1,$2,$3,$4,$5,'message','sent')",
        &[&dispatch_id, &id, &main_thread, &main_turn, &format!("DISPATCH-{t}-MARK")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.coordinator_task_state(owner_user_id,space_id,task_ref,last_status,last_activity_at,activity_hash) \
         VALUES($1,$2,'JS-1','working',now(),'hash-1')",
        &[&id, &format!("TASKSTATE-{t}-MARK")],
    )
    .await
    .unwrap();
    root.execute(
        "INSERT INTO app.coordinator_space_state(owner_user_id,space_id,offline_notice) \
         VALUES($1,$2,'none')",
        &[&id, &format!("SPACESTATE-{t}-MARK")],
    )
    .await
    .unwrap();
}

async fn fixture() -> Fixture {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let root = connect_root().await;
    root.batch_execute("SELECT pg_advisory_lock(246248)")
        .await
        .unwrap();
    let queue: bool = root
        .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    if !queue {
        root.batch_execute(moss_platform_jobs::MIGRATION)
            .await
            .unwrap();
    }
    root.batch_execute("SELECT pg_advisory_unlock(246248)")
        .await
        .unwrap();
    let mk = |n: &str| {
        let id = Uuid::new_v4();
        let tag = format!("{n}{}", &id.simple().to_string()[..8]);
        Person {
            id,
            email: format!("{tag}@example.test"),
            tag,
        }
    };
    let (a, b) = (mk("A"), mk("B"));
    plant(&root, &a).await;
    plant(&root, &b).await;
    let producer = Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs())
        .await
        .unwrap();
    let worker = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
        .await
        .unwrap();
    let db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
        .await
        .unwrap();
    let auth = Database::connect(&env("JS48_AUTH_URL"), 2, RuntimeRole::Auth)
        .await
        .unwrap();
    let vaults = std::env::temp_dir().join(format!("js484-vaults-{}", Uuid::new_v4()));
    let export = Some(ExportEnv {
        auth,
        vaults_dir: vaults.clone(),
    });
    Fixture {
        root,
        producer,
        worker,
        jobs: HostJobs {
            db,
            ai_env: None,
            queue: None,
            export,
            model: None,
            release: None,
            proactive: Default::default(),
            archive: None,
            voice: None,
            reads: None,
            digest: None,
        },
        vaults,
        a,
        b,
    }
}

impl Fixture {
    async fn new_job(&self, owner: Uuid) -> Uuid {
        self.root
            .query_one(
                "INSERT INTO app.data_export_jobs(owner_user_id) VALUES($1) RETURNING id",
                &[&owner],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn status(&self, job: Uuid) -> (String, Option<String>) {
        let r = self
            .root
            .query_one(
                "SELECT status, error_message FROM app.data_export_jobs WHERE id=$1",
                &[&job],
            )
            .await
            .unwrap();
        (r.get(0), r.get(1))
    }

    /// Drains the worker until the owner's queued job of this kind has finished.
    async fn drain(&self, owner: Uuid, queue: &str) {
        for _ in 0..60 {
            self.worker.run_one(&self.jobs).await.unwrap();
            let state: String = self
                .root
                .query_one(
                    "SELECT state FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue=$2 ORDER BY run_at DESC LIMIT 1",
                    &[&owner, &queue],
                )
                .await
                .unwrap()
                .get(0);
            if state == "completed" || state == "failed" {
                return;
            }
        }
        panic!("job never finished");
    }

    async fn build(&self, owner: Uuid) -> Uuid {
        let job = self.new_job(owner).await;
        enqueue_export(&self.producer, owner, job).await.unwrap();
        self.drain(owner, "export.build").await;
        job
    }

    fn file(&self, owner: Uuid, job: Uuid, format: &str) -> PathBuf {
        self.vaults
            .join(owner.to_string())
            .join(archive_path(job, format))
    }

    /// The archive as the person would download it, read through a worker-role session.
    async fn archive_as_worker(&self, queries: &[(&str, &str)], owner: Uuid) -> String {
        let auth = Database::connect(&env("JS48_AUTH_URL"), 1, RuntimeRole::Auth)
            .await
            .unwrap();
        let auth = auth.auth_client().await.unwrap();
        let cx = DataContext::open(&self.jobs.db, &AccessContext::new(owner, Uuid::new_v4()))
            .await
            .unwrap();
        let text = build_archive_with(
            queries,
            cx.db(),
            &auth,
            owner,
            Utc::now(),
            &OwnedNotes::unavailable(),
        )
        .await
        .unwrap();
        cx.commit().await.unwrap();
        text
    }
}

fn without_owner_filter(name: &str) -> Vec<(&'static str, String)> {
    QUERIES
        .iter()
        .map(|(n, q)| {
            if *n == name {
                let stripped = q.replace("owner_user_id = $1::uuid", "true");
                assert_ne!(&stripped, q, "the filter to strip is not in {name}");
                (*n, stripped)
            } else {
                (*n, (*q).to_owned())
            }
        })
        .collect()
}

fn borrowed<'a>(v: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    v.iter().map(|(n, q)| (*n, q.as_str())).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn build_writes_the_owners_archive_and_nothing_of_anyone_else_or_any_secret() {
    let f = fixture().await;
    // Two private notes for the owner, one for the second person, and files that must stay out.
    for (who, path, body) in [
        (f.a.id, "notes/first.md", "# First\nA-NOTE-ONE\n"),
        (f.a.id, "journal/second.md", "Second \u{e9} A-NOTE-TWO"),
        (f.a.id, "exports/old.md", "A-EXPORT-ARTIFACT"),
        (f.a.id, "picture.png", "A-NOT-MARKDOWN"),
        (f.b.id, "notes/theirs.md", "B-SECRET-NOTE"),
    ] {
        let full = f.vaults.join(who.to_string()).join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, body).unwrap();
    }
    let job = f.build(f.a.id).await;
    let (status, error) = f.status(job).await;
    assert_eq!((status.as_str(), error), ("ready", None));
    let hours: f64 = f
        .root
        .query_one("SELECT (extract(epoch FROM expires_at - completed_at)/3600)::float8 FROM app.data_export_jobs WHERE id=$1", &[&job])
        .await
        .unwrap()
        .get(0);
    assert!((hours - 24.0).abs() < 0.01, "kept {hours} hours");

    let text = std::fs::read_to_string(f.file(f.a.id, job, "json")).unwrap();
    assert!(
        text.starts_with("{\n  \"format\": \"jarvis-archive/v1\",\n  \"exportedAt\": \""),
        "{}",
        &text[..80]
    );
    let archive: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(archive["userId"], f.a.id.to_string());

    // The owner's own rows from several modules are there.
    let tag = &f.a.tag;
    assert_eq!(
        archive["sections"]["tasks"][0]["title"],
        format!("TASK-{tag}-MARK")
    );
    assert_eq!(
        archive["sections"]["ai_metadata"]["providers"][0]["displayName"],
        format!("PROVIDER-{tag}-MARK")
    );
    for (section, field, mark) in ROUTER_MARKS {
        assert_eq!(
            archive["sections"]["ai_metadata"][section][0][field],
            format!("{mark}-{tag}-MARK"),
            "{section}"
        );
    }
    assert_eq!(
        archive["sections"]["agents"]["spaces"][0]["spaceId"],
        format!("SPACE-{tag}-MARK")
    );
    assert_eq!(
        archive["sections"]["agents"]["spaces"][0]["dispatchMode"],
        "ask_first"
    );
    assert_eq!(
        archive["sections"]["agents"]["coordinatorDispatches"][0]["spaceId"],
        format!("DISPATCH-{tag}-MARK")
    );
    assert_eq!(
        archive["sections"]["agents"]["coordinatorTaskState"][0]["spaceId"],
        format!("TASKSTATE-{tag}-MARK")
    );
    assert_eq!(
        archive["sections"]["agents"]["coordinatorSpaceState"][0]["spaceId"],
        format!("SPACESTATE-{tag}-MARK")
    );
    assert_eq!(
        archive["sections"]["module_kv"][0]["value"],
        format!("KV-{tag}-MARK")
    );
    assert_eq!(archive["sections"]["profile"]["user"]["email"], f.a.email);
    assert_eq!(
        archive["sections"]["profile"]["authAccounts"][0]["hasPassword"],
        true
    );
    assert_eq!(
        archive["sections"]["connector_metadata"][0]["hasSecret"],
        true
    );

    // Nothing of the second person, anywhere in the text.
    let other = &f.b;
    for needle in [other.id.to_string(), other.email.clone(), other.tag.clone()] {
        assert!(
            !text.contains(&needle),
            "second person's {needle} is in the export"
        );
    }
    // No secret of the owner either: sealed connector and AI values, password hash, session token.
    for secret in ["CONNSECRET-", "AICRED-", "PWHASH-", "SESSTOKEN-"] {
        assert!(!text.contains(secret), "{secret} is in the export");
    }
    // Note contents are base64 in the archive, so the second person's note is looked for in
    // the decoded bytes as well as the text.
    use base64::{engine::general_purpose::STANDARD, Engine};
    use sha2::{Digest, Sha256};
    let files = archive["sections"]["vault_files"].as_array().unwrap();
    for file in files {
        let decoded =
            String::from_utf8(STANDARD.decode(file["content"].as_str().unwrap()).unwrap()).unwrap();
        assert!(
            !decoded.contains("B-SECRET-NOTE"),
            "second person's note is in the export"
        );
    }
    assert!(
        !text.contains("theirs.md"),
        "second person's note path is in the export"
    );

    // The owner's notes are there, in path order, with matching bytes and checksums.
    let paths: Vec<&str> = files.iter().map(|x| x["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["journal/second.md", "notes/first.md"]);
    for file in files {
        let on_disk = std::fs::read(
            f.vaults
                .join(f.a.id.to_string())
                .join(file["path"].as_str().unwrap()),
        )
        .unwrap();
        assert_eq!(
            STANDARD.decode(file["content"].as_str().unwrap()).unwrap(),
            on_disk
        );
        assert_eq!(file["byteLength"], on_disk.len());
        assert_eq!(file["sha256"], format!("{:x}", Sha256::digest(&on_disk)));
        assert_eq!(file["encoding"], "base64");
    }
    let manifest = &archive["manifest"]["vaultFiles"];
    assert_eq!(manifest["status"], "complete");
    assert_eq!(manifest["complete"], true);
    assert_eq!(manifest["eligibleFileCount"], 2);
    assert_eq!(manifest["includedCount"], 2);
    assert_eq!(
        manifest["excludedFiles"],
        serde_json::json!([{"path": "exports/old.md", "reason": "non-note-storage"}, {"path": "picture.png", "reason": "not-markdown"}])
    );
}

/// The same checks can fail: each break below puts the thing the main test looks for into the
/// archive, so a green main test means something.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn the_isolation_and_secret_checks_fail_when_a_guard_is_removed() {
    let f = fixture().await;
    let b_task = format!("TASK-{}-MARK", f.b.tag);

    // Owner filter removed from the tasks query. Row security alone still holds the line...
    let broken = without_owner_filter("tasks");
    let text = f.archive_as_worker(&borrowed(&broken), f.a.id).await;
    assert!(
        !text.contains(&b_task),
        "row security should still hide the second person"
    );
    // ...and with row security out of the way too, the second person's row shows up.
    let auth = Database::connect(&env("JS48_AUTH_URL"), 1, RuntimeRole::Auth)
        .await
        .unwrap()
        .auth_client()
        .await
        .unwrap();
    let text = build_archive_with(
        &borrowed(&broken),
        &f.root,
        &auth,
        f.a.id,
        Utc::now(),
        &OwnedNotes::unavailable(),
    )
    .await
    .unwrap();
    assert!(
        text.contains(&b_task),
        "control: without both guards the second person's task must appear"
    );

    // Each router and coordinator query needs its owner filter whenever row security is not in force.
    for (query, mark) in [
        ("aiRoutingPolicies", "POLICY"),
        ("aiDecisionReceipts", "RECEIPT"),
        ("aiSpendLedger", "SPEND"),
        ("aiTaskOutcomes", "OUTCOME"),
        ("aiTaskRoutes", "ROUTE"),
        ("agentSpaces", "SPACE"),
        ("coordinatorDispatches", "DISPATCH"),
        ("coordinatorTaskState", "TASKSTATE"),
        ("coordinatorSpaceState", "SPACESTATE"),
    ] {
        let theirs = format!("{mark}-{}-MARK", f.b.tag);
        let broken = without_owner_filter(query);
        let text = f.archive_as_worker(&borrowed(&broken), f.a.id).await;
        assert!(!text.contains(&theirs), "row security should hide {query}");
        let text = build_archive_with(
            &borrowed(&broken),
            &f.root,
            &auth,
            f.a.id,
            Utc::now(),
            &OwnedNotes::unavailable(),
        )
        .await
        .unwrap();
        assert!(text.contains(&theirs), "control: {query} must leak");
    }

    // Another person's vault read into this person's archive shows up in the decoded bytes.
    let lent = {
        let vaults = vault::Vaults::create(&f.vaults).unwrap();
        let theirs =
            vault::VaultContext::for_access(&vaults, &AccessContext::new(f.b.id, Uuid::new_v4()))
                .unwrap();
        theirs.create_dir("notes").unwrap();
        theirs.write("notes/theirs.md", b"B-SECRET-NOTE").unwrap();
        moss_host_jobs::export_vault::collect_owned_markdown(&theirs)
    };
    let text = build_archive_with(QUERIES, &f.root, &auth, f.a.id, Utc::now(), &lent)
        .await
        .unwrap();
    let archive: Value = serde_json::from_str(&text).unwrap();
    let leaked = archive["sections"]["vault_files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|file| {
            use base64::{engine::general_purpose::STANDARD, Engine};
            String::from_utf8(STANDARD.decode(file["content"].as_str().unwrap()).unwrap())
                .unwrap()
                .contains("B-SECRET-NOTE")
        });
    assert!(
        leaked,
        "control: a lent vault must trip the decoded-content check"
    );

    // A secret column added back to a query shows up in the text.
    let leaky: Vec<(&str, String)> = QUERIES
        .iter()
        .map(|(n, q)| match *n {
            "connectorAccounts" => (
                *n,
                q.replacen("SELECT", "SELECT encrypted_secret::text AS leaked,", 1),
            ),
            "authAccounts" => (*n, q.replacen("SELECT", "SELECT password AS leaked,", 1)),
            "betterAuthSessions" => (*n, q.replacen("SELECT", "SELECT token AS leaked,", 1)),
            "aiProviderConfigs" => (
                *n,
                q.replacen("SELECT", "SELECT encrypted_credential::text AS leaked,", 1),
            ),
            _ => (*n, (*q).to_owned()),
        })
        .collect();
    let text = f.archive_as_worker(&borrowed(&leaky), f.a.id).await;
    for secret in ["CONNSECRET-", "AICRED-", "PWHASH-", "SESSTOKEN-"] {
        assert!(
            text.contains(secret),
            "control: {secret} should appear once its column is selected"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn the_real_queries_all_run_as_the_worker_role() {
    let f = fixture().await;
    let text = f.archive_as_worker(QUERIES, f.a.id).await;
    let archive: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(archive["sections"].as_object().unwrap().len(), 27);
    assert!(archive["sections"]["approved_devices"].is_array());
    assert!(archive["sections"]["agents"]["actions"].is_array());
    assert!(archive["sections"]["agents"]["spaces"].is_array());
    assert!(archive["sections"]["agents"]["threads"].is_array());
    assert!(archive["sections"]["agents"]["messageSources"].is_array());
    assert!(archive["sections"]["agents"]["importRuns"].is_array());
    assert!(archive["sections"]["agents"]["importedNotes"].is_array());
    assert!(archive["sections"]["agents"]["links"].is_array());
    assert!(archive["sections"]["agents"]["coordinatorDispatches"].is_array());
    assert!(archive["sections"]["agents"]["coordinatorTaskState"].is_array());
    assert!(archive["sections"]["agents"]["coordinatorSpaceState"].is_array());
    let again = f.archive_as_worker(QUERIES, f.a.id).await;
    assert_eq!(text.len() > 1000, again.len() > 1000);
    let _ = build_archive;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_build_that_cannot_store_its_file_marks_the_job_failed_with_a_fixed_message() {
    let mut f = fixture().await;
    let blocker = std::env::temp_dir().join(format!("js484-file-{}", Uuid::new_v4()));
    std::fs::write(&blocker, "x").unwrap();
    let auth = Database::connect(&env("JS48_AUTH_URL"), 1, RuntimeRole::Auth)
        .await
        .unwrap();
    f.jobs.export = Some(ExportEnv {
        auth,
        vaults_dir: blocker.clone(),
    });
    let job = f.build(f.a.id).await;
    let (status, error) = f.status(job).await;
    assert_eq!(status, "failed");
    assert_eq!(error.as_deref(), Some(FAILED_MESSAGE));
    std::fs::remove_file(blocker).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_job_that_belongs_to_someone_else_is_not_built() {
    let f = fixture().await;
    let theirs = f.new_job(f.b.id).await;
    enqueue_export(&f.producer, f.a.id, theirs).await.unwrap();
    f.drain(f.a.id, "export.build").await;
    assert_eq!(f.status(theirs).await.0, "pending");
    assert!(!f.file(f.a.id, theirs, "json").exists());
    assert!(!f.file(f.b.id, theirs, "json").exists());
}

async fn expired_job_with_file(f: &Fixture, owner: Uuid, past: bool) -> Uuid {
    let job = f.new_job(owner).await;
    let shift = if past { "-1 hour" } else { "1 hour" };
    f.root
        .execute(
            "UPDATE app.data_export_jobs SET status='ready', completed_at=now(), expires_at=now()+$2::text::interval WHERE id=$1",
            &[&job, &shift],
        )
        .await
        .unwrap();
    let path = f.file(owner, job, "json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{}").unwrap();
    job
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn cleanup_removes_only_the_owners_expired_files() {
    let f = fixture().await;
    let old = expired_job_with_file(&f, f.a.id, true).await;
    let fresh = expired_job_with_file(&f, f.a.id, false).await;
    let theirs = expired_job_with_file(&f, f.b.id, true).await;

    enqueue_now(&f.producer, f.a.id, EXPORT_CLEANUP)
        .await
        .unwrap();
    f.drain(f.a.id, EXPORT_CLEANUP).await;

    assert_eq!(f.status(old).await.0, "expired");
    assert!(!f.file(f.a.id, old, "json").exists());
    assert_eq!(f.status(fresh).await.0, "ready");
    assert!(f.file(f.a.id, fresh, "json").exists());
    assert_eq!(
        f.status(theirs).await.0,
        "ready",
        "another person's export is not this owner's to clean"
    );
    assert!(f.file(f.b.id, theirs, "json").exists());
}

/// A cleanup that looks in the wrong folder still marks the row expired but leaves the file,
/// so the file check in the test above fails on it.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn the_cleanup_check_fails_when_the_handler_is_broken() {
    let mut f = fixture().await;
    let old = expired_job_with_file(&f, f.a.id, true).await;
    let auth = Database::connect(&env("JS48_AUTH_URL"), 1, RuntimeRole::Auth)
        .await
        .unwrap();
    f.jobs.export = Some(ExportEnv {
        auth,
        vaults_dir: std::env::temp_dir().join(format!("js484-elsewhere-{}", Uuid::new_v4())),
    });
    enqueue_now(&f.producer, f.a.id, EXPORT_CLEANUP)
        .await
        .unwrap();
    f.drain(f.a.id, EXPORT_CLEANUP).await;
    assert!(
        f.file(f.a.id, old, "json").exists(),
        "control: a broken cleanup leaves the file behind"
    );
}
