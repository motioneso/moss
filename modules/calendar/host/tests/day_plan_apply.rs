//! The day-plan apply routes against the real database, the real installed
//! guest and the real host services, with a scripted Connectors package. This
//! is the security proof: row security keeps another account's plans and
//! operations invisible (404, nothing written) across apply, retry, recover and
//! confirm; the host-stored approval is owner-scoped so a foreign approval
//! reads as unavailable; a replayed idempotency key returns the stored result;
//! and each protection is seen failing once with row security disabled, then
//! passing again. Run only through verify-gate (see tools/gate.sh).
#[path = "support/apply_guard.rs"]
mod apply_guard;
#[path = "support/registry.rs"]
#[allow(dead_code)]
mod registry;
#[path = "support/mod.rs"]
mod support;
use apply_guard::Guard;
use moss_module_host::{
    application::{Application, Configuration},
    registry::Source,
    runtime::Ports,
};
use safety_core::secret::{Secret, SecretCipher};
use serde_json::{json, Value};
use std::sync::Arc;
use uuid::Uuid;

struct NoAi;
impl moss_module_host::ai::Intelligence for NoAi {
    fn generate(
        &self,
        _: &moss_module_host::runtime::CallScope,
        _: &moss_module_host::runtime::Request,
    ) -> anyhow::Result<Value> {
        anyhow::bail!("Calendar data has no AI")
    }
    fn embed(
        &self,
        _: &moss_module_host::runtime::CallScope,
        _: &moss_module_host::runtime::Request,
    ) -> anyhow::Result<Value> {
        anyhow::bail!("Calendar data has no embeddings")
    }
}

/// The day-plan tables and the approvals store, whose row security this proof
/// removes once each to show the assertions can detect it.
const DAY_PLAN_TABLES: [&str; 4] = [
    "app.day_plans",
    "app.day_plan_blocks",
    "app.day_plan_operations",
    "app.day_plan_operation_items",
];

