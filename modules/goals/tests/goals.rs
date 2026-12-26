mod common;
use common::{Fake, A, B};
use serde_json::{json, Value};

fn create(f: &Fake, title: &str) -> (u16, Value) {
    f.route(
        "POST",
        "/goals",
        &[],
        json!({"title":title,"desiredOutcome":"Done well"}),
    )
}

#[test]
fn create_list_get_change_close_and_evidence() {
    let f = Fake::new();
    let (status, goal) = create(&f, "Ship the port");
    assert_eq!(status, 201, "{goal}");
    assert_eq!(goal["status"], "active");
    assert_eq!(goal["priority"], 3);
    assert_eq!(goal["reviewCadence"], "weekly");
    let id = goal["id"].as_str().unwrap().to_owned();

    let (status, evidence) = f.route("POST", "/goals/:id/evidence", &[("id", &id)],
        json!({"evidenceKind":"progress","sourceKind":"manual","sourceLabel":"Note","summary":"Halfway"}));
    assert_eq!(status, 201, "{evidence}");
    assert_eq!(evidence["goalId"], id);

    let (status, list) = f.route("GET", "/goals", &[], json!(null));
    assert_eq!(status, 200);
    assert_eq!(list.as_array().unwrap().len(), 1);

    let (status, changed) = f.route(
        "PATCH",
        "/goals/:id",
        &[("id", &id)],
        json!({"status":"completed"}),
    );
    assert_eq!(status, 200, "{changed}");
    assert_eq!(changed["status"], "completed");

    // A closed goal refuses new evidence.
    let (status, refused) = f.route("POST", "/goals/:id/evidence", &[("id", &id)],
        json!({"evidenceKind":"progress","sourceKind":"manual","sourceLabel":"Note","summary":"Late"}));
    assert_eq!(status, 409, "{refused}");
}

#[test]
fn validation_and_missing_goals_match_the_old_answers() {
    let f = Fake::new();
    assert_eq!(
        f.route("POST", "/goals", &[], json!({"desiredOutcome":"x"}))
            .0,
        400
    );
    assert_eq!(
        f.route(
            "POST",
            "/goals",
            &[],
            json!({"title":"","desiredOutcome":"x"})
        )
        .0,
        400
    );
    assert_eq!(
        f.route(
            "POST",
            "/goals",
            &[],
            json!({"title":"t","desiredOutcome":"x","priority":9})
        )
        .0,
        400
    );
    assert_eq!(
        f.route(
            "POST",
            "/goals",
            &[],
            json!({"title":"t","desiredOutcome":"x","reviewCadence":"yearly"})
        )
        .0,
        400
    );
    let missing = "99999999-9999-4999-8999-999999999999";
    assert_eq!(
        f.route("GET", "/goals/:id", &[("id", missing)], json!(null)),
        (404, json!({"error":"Goal not found"}))
    );
    assert_eq!(
        f.route("GET", "/goals/:id", &[("id", "nope")], json!(null))
            .0,
        400
    );
    assert_eq!(f.route("GET", "/nope", &[], json!(null)).0, 404);
}

#[test]
fn a_second_person_sees_none_of_it() {
    let f = Fake::new();
    let (_, goal) = create(&f, "Private goal");
    let id = goal["id"].as_str().unwrap().to_owned();
    f.as_actor(B);
    assert_eq!(f.route("GET", "/goals", &[], json!(null)).1, json!([]));
    assert_eq!(
        f.route("GET", "/goals/:id", &[("id", &id)], json!(null)).0,
        404
    );
    assert_eq!(
        f.route(
            "PATCH",
            "/goals/:id",
            &[("id", &id)],
            json!({"title":"Stolen"})
        )
        .0,
        500
    );
    f.as_actor(A);
    assert_eq!(
        f.route("GET", "/goals/:id", &[("id", &id)], json!(null)).1["title"],
        "Private goal"
    );
}

#[test]
fn clearing_a_field_and_keeping_it_when_omitted() {
    let f = Fake::new();
    let (_, goal) = f.route(
        "POST",
        "/goals",
        &[],
        json!({"title":"t","desiredOutcome":"x","targetAt":"2030-01-01T00:00:00.000Z"}),
    );
    let id = goal["id"].as_str().unwrap().to_owned();
    let (_, kept) = f.route(
        "PATCH",
        "/goals/:id",
        &[("id", &id)],
        json!({"blockerSummary":"blocked"}),
    );
    assert_eq!(kept["targetAt"], "2030-01-01T00:00:00.000Z");
    let (_, cleared) = f.route(
        "PATCH",
        "/goals/:id",
        &[("id", &id)],
        json!({"targetAt":null,"blockerSummary":null}),
    );
    assert_eq!(cleared["targetAt"], Value::Null);
    assert_eq!(cleared["blockerSummary"], "");
}

fn tool(f: &Fake, name: &str, parameters: Value) -> Value {
    let result = moss_goals_module::handle(
        f,
        "tool",
        &json!({"tool":name,"parameters":parameters}).to_string(),
    )
    .unwrap();
    serde_json::from_str(&result).unwrap()
}

#[test]
fn tools_share_route_writes_and_get_only_ten_newest_evidence_summaries() {
    let f = Fake::new();
    let created = tool(
        &f,
        "goals.create",
        json!({"title":"Ship","desiredOutcome":"Done"}),
    );
    let id = created["data"]["id"].as_str().unwrap();
    let mut saved = created["data"].clone();
    let receipt = saved.as_object_mut().unwrap().remove("changed").unwrap();
    assert_eq!(
        receipt,
        json!([
            {"label":"Title","before":"None","after":"Ship"},
            {"label":"Desired outcome","before":"None","after":"Done"}
        ])
    );
    assert_eq!(
        f.route("GET", "/goals/:id", &[("id", id)], Value::Null).1,
        saved
    );
    for n in 0..12 {
        let evidence = tool(
            &f,
            "goals.addEvidence",
            json!({"goalId":id,"evidenceKind":"progress","sourceKind":"manual","sourceLabel":"Note","summary":format!("Step {n}")}),
        );
        assert_eq!(evidence["data"]["goalId"], id);
    }
    let read = tool(&f, "goals.get", json!({"goalId":id}));
    let evidence = read["data"]["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 10);
    assert_eq!(
        evidence[0],
        json!({"evidenceKind":"progress","sourceLabel":"Note","summary":"Step 11"})
    );
    assert_eq!(evidence[9]["summary"], "Step 2");
    let changed = tool(
        &f,
        "goals.update",
        json!({"goalId":id,"status":"completed"}),
    );
    assert_eq!(changed["data"]["status"], "completed");
    assert_eq!(
        tool(&f, "goals.list", json!({}))["data"]["items"],
        f.route("GET", "/goals", &[], Value::Null).1
    );
    assert_eq!(
        tool(
            &f,
            "goals.addEvidence",
            json!({"goalId":id,"evidenceKind":"progress","sourceKind":"manual","sourceLabel":"Note","summary":"Late"})
        )["data"]["error"],
        "Goal is closed"
    );
    f.as_actor(B);
    assert_eq!(
        tool(&f, "goals.list", json!({})),
        json!({"data":{"items":[]}})
    );
    assert_eq!(
        tool(&f, "goals.get", json!({"goalId":id})),
        json!({"data":{"error":"Goal not found"}})
    );
}

#[test]
fn today_filters_all_non_active_states_without_changing_priority_order() {
    let f = Fake::new();
    assert_eq!(
        f.route("GET", "/goals/today", &[], Value::Null),
        (200, json!([]))
    );
    for (n, state) in [
        "active",
        "paused",
        "blocked",
        "completed",
        "archived",
        "active",
    ]
    .iter()
    .enumerate()
    {
        let (_, goal) = f.route(
            "POST",
            "/goals",
            &[],
            json!({"title":state,"desiredOutcome":"Done","priority":if n == 0 {5} else {3}}),
        );
        f.route(
            "PATCH",
            "/goals/:id",
            &[("id", goal["id"].as_str().unwrap())],
            json!({"status":state}),
        );
    }
    let active = f.route("GET", "/goals/today", &[], Value::Null).1;
    assert_eq!(active.as_array().unwrap().len(), 2);
    assert_eq!(active[0]["priority"], 5);
    assert_eq!(active[1]["priority"], 3);
    f.as_actor(B);
    assert_eq!(
        f.route("GET", "/goals/today", &[], Value::Null).1,
        json!([])
    );
}

#[test]
fn tool_validation_and_errors_do_not_echo_private_input_or_host_failures() {
    let f = Fake::new();
    let mark = "TOOL-PRIVATE-MARKER";
    for input in [
        json!({"title":mark,"desiredOutcome":"x","priority":"5"}),
        json!({"title":mark,"desiredOutcome":"x","ownerUserId":B}),
    ] {
        assert_eq!(
            tool(&f, "goals.create", input),
            json!({"data":{"error":"Invalid Goals tool input"}})
        );
    }
    *f.db_failure.borrow_mut() = Some(mark.into());
    let result = moss_goals_module::handle(
        &f,
        "tool",
        &json!({"tool":"goals.list","parameters":{}}).to_string(),
    );
    assert!(!result.unwrap_err().to_string().contains(mark));
    let response = f.route(
        "POST",
        "/goals/tools/run",
        &[],
        json!({"tool":"goals.create","parameters":{"title":mark,"desiredOutcome":"x"}}),
    );
    assert_eq!(
        response,
        (
            403,
            json!({"error":"Goal tool unavailable or approval required"})
        )
    );
    assert_eq!(f.calls.borrow().last().unwrap().0, "tools");
}

#[test]
fn chat_cards_and_done_fields_use_the_saved_goal_and_proposed_values() {
    let f = Fake::new();
    let (_, goal) = create(&f, "Saved goal");
    let p = json!({"goalId":goal["id"],"title":"Changed title","priority":5});
    let card: Value = serde_json::from_str(&moss_goals_module::handle(&f,"api",&json!({"name":"prepareChatAction","parameters":{"tool":"goals.update","parameters":p}}).to_string()).unwrap()).unwrap();
    assert_eq!(card["target"], "Saved goal");
    assert_eq!(
        card["fields"],
        json!([{"label":"Title","value":"Changed title"},{"label":"Priority","value":"5"}])
    );
    let result = moss_goals_module::tools::handle(
        &f,
        serde_json::from_value(json!({"tool":"goals.update","parameters":p})).unwrap(),
    )
    .unwrap();
    assert_eq!(
        result["data"]["changed"],
        json!([{"label":"Title","before":"Saved goal","after":"Changed title"},{"label":"Priority","before":"3","after":"5"}])
    );
}

fn jobs(f: &Fake) -> Vec<Value> {
    f.calls
        .borrow()
        .iter()
        .filter(|c| c.0 == "jobs")
        .map(|c| json!([c.1, c.2, c.3]))
        .collect()
}

fn sync(f: &Fake, id: &str) -> moss_module_sdk::Result<String> {
    moss_goals_module::handle(
        f,
        "job",
        &json!({"queue":"goals-memory-sync","parameters":{"goal-id":id}}).to_string(),
    )
}

#[test]
fn change_and_evidence_each_queue_one_metadata_only_sync_and_create_queues_none() {
    let f = Fake::new();
    let (_, goal) = create(&f, "Run");
    assert!(jobs(&f).is_empty(), "the old create route queued nothing");
    let id = goal["id"].as_str().unwrap().to_owned();
    f.clock.set(f.clock.get() + 1000);
    f.route("PATCH", "/goals/:id", &[("id", &id)], json!({"priority":5}));
    f.clock.set(f.clock.get() + 1000);
    f.route(
        "POST",
        "/goals/:id/evidence",
        &[("id", &id)],
        json!({"evidenceKind":"progress","sourceKind":"manual","sourceLabel":"Note","summary":"PRIVATE-TEXT"}),
    );
    let queued = jobs(&f);
    assert_eq!(queued.len(), 2);
    for job in &queued {
        assert_eq!(job[0], "enqueue-after-commit");
        assert_eq!(job[1], "goals-memory-sync");
        assert_eq!(job[2]["params"], json!({"goal-id": id}));
        assert!(!job[2].to_string().contains("PRIVATE-TEXT"));
    }
    let keys: std::collections::BTreeSet<_> = queued
        .iter()
        .map(|j| j[2]["idempotencyKey"].to_string())
        .collect();
    assert_eq!(keys.len(), 2, "each saved version has its own key");
}

#[test]
fn the_sync_writes_one_entry_by_alias_and_stamps_the_goal() {
    let f = Fake::new();
    let (_, goal) = create(&f, "Run");
    let id = goal["id"].as_str().unwrap().to_owned();
    sync(&f, &id).unwrap();
    sync(&f, &id).unwrap();
    assert_eq!(
        f.entities.borrow().len(),
        1,
        "the second run updates the entry"
    );
    let entity = f.entities.borrow().values().next().unwrap().clone();
    assert_eq!(entity["kind"], "goal");
    assert_eq!(entity["name"], "Run");
    assert_eq!(entity["pinned"], true);
    assert_eq!(
        entity["summary"],
        "Desired Outcome: Done well\nStatus: active\nPriority: 3"
    );
    assert!(f
        .aliases
        .borrow()
        .contains_key(&format!("jarvis_goal:{id}")));
    let (_, saved) = f.route("GET", "/goals/:id", &[("id", &id)], json!(null));
    let row = f.tables.borrow()["app.moss_goals"][0].clone();
    assert_eq!(row["memory_synced_goal_updated_at"], row["updated_at"]);
    assert!(row["memory_synced_at"].is_string());
    assert!(row["memory_sync_error_class"].is_null());
    assert_eq!(saved["updatedAt"], goal["updatedAt"]);
}

#[test]
fn an_archived_goal_is_forgotten_and_a_failed_write_records_its_class() {
    let f = Fake::new();
    let (_, goal) = create(&f, "Run");
    let id = goal["id"].as_str().unwrap().to_owned();
    sync(&f, &id).unwrap();
    f.route(
        "PATCH",
        "/goals/:id",
        &[("id", &id)],
        json!({"status":"archived"}),
    );
    sync(&f, &id).unwrap();
    assert_eq!(
        f.entities.borrow().values().next().unwrap()["status"],
        "archived"
    );

    let (_, other) = create(&f, "Walk");
    let other_id = other["id"].as_str().unwrap().to_owned();
    f.memory_down.set(true);
    let error = sync(&f, &other_id).unwrap_err();
    // The host reads the code the job failed with and reports it in its own call.
    let envelope: Value = serde_json::from_str(&error.to_string()).unwrap();
    let code = envelope["mossPublicError"]["code"].as_str().unwrap();
    assert_eq!(code, "MemoryError");
    let row = f.tables.borrow()["app.moss_goals"][1].clone();
    assert!(
        row["memory_sync_error_class"].is_null(),
        "the failed attempt's own writes are gone"
    );
    let report =
        json!({"queue":"goals-memory-sync","parameters":{"goal-id":other_id},"error":code})
            .to_string();
    moss_goals_module::handle(&f, "job-failed", &report).unwrap();
    let row = f.tables.borrow()["app.moss_goals"][1].clone();
    assert_eq!(row["memory_sync_error_class"], "MemoryError");
    assert!(row["memory_synced_at"].is_null());
    let wrong =
        json!({"queue":"goals-memory-sync","parameters":{"goal-id":other_id},"error":"anything"})
            .to_string();
    assert!(moss_goals_module::handle(&f, "job-failed", &wrong).is_err());
    let host =
        json!({"queue":"goals-memory-sync","parameters":{"goal-id":other_id},"error":"HostError"})
            .to_string();
    moss_goals_module::handle(&f, "job-failed", &host).unwrap();
    assert_eq!(
        f.tables.borrow()["app.moss_goals"][1]["memory_sync_error_class"],
        "HostError"
    );
}

#[test]
fn the_hosts_failure_notice_records_the_class_with_turn_timing() {
    let f = Fake::new();
    let (_, goal) = create(&f, "Run");
    // This is the envelope emitted by module-host's work_one, including its host timing.
    let report = json!({"queue":"goals-memory-sync","parameters":{"goal-id":goal["id"]},
        "error":"MemoryError","turnStartedMicros":123456789_u64})
    .to_string();
    moss_goals_module::handle(&f, "job-failed", &report).unwrap();
    assert_eq!(
        f.tables.borrow()["app.moss_goals"][0]["memory_sync_error_class"],
        "MemoryError"
    );
    // Continue to refuse unrelated fields rather than accepting arbitrary envelopes.
    let mut unknown: Value = serde_json::from_str(&report).unwrap();
    unknown["unexpected"] = json!(true);
    assert!(moss_goals_module::handle(&f, "job-failed", &unknown.to_string()).is_err());
}

#[test]
fn a_sync_for_a_missing_goal_does_nothing_and_a_wrong_queue_is_refused() {
    let f = Fake::new();
    assert!(sync(&f, "00000000-0000-4000-8000-0000000000ff").is_ok());
    assert!(moss_goals_module::handle(
        &f,
        "job",
        &json!({"queue":"other","parameters":{"goal-id":"x"}}).to_string()
    )
    .is_err());
}