#[test]
#[ignore = "Only through verify-gate"]
fn apply_retry_recover_and_confirm_are_owner_scoped_and_settle_once() {
    let f = support::Fixture::new();
    f.rt.block_on(async {
        // The gate database is shared by the calendar suites; the queue schemas
        // may already exist, and the host migrations are applied once.
        let fresh = f
            .root
            .query_one("SELECT to_regnamespace('moss_queue') IS NULL", &[])
            .await
            .unwrap()
            .get::<_, bool>(0);
        if fresh {
            f.root
                .batch_execute(moss_platform_jobs::MIGRATION)
                .await
                .unwrap();
            f.root
                .batch_execute(moss_module_host::jobs::MIGRATION)
                .await
                .unwrap();
        }
        // The host approval store the confirm route depends on; safe to repeat.
        f.root
            .batch_execute(moss_module_host::approval_port::MIGRATION)
            .await
            .unwrap();
        // The module catalog is shared through the gate database; this suite
        // installs its own packages, so it starts from an empty catalog the
        // same way a fresh database would.
        f.root
            .execute("DELETE FROM moss_modules.catalog", &[])
            .await
            .unwrap();
    });
    let dir = tempfile::tempdir().unwrap();
    let registry_folder = tempfile::tempdir().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let bytes = moss_calendar_host::package::pack(&root, &f.core()).unwrap();
    let (key, publisher, artifacts) = registry::publish_with_tasks(registry_folder.path(), &bytes);
    let database = f.db.clone();
    let stand_in = Arc::new(apply_guard::StandIn::default());
    let observing = stand_in.clone();
    let app = Application::open_extended_with(
        dir.path(),
        f.db.clone(),
        f.access(f.a),
        Configuration {
            migrations: Secret::new(std::env::var("JS48_BOOTSTRAP_URL").unwrap()),
            producer: Secret::new(std::env::var("JS48_APP_URL").unwrap()),
            cipher: Arc::new(SecretCipher::connectors(&Default::default()).unwrap()),
            intelligence: Arc::new(NoAi),
            version: "0.1.0".parse().unwrap(),
            compiled_cache: None,
            fuel_ceiling: None,
            browser_dir: None,
        },
        move |next| {
            // Calendar's own wrapper sits on the host's ports, so a call it forwards to Briefings
            // is answered below it, as the installed Briefings package would answer it.
            let below: Arc<dyn Ports> = Arc::new(Guard {
                stand_in: observing.clone(),
                next: next.clone(),
            });
            let guarded: Arc<dyn Ports> = Arc::new(moss_calendar_host::CalendarPorts::new(
                database.clone(),
                below,
            )?);
            Ok(Arc::new(Guard {
                stand_in: observing.clone(),
                next: guarded,
            }))
        },
    )
    .unwrap();
    let source = app
        .installer
        .refresh(
            &f.access(f.a),
            Source::Folder(registry_folder.path().into()),
            &key,
            &publisher,
            "calendar-test-registry",
        )
        .unwrap();
    for artifact in artifacts {
        app.installer
            .install(&f.access(f.a), &source, &artifact, true)
            .unwrap();
    }
    let call = |actor: Uuid, method: &str, path: &str, body: Value| -> Value {
        serde_json::from_str(
            &app.dispatch_extended(
                f.access(actor),
                method,
                &format!("/api/m/calendar{path}"),
                &body.to_string(),
            )
            .unwrap(),
        )
        .unwrap()
    };

    // A plan of the owner's own, drafted through the routes with one proposed
    // addition. The pending move belongs to a block the plan placed earlier,
    // so its recorded placement is seeded straight into storage, as the model
    // requires: a draft never writes placements.
    let addition_block = Uuid::new_v4();
    let move_block = Uuid::new_v4();
    let created = call(
        f.a,
        "POST",
        "/day-plans",
        json!({"date":"2026-11-10","timeZone":"UTC"}),
    );
    assert_eq!(created["status"], 200, "{created}");
    let plan = created["body"]["plan"]["id"].as_str().unwrap().to_owned();
    let addition_block: uuid::Uuid = {
        let saved = call(
            f.a,
            "PATCH",
            &format!("/day-plans/{plan}/draft"),
            json!({
                "localDay":"2026-11-10","timeZone":"UTC","expectedRevision":1,
                "blocks": [
                    {"kind": "focus", "title": "Write the chapter",
                     "pendingChange": {"kind":"add","startsAt":"2026-11-10T09:00:00Z","durationMinutes":30}},
                ]
            }),
        );
        assert_eq!(saved["status"], 200, "{saved}");
        saved["body"]["plan"]["blocks"][0]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    };
    f.rt.block_on(async {
        f.root.execute(
            "INSERT INTO app.day_plan_blocks(id,plan_id,owner_user_id,kind,title,position,actual_placement,pending_change) \
             VALUES($1,$2::uuid,$3,'focus','Recorded block',1,$4,$5)",
            &[&move_block, &plan.parse::<uuid::Uuid>().unwrap(), &f.a,
              &json!({"startsAt":"2026-11-10T11:00:00Z","durationMinutes":30,"calendarEventRef":"jap-owner-move"}),
              &json!({"kind":"move","startsAt":"2026-11-10T14:00:00Z","durationMinutes":30})],
        ).await.unwrap();
    });
    let apply_path = format!("/day-plans/{plan}/apply");
    let operation_path = |operation: &str| format!("/day-plans/{plan}/operations/{operation}");

    // Apply with an explicit selection runs the addition and gates the move.
    let first = call(
        f.a,
        "POST",
        &apply_path,
        json!({"expectedRevision":2,"idempotencyKey":"db-proof-1",
               "selectedBlockIds":[addition_block, move_block]}),
    );
    assert_eq!(first["status"], 202, "{}", first);
    let operation = first["body"]["operationId"].as_str().unwrap().to_owned();
    let approval = first["body"]["approvalId"].as_str().unwrap().to_owned();
    assert_eq!(first["body"]["status"], "confirmation-required");
    assert_eq!(
        first["body"]["changes"].as_array().unwrap().len(),
        2,
        "{}",
        first
    );
    // Nothing executed for the gated batch: zero provider writes so far.
    assert_eq!(stand_in.writes.lock().unwrap().len(), 0);
    let stored: Vec<(String, String)> = f.rt.block_on(async {
        let rows = f
            .root
            .query(
                "SELECT status FROM moss_modules.approvals WHERE id=$1 AND owner_user_id=$2",
                &[&approval.parse::<uuid::Uuid>().unwrap(), &f.a],
            )
            .await
            .unwrap();
        rows.iter()
            .map(|row| (row.get::<_, String>(0), String::new()))
            .collect()
    });
    assert_eq!(stored.len(), 1, "the approval is stored owner-scoped");
    assert_eq!(stored[0].0, "pending");

    // The stand-in provider holds the block's recorded event, so the move's
    // provenance readback can prove this plan placed it.
    stand_in.events.lock().unwrap().insert(
        "jap-owner-move".into(),
        json!({"start":"2026-11-10T11:00:00Z","end":"2026-11-10T11:30:00Z",
            "provenance":{"jarvisTool":"applyAddition","jarvisActorUserId":f.a.to_string(),
                "jarvisPlanId":plan,"jarvisBlockId":move_block.to_string(),
                "jarvisPlanRevision":"1","jarvisOperationId":"seeded"},
            "attendeeCount":0}),
    );
    // The owner confirms; the addition is created and the move patched.
    let confirmed = call(
        f.a,
        "POST",
        &format!("{}/confirm", operation_path(&operation)),
        json!({"approvalId": approval}),
    );
    assert_eq!(confirmed["status"], 200, "{confirmed}");
    assert_eq!(confirmed["body"]["status"], "completed");
    let kinds: Vec<(&str, &str)> = confirmed["body"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["outcome"].as_str().unwrap_or_default(),
                item["result"]["calendarMirror"]
                    .as_str()
                    .unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        vec![("applied", "written"), ("applied", "written")],
        "{confirmed}"
    );
    let writes = stand_in.writes.lock().unwrap();
    assert_eq!(writes.len(), 2, "one create and one patch: {writes:?}");
    assert!(writes[0].1["provenance"]["jarvisOperationId"] == json!(operation));
    assert_eq!(writes[1].1["eventRef"], "jap-owner-move");
    drop(writes);
    // The approval is confirmed now, and a replayed confirm is refused.
    let replay = call(
        f.a,
        "POST",
        &format!("{}/confirm", operation_path(&operation)),
        json!({"approvalId": approval}),
    );
    assert_eq!(replay["status"], 409, "{replay}");
    assert_eq!(
        replay["body"]["error"],
        "day plan apply approval is not available"
    );

    // A replayed idempotency key returns the stored result: the same
    // operation, the same settled outcomes, and no new provider work.
    let replayed = call(
        f.a,
        "POST",
        &apply_path,
        json!({"expectedRevision":2,"idempotencyKey":"db-proof-1",
               "selectedBlockIds":[addition_block, move_block]}),
    );
    assert_eq!(replayed["status"], 202, "{replayed}");
    assert_eq!(replayed["body"]["operationId"], json!(operation));
    assert!(
        stand_in.writes.lock().unwrap().len() == 2,
        "a replay executed again"
    );
    let recovered = call(
        f.a,
        "POST",
        &format!("{}/recover", operation_path(&operation)),
        json!({}),
    );
    assert_eq!(recovered["status"], 200, "{recovered}");
    assert_eq!(recovered["body"]["status"], "completed");
    assert!(
        stand_in.writes.lock().unwrap().len() == 2,
        "a settled recover executed again"
    );

    // Another account's plan, batch, operation and approval stay invisible.
    let foreign_plan_apply = || {
        call(
            f.b,
            "POST",
            &apply_path,
            json!({"expectedRevision":2,"idempotencyKey":"foreign-1",
                   "selectedBlockIds":[addition_block, move_block]}),
        )["status"]
            .as_u64()
            .unwrap_or(0) as u16
    };
    let foreign_retry = || {
        call(
            f.b,
            "POST",
            &format!("{}/retry", operation_path(&operation)),
            json!({"itemIds":[Uuid::new_v4()]}),
        )["status"]
            .as_u64()
            .unwrap_or(0) as u16
    };
    let foreign_recover = || {
        call(
            f.b,
            "POST",
            &format!("{}/recover", operation_path(&operation)),
            json!({}),
        )["status"]
            .as_u64()
            .unwrap_or(0) as u16
    };
    let foreign_confirm = || {
        call(
            f.b,
            "POST",
            &format!("{}/confirm", operation_path(&operation)),
            json!({"approvalId": approval}),
        )["status"]
            .as_u64()
            .unwrap_or(0) as u16
    };
    let writes_before = stand_in.writes.lock().unwrap().clone();
    assert_eq!(
        foreign_plan_apply(),
        404,
        "a foreign plan must read as missing"
    );
    assert_eq!(
        foreign_retry(),
        404,
        "a foreign operation must read as missing"
    );
    assert_eq!(
        foreign_recover(),
        404,
        "a foreign operation must read as missing"
    );
    assert_eq!(
        foreign_confirm(),
        404,
        "a foreign operation must read as missing"
    );
    // Nothing of the owner's changed and nothing reached the provider.
    assert_eq!(*stand_in.writes.lock().unwrap(), writes_before);
    let owner_items: Vec<String> = f.rt.block_on(async {
        let rows = f
            .root
            .query(
                "SELECT outcome FROM app.day_plan_operation_items WHERE operation_id=$1",
                &[&operation.parse::<uuid::Uuid>().unwrap()],
            )
            .await
            .unwrap();
        rows.iter().map(|row| row.get::<_, String>(0)).collect()
    });
    assert_eq!(owner_items, vec!["applied", "applied"]);

    // A foreign approval on the caller's own batch reads as unavailable.
    let other_plan = call(
        f.b,
        "POST",
        "/day-plans",
        json!({"date":"2026-11-10","timeZone":"UTC"}),
    );
    assert_eq!(other_plan["status"], 200, "{other_plan}");
    let other = other_plan["body"]["plan"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other_move_block = Uuid::new_v4();
    f.rt.block_on(async {
        f.root.execute(
            "INSERT INTO app.day_plan_blocks(id,plan_id,owner_user_id,kind,title,position,actual_placement,pending_change) \
             VALUES($1,$2::uuid,$3,'focus','Second account placed',1,$4,$5)",
            &[&other_move_block, &other.parse::<uuid::Uuid>().unwrap(), &f.b,
              &json!({"startsAt":"2026-11-10T11:00:00Z","durationMinutes":30,"calendarEventRef":"jap-second"}),
              &json!({"kind":"move","startsAt":"2026-11-10T15:00:00Z","durationMinutes":30})],
        ).await.unwrap();
    });
    let other_apply = call(
        f.b,
        "POST",
        &format!("/day-plans/{other}/apply"),
        json!({"expectedRevision":1,"idempotencyKey":"second-1","selectedBlockIds":[other_move_block]}),
    );
    assert_eq!(other_apply["status"], 202, "{other_apply}");
    let second_operation = other_apply["body"]["operationId"]
        .as_str()
        .unwrap()
        .to_owned();
    let foreign_approval = call(
        f.b,
        "POST",
        &format!("/day-plans/{other}/operations/{second_operation}/confirm"),
        json!({"approvalId": approval}),
    );
    assert_eq!(foreign_approval["status"], 409, "{foreign_approval}");
    assert_eq!(
        foreign_approval["body"]["error"],
        "day plan apply approval is not available"
    );
    // The second account's batch executed nothing.
    let second_items: Vec<String> = f.rt.block_on(async {
        let rows = f
            .root
            .query(
                "SELECT outcome FROM app.day_plan_operation_items WHERE operation_id=$1",
                &[&second_operation.parse::<uuid::Uuid>().unwrap()],
            )
            .await
            .unwrap();
        rows.iter().map(|row| row.get::<_, String>(0)).collect()
    });
    assert_eq!(second_items, vec!["pending"]);
    assert!(
        stand_in.writes.lock().unwrap().len() == 2,
        "a refused confirm executed something"
    );

    // Part 10 uses these same assertions with the protection present, removed,
    // and restored. Snapshot every Calendar plan/operation row, the approval
    // store and provider writes: a rejected review action must leave all unchanged.
    let review_snapshot = || {
        let rows: Vec<Value> = f.rt.block_on(async {
            let mut out = vec![];
            for table in DAY_PLAN_TABLES.into_iter().chain(["moss_modules.approvals"]) {
                let row = f.root.query_one(
                    &format!("SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY id),'[]'::jsonb) FROM {table} t"), &[]
                ).await.unwrap();
                out.push(row.get(0));
            }
            out
        });
        (
            rows,
            stand_in.writes.lock().unwrap().clone(),
            stand_in
                .context_probes
                .load(std::sync::atomic::Ordering::SeqCst),
        )
    };
    let original_items: Value = f.rt.block_on(async {
        f.root.query_one(
            "SELECT COALESCE(jsonb_agg(to_jsonb(t)), '[]'::jsonb) FROM app.day_plan_operation_items t WHERE operation_id=$1",
            &[&operation.parse::<Uuid>().unwrap()],
        ).await.unwrap().get(0)
    });
    // A header may survive a crash before its item rows are written. Foreign
    // requests must not repair that reservation. Restore the owner's exact rows
    // after each probe so the two actions and later owner flow stay independent.
    let review_items = |missing: bool| {
        f.rt.block_on(async {
        f.root.execute("DELETE FROM app.day_plan_operation_items WHERE operation_id=$1",
            &[&operation.parse::<Uuid>().unwrap()]).await.unwrap();
        if !missing {
            f.root.execute(
                "INSERT INTO app.day_plan_operation_items SELECT * FROM jsonb_populate_recordset(NULL::app.day_plan_operation_items,$1)",
                &[&original_items],
            ).await.unwrap();
        }
    })
    };
    let review_checks = |action: &str| -> (anyhow::Result<()>, anyhow::Result<()>) {
        let before = review_snapshot();
        let status = if action == "confirm" {
            foreign_confirm()
        } else {
            foreign_retry()
        };
        let after = review_snapshot();
        // Evaluate both properties even when the status is wrong. Each must be
        // seen failing independently with row security removed.
        let status_check = if status == 404 {
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Part 10 foreign {action}: expected 404, got {status}"
            ))
        };
        let effects_check = if after == before {
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Part 10 foreign {action}: Calendar rows changed={}; approvals changed={}; provider writes changed={}; Connectors probes +{}",
                before.0[..4] != after.0[..4], before.0[4] != after.0[4], before.1 != after.1,
                after.2.saturating_sub(before.2),
            ))
        };
        (status_check, effects_check)
    };
    for action in ["confirm", "retry"] {
        review_items(true);
        let (status, effects) = review_checks(action);
        review_items(false);
        status.unwrap();
        effects.unwrap();
    }

    // RED: with the day-plan row security removed, the same 404 assertions must
    // detect the leak; with the approval row security removed, the foreign
    // approval must stop reading as unavailable.
    f.rt.block_on(async {
        for table in DAY_PLAN_TABLES {
            f.root
                .execute(
                    &format!("ALTER TABLE {table} DISABLE ROW LEVEL SECURITY"),
                    &[],
                )
                .await
                .unwrap();
        }
    });
    let leaked_plan = foreign_plan_apply();
    let leaked_retry = foreign_retry();
    let leaked_recover = foreign_recover();
    let leaked_confirm = foreign_confirm();
    let review_red = ["confirm", "retry"].map(|action| {
        review_items(true);
        let checks = review_checks(action);
        review_items(false);
        checks
    });
    f.rt.block_on(async {
        for table in DAY_PLAN_TABLES {
            f.root
                .execute(
                    &format!("ALTER TABLE {table} ENABLE ROW LEVEL SECURITY"),
                    &[],
                )
                .await
                .unwrap();
            f.root
                .execute(
                    &format!("ALTER TABLE {table} FORCE ROW LEVEL SECURITY"),
                    &[],
                )
                .await
                .unwrap();
        }
    });
    assert_ne!(
        leaked_plan, 404,
        "the apply 404 must detect removed row security"
    );
    assert_ne!(
        leaked_retry, 404,
        "the retry 404 must detect removed row security"
    );
    assert_ne!(
        leaked_recover, 404,
        "the recover 404 must detect removed row security"
    );
    assert_ne!(
        leaked_confirm, 404,
        "the confirm 404 must detect removed row security"
    );
    for (action, (status, effects)) in ["confirm", "retry"].into_iter().zip(review_red) {
        let status = status.expect_err("Part 10 status must detect removed row security");
        let effects =
            effects.expect_err("Part 10 no-effects check must detect removed row security");
        assert!(status
            .to_string()
            .starts_with(&format!("Part 10 foreign {action}: expected 404")));
        assert!(
            effects.to_string().contains("Connectors probes +1"),
            "{effects}"
        );
        println!("RED {status}");
        println!("RED {effects}");
    }
    println!("RED day-plan row security: every foreign 404 detects a removed protection");

    // RED: with the approval row security removed, the foreign-approval refusal
    // must stop reading as unavailable. The probe needs a PENDING approval of
    // the owner's, so a replayed gated apply reserves one first.
    let reapply = call(
        f.a,
        "POST",
        &apply_path,
        json!({"expectedRevision":2,"idempotencyKey":"db-proof-1",
               "selectedBlockIds":[addition_block, move_block]}),
    );
    assert_eq!(reapply["status"], 202, "{reapply}");
    let pending_approval = reapply["body"]["approvalId"].as_str().unwrap().to_owned();
    assert_ne!(
        pending_approval, approval,
        "the replay reserved a fresh approval"
    );
    let foreign_pending = |approval: &str| {
        call(
            f.b,
            "POST",
            &format!("/day-plans/{other}/operations/{second_operation}/confirm"),
            json!({"approvalId": approval}),
        )
    };
    f.rt.block_on(async {
        f.root
            .execute(
                "ALTER TABLE moss_modules.approvals DISABLE ROW LEVEL SECURITY",
                &[],
            )
            .await
            .unwrap();
    });
    let leaked_approval = foreign_pending(&pending_approval);
    f.rt.block_on(async {
        f.root
            .execute(
                "ALTER TABLE moss_modules.approvals ENABLE ROW LEVEL SECURITY",
                &[],
            )
            .await
            .unwrap();
        f.root
            .execute(
                "ALTER TABLE moss_modules.approvals FORCE ROW LEVEL SECURITY",
                &[],
            )
            .await
            .unwrap();
    });
    assert_eq!(leaked_approval["status"], 409, "{leaked_approval}");
    assert_ne!(
        leaked_approval["body"]["error"], "day plan apply approval is not available",
        "the foreign-approval refusal must detect removed row security"
    );
    println!(
        "RED approvals row security: the foreign approval stops reading as unavailable without it"
    );

    // GREEN: with the protections back, every assertion holds again.
    assert_eq!(foreign_plan_apply(), 404);
    assert_eq!(foreign_retry(), 404);
    assert_eq!(foreign_recover(), 404);
    assert_eq!(foreign_confirm(), 404);
    let green = foreign_pending(&pending_approval);
    assert_eq!(green["status"], 409);
    assert_eq!(
        green["body"]["error"],
        "day plan apply approval is not available"
    );
    for action in ["confirm", "retry"] {
        review_items(true);
        let (status, effects) = review_checks(action);
        review_items(false);
        status.unwrap();
        effects.unwrap();
        println!("GREEN Part 10 foreign {action}: 404 and Calendar rows, approvals and provider writes unchanged; no Connectors probe (missing-item reservation)");
    }
    println!("GREEN row security restored: plans, operations and approvals are owner-scoped again");
    // And the owner's own flow still answers from the stored state.
    let settled = call(f.a, "GET", &operation_path(&operation), Value::Null);
    assert_eq!(settled["status"], 200, "{settled}");
    assert_eq!(settled["body"]["status"], "completed");

    // The queued apply job, through the real queue and installed guest. One
    // reserved addition per run; the stand-in provider counts every write.
    let worker = Secret::new(std::env::var("JS48_WORKER_URL").unwrap());
    let api = |actor: Uuid, name: &str, parameters: Value| -> Result<Value, String> {
        app.installer
            .call(
                "calendar",
                f.access(actor),
                "api",
                &json!({"name":name,"parameters":parameters}).to_string(),
            )
            .map(|text| serde_json::from_str(&text).unwrap())
            .map_err(|e| e.to_string())
    };
    let drain = || {
        for _ in 0..8 {
            if !matches!(app.installer.run_job(&worker), Ok(true)) {
                break;
            }
        }
    };
    // The same label always names the same run, so a later check can rebuild its batch key.
    fn run_uuid(label: &str) -> String {
        use sha2::{Digest, Sha256};
        Uuid::from_slice(&Sha256::digest(label.as_bytes())[..16])
            .unwrap()
            .to_string()
    }
    let reserve = |label: &str, day: &str| -> (String, String) {
        // A stored briefing run has a UUID id, which the plan records as its source.
        let run_id = run_uuid(label);
        let run_id = run_id.as_str();
        let signals = json!([{"type":"prep_needed","summary":"Prep for review","suggestedActions":[],
            "followThrough":{"targetRef":format!("ref-{run_id}"),"intents":[{"kind":"block_time","targetRef":format!("ref-{run_id}"),"title":"t",
            "window":{"start":format!("{day}T09:00:00.000Z"),"end":format!("{day}T09:30:00.000Z"),"durationMinutes":30}}]}}]);
        // Calendar is built as in a real install, with no injected reference adapter. The run is
        // not seeded for the Briefings lookup, because a real run is still uncommitted when the
        // reservation asks, so the lookup could not see it.
        let out = api(f.a, "reserveAutoPlan", json!({"runId":run_id,"definitionId":"job-definition","localDay":day,"timeZone":"UTC","signals":signals})).unwrap();
        let r = &out["reservation"];
        (
            r["planId"].as_str().unwrap().to_owned(),
            r["operationId"]
                .as_str()
                .expect("a reserved operation")
                .to_owned(),
        )
    };
    let writes = || stand_in.writes.lock().unwrap().len();
    let item_status = |plan: &str, operation: &str| -> Value {
        call(
            f.a,
            "GET",
            &format!("/day-plans/{plan}/operations/{operation}"),
            Value::Null,
        )["body"]
            .clone()
    };
    let baseline = writes();

    // A plan request that names a run Briefings does not know, or one another account owns, is
    // refused through the real lookup. The reservation itself needs no lookup, because its run is
    // still inside the briefing's own open transaction.
    let foreign = Uuid::new_v4().to_string();
    stand_in
        .briefing_runs
        .lock()
        .unwrap()
        .insert(foreign.clone(), f.b.to_string());
    for run in [Uuid::new_v4().to_string(), foreign] {
        let refused = api(
            f.a,
            "createPlan",
            json!({"localDay":"2031-03-09","timeZone":"UTC","sourceRunId":run}),
        );
        assert!(
            refused.is_err(),
            "a run the caller does not own was accepted: {refused:?}"
        );
    }
    let owned = run_uuid("job-owned-request");
    stand_in
        .briefing_runs
        .lock()
        .unwrap()
        .insert(owned.clone(), f.a.to_string());
    api(
        f.a,
        "createPlan",
        json!({"localDay":"2031-03-09","timeZone":"UTC","sourceRunId":owned}),
    )
    .expect("an owned run was refused");

    // Without the trusted_auto tier the queued job writes nothing.
    let (plan_c, op_c) = reserve("job-control", "2031-03-05");
    api(
        f.a,
        "dispatchDayPlanApply",
        json!({"planId":plan_c,"operationId":op_c,"briefingRunId":Uuid::new_v4().to_string()}),
    )
    .unwrap();
    drain();
    assert_eq!(
        writes(),
        baseline,
        "an automatic job wrote without trusted_auto"
    );
    let denied = item_status(&plan_c, &op_c);
    assert_eq!(
        denied["denial"]["remediationRef"],
        json!("calendar.automatic_planning_policy"),
        "{denied}"
    );
    assert_eq!(
        denied["items"][0]["result"]["reason"],
        json!("access-denied"),
        "{denied}"
    );
    println!("GREEN apply job without trusted_auto: job ran, zero provider writes, item recorded as denied");

    // Both accounts hold trusted_auto from here, so only row security can
    // stop the foreign account.
    for actor in [f.a, f.b] {
        let saved = call(
            actor,
            "PATCH",
            "/briefing-settings",
            json!({"timeBlockMode":"auto"}),
        );
        assert_eq!(saved["status"], 200, "{saved}");
    }
    // RED: with day-plan row security removed, the same foreign job must write,
    // which shows the zero-write assertion below can detect the leak.
    let (plan_r, op_r) = reserve("job-red", "2031-03-08");
    let toggle = |sql: &[&str]| {
        f.rt.block_on(async {
            for table in DAY_PLAN_TABLES {
                for verb in sql {
                    f.root
                        .execute(&format!("ALTER TABLE {table} {verb}"), &[])
                        .await
                        .unwrap();
                }
            }
        })
    };
    toggle(&["DISABLE ROW LEVEL SECURITY"]);
    api(
        f.b,
        "dispatchDayPlanApply",
        json!({"planId":plan_r,"operationId":op_r,"briefingRunId":Uuid::new_v4().to_string()}),
    )
    .unwrap();
    drain();
    toggle(&["ENABLE ROW LEVEL SECURITY", "FORCE ROW LEVEL SECURITY"]);
    let leaked = writes();
    assert_eq!(
        leaked,
        baseline + 1,
        "the foreign job must write when row security is removed"
    );
    let baseline = leaked;
    println!("RED apply job queued by a second account: without row security it wrote to the owner's calendar");
    let (plan_f, op_f) = reserve("job-foreign", "2031-03-07");
    api(
        f.b,
        "dispatchDayPlanApply",
        json!({"planId":plan_f,"operationId":op_f,"briefingRunId":Uuid::new_v4().to_string()}),
    )
    .unwrap();
    drain();
    assert_eq!(
        writes(),
        baseline,
        "another account's job wrote to the owner's calendar"
    );
    let still = api(
        f.a,
        "findUnfinishedBatch",
        json!({"planId":plan_f,"batchKey":format!("day-plan-auto:{}", run_uuid("job-foreign"))}),
    )
    .unwrap();
    assert_eq!(still["operationId"], json!(op_f));
    println!("GREEN apply job queued by a second account: zero provider writes, the owner's operation untouched");

    // The owner's job with trusted_auto writes the event once.
    let (plan_p, op_p) = reserve("job-pass", "2031-03-06");
    api(
        f.a,
        "dispatchDayPlanApply",
        json!({"planId":plan_p,"operationId":op_p,"briefingRunId":Uuid::new_v4().to_string()}),
    )
    .unwrap();
    api(
        f.a,
        "dispatchDayPlanApply",
        json!({"planId":plan_p,"operationId":op_p,"briefingRunId":Uuid::new_v4().to_string()}),
    )
    .unwrap();
    drain();
    assert_eq!(writes(), baseline + 1, "two jobs queued, still one event");
    let done = item_status(&plan_p, &op_p);
    assert_eq!(done["status"], json!("completed"), "{done}");
    let created = stand_in
        .events
        .lock()
        .unwrap()
        .values()
        .filter(|e| e["provenance"]["jarvisOperationId"] == json!(op_p))
        .count();
    assert_eq!(created, 1);
    let unfinished = api(
        f.a,
        "findUnfinishedBatch",
        json!({"planId":plan_p,"batchKey":format!("day-plan-auto:{}", run_uuid("job-pass"))}),
    )
    .unwrap();
    assert!(unfinished["operationId"].is_null(), "{unfinished}");
    println!("GREEN apply job with trusted_auto: one provider event for the reserved block, operation completed, repeat dispatch queued a second job that wrote nothing more");
}
