use super::*;
use std::time::Duration;

fn record(actor: &str, turn: &str, kind: ApprovalKind, runner_id: u64) -> Record {
    Record {
        batch: false,
        id: Uuid::new_v4(),
        actor: actor.into(),
        turn: turn.into(),
        kind,
        runner_id,
        title: "t".into(),
        fields: vec![],
        target: String::new(),
        content: None,
        danger: false,
        action: None,
        expires: Instant::now() + Duration::from_secs(600),
        state: ApprovalState::Pending,
        tainted: false,
        once: false,
    }
}

fn book_with(r: Record) -> (Book, String) {
    let id = r.id.to_string();
    let mut book = Book::default();
    book.add(r);
    (book, id)
}

#[test]
fn another_account_cannot_answer_an_approval_and_sees_it_as_unknown() {
    let (mut book, id) = book_with(record("alice", "t1", ApprovalKind::Permission, 7));
    assert_eq!(
        book.decide("bob", &id, Decision::Approve),
        Err(ChatError::NotFound)
    );
    assert!(book.views("bob").is_empty());
    // The refused attempt left the record pending for its owner.
    assert_eq!(book.views("alice")[0].state, ApprovalState::Pending);
    assert_eq!(book.decide("alice", &id, Decision::Approve), Ok((7, true)));
}

#[test]
fn an_approval_is_answered_once() {
    let (mut book, id) = book_with(record("alice", "t1", ApprovalKind::Permission, 7));
    assert_eq!(book.decide("alice", &id, Decision::Reject), Ok((7, false)));
    assert_eq!(
        book.decide("alice", &id, Decision::Approve),
        Err(ChatError::Closed)
    );
    assert_eq!(book.views("alice")[0].state, ApprovalState::Declined);
}

#[test]
fn approved_permission_is_used_up_and_approved_action_waits_for_its_call() {
    let (mut book, id) = book_with(record("a", "t1", ApprovalKind::Permission, 1));
    book.decide("a", &id, Decision::Approve).unwrap();
    assert_eq!(book.views("a")[0].state, ApprovalState::Used);
    let (mut book, id) = book_with(record("a", "t1", ApprovalKind::Action, 1));
    book.decide("a", &id, Decision::Approve).unwrap();
    assert_eq!(book.views("a")[0].state, ApprovalState::Approved);
}

#[test]
fn no_approval_outlives_its_turn() {
    let (mut book, id) = book_with(record("a", "t1", ApprovalKind::Permission, 1));
    let (mut approved, approved_id) = book_with(record("a", "t1", ApprovalKind::Action, 2));
    approved
        .decide("a", &approved_id, Decision::Approve)
        .unwrap();
    let mut other = record("a", "t2", ApprovalKind::Permission, 3);
    other.expires = Instant::now() + Duration::from_secs(600);
    book.add(other);
    book.void_turn("t1");
    approved.void_turn("t1");
    assert_eq!(
        book.decide("a", &id, Decision::Approve),
        Err(ChatError::Closed)
    );
    assert_eq!(approved.views("a")[0].state, ApprovalState::Voided);
    // A different turn's record is untouched.
    assert_eq!(book.views("a")[1].state, ApprovalState::Pending);
}

#[test]
fn expiry_times_out_only_pending_records_past_their_deadline() {
    let mut late = record("a", "t", ApprovalKind::Permission, 1);
    late.expires = Instant::now() - Duration::from_secs(1);
    let id = late.id.to_string();
    let mut book = Book::default();
    book.add(late);
    book.add(record("a", "t", ApprovalKind::Permission, 2));
    assert_eq!(book.expire(Instant::now()), vec![1]);
    assert_eq!(book.expire(Instant::now()), Vec::<u64>::new());
    assert_eq!(
        book.decide("a", &id, Decision::Approve),
        Err(ChatError::Closed)
    );
}

#[test]
fn the_card_title_is_fixed_and_agent_text_is_a_capped_field_value() {
    let fields = permission_fields("Bash", &serde_json::json!({"command": "ls ".repeat(400)}));
    assert_eq!(fields[0].label, "Tool");
    let command = fields.iter().find(|f| f.label == "Command").unwrap();
    assert!(command.value.chars().count() <= FIELD_CAP + 1);
    assert_eq!(PERMISSION_TITLE, "Permission request");
    let secret = permission_fields(
        "Bash",
        &serde_json::json!({"command": "curl -H token=abcdefghijklmnopqrstuvwxyz0123456789 x"}),
    );
    assert!(!secret[1].value.contains("abcdefghijklmnop"));
}

#[test]
fn views_never_carry_raw_parameters() {
    let json = serde_json::to_string(
        &book_with(record("a", "t", ApprovalKind::Permission, 1))
            .0
            .views("a"),
    )
    .unwrap();
    assert!(!json.contains("runner_id") && !json.contains("input"));
}

fn action_book() -> (Book, String) {
    let mut r = record("a", "t1", ApprovalKind::Action, 8);
    r.action = Some(Action {
        module: "commitments".into(),
        tool: "commitments.accept".into(),
        parameters: serde_json::json!({"candidateId":"one"}),
        version: Some("shown-version".into()),
    });
    book_with(r)
}
#[test]
fn approved_record_binds_actor_turn_tool_and_exact_parameters_once() {
    let (mut book, id) = action_book();
    let p = serde_json::json!({"candidateId":"one"});
    assert!(book
        .consume("a", "t1", "commitments", "commitments.accept", &p)
        .is_none());
    book.decide("a", &id, Decision::Approve).unwrap();
    for (actor, turn, module, tool, params) in [
        ("b", "t1", "commitments", "commitments.accept", p.clone()),
        ("a", "t2", "commitments", "commitments.accept", p.clone()),
        ("a", "t1", "other", "commitments.accept", p.clone()),
        ("a", "t1", "commitments", "commitments.reject", p.clone()),
        (
            "a",
            "t1",
            "commitments",
            "commitments.accept",
            serde_json::json!({"candidateId":"two"}),
        ),
    ] {
        assert!(book.consume(actor, turn, module, tool, &params).is_none());
    }
    let matched = book
        .consume("a", "t1", "commitments", "commitments.accept", &p)
        .unwrap();
    assert_eq!(matched.version.as_deref(), Some("shown-version"));
    assert!(book
        .consume("a", "t1", "commitments", "commitments.accept", &p)
        .is_none());
}
#[test]
fn voided_action_cannot_be_used_in_a_later_turn() {
    let (mut book, id) = action_book();
    book.decide("a", &id, Decision::Approve).unwrap();
    book.void_turn("t1");
    assert!(book
        .consume(
            "a",
            "t1",
            "commitments",
            "commitments.accept",
            &serde_json::json!({"candidateId":"one"})
        )
        .is_none());
}

#[test]
fn a_complete_batch_record_keeps_every_value_and_binds_array_order() {
    let rows: Vec<_> = (0..60)
        .map(|n| serde_json::json!({"row":n,"note":"界".repeat(2000)}))
        .collect();
    let parameters = serde_json::json!({"rows":rows});
    let mut r = record("a", "t1", ApprovalKind::Action, 8);
    r.batch = true;
    r.fields = rows
        .iter()
        .enumerate()
        .map(|(n, row)| moss_shell_contract::CardField {
            label: format!("Row {n}"),
            value: row["note"].as_str().unwrap().to_owned(),
        })
        .collect();
    r.action = Some(Action {
        module: "finance".into(),
        tool: "finance.import.apply".into(),
        parameters: parameters.clone(),
        version: None,
    });
    let fields = r.fields.clone();
    let (mut book, id) = book_with(r);
    let view = book.views("a").remove(0);
    assert!(view.batch);
    assert_eq!(view.fields, fields);
    book.decide("a", &id, Decision::Approve).unwrap();
    let mut reordered = parameters.clone();
    reordered["rows"].as_array_mut().unwrap().swap(0, 1);
    let mut shortened = parameters.clone();
    shortened["rows"].as_array_mut().unwrap().pop();
    for changed in [reordered, shortened] {
        assert!(book
            .consume("a", "t1", "finance", "finance.import.apply", &changed)
            .is_none());
    }
    assert_eq!(
        book.consume("a", "t1", "finance", "finance.import.apply", &parameters)
            .unwrap()
            .parameters,
        parameters
    );
    assert!(book
        .consume("a", "t1", "finance", "finance.import.apply", &parameters)
        .is_none());
}

fn commitment_reject(actor: &str, turn: &str, n: usize, runner_id: u64) -> Record {
    let mut r = record(actor, turn, ApprovalKind::Action, runner_id);
    r.title = "Action request".into();
    r.target = "Commitments: Reject a commitment suggestion after the person approves.".into();
    r.fields = vec![
        moss_shell_contract::CardField {
            label: "Item".into(),
            value: format!("Follow up #{n}"),
        },
        moss_shell_contract::CardField {
            label: "Action".into(),
            value: "Reject suggestion".into(),
        },
    ];
    r.action = Some(Action {
        module: "commitments".into(),
        tool: "commitments.reject".into(),
        parameters: serde_json::json!({"candidateId": format!("cand-{n}")}),
        version: Some(format!("v-{n}")),
    });
    r
}

#[test]
fn hundred_ten_same_tool_calls_group_into_one_card_and_approving_runs_all() {
    let mut book = Book::default();
    for n in 1..=110 {
        book.add(commitment_reject("alice", "t1", n, n as u64));
    }
    let views = book.views("alice");
    assert_eq!(views.len(), 1, "110 same-tool calls must group into 1 card");
    let card = &views[0];
    assert!(card.batch);
    assert_eq!(card.title, "Clear 110 commitments");
    assert_eq!(card.items.len(), 110);
    assert_eq!(card.items[0].label, "Follow up #1");
    assert_eq!(card.items[109].label, "Follow up #110");
    // Shared redundant Action field is omitted from per-item rows; no raw parameters leak.
    assert!(card.items.iter().all(|i| i.fields.is_empty()));
    assert!(!serde_json::to_string(&views)
        .unwrap()
        .contains("candidateId"));

    let approved_ids: Vec<String> = card.items.iter().map(|i| i.id.clone()).collect();
    let answers = book.decide_batch("alice", &approved_ids, &[]).unwrap();
    assert_eq!(answers.len(), 110);
    assert!(answers.iter().all(|(_, allow)| *allow));

    for n in 1..=110 {
        let matched = book
            .consume(
                "alice",
                "t1",
                "commitments",
                "commitments.reject",
                &serde_json::json!({"candidateId": format!("cand-{n}")}),
            )
            .unwrap_or_else(|| panic!("expected approval for cand-{n}"));
        assert_eq!(matched.version.as_deref(), Some(format!("v-{n}").as_str()));
    }
    // Single settled outcome row rather than 110 outcome rows.
    let settled = book.views("alice");
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].state, ApprovalState::Used);
    assert_eq!(settled[0].title, "Clear 110 commitments");
}

#[test]
fn unticked_items_are_declined_and_unlisted_calls_are_never_covered() {
    let mut book = Book::default();
    for n in 1..=110 {
        book.add(commitment_reject("alice", "t1", n, n as u64));
    }
    // A 111th pending call of the same tool that was not in the person's submitted list.
    let extra = commitment_reject("alice", "t1", 111, 111);
    let extra_id = extra.id.to_string();
    let views = book.views("alice");
    let shown_ids: Vec<String> = views[0].items.iter().map(|i| i.id.clone()).collect();
    book.add(extra);

    // Person unticks items 10, 55, and 110 from the 110 items they saw.
    let mut approved_ids = Vec::new();
    let mut declined_ids = Vec::new();
    for (idx, id) in shown_ids.into_iter().enumerate() {
        let n = idx + 1;
        if matches!(n, 10 | 55 | 110) {
            declined_ids.push(id);
        } else {
            approved_ids.push(id);
        }
    }

    let answers = book
        .decide_batch("alice", &approved_ids, &declined_ids)
        .unwrap();
    assert_eq!(answers.len(), 110);
    assert_eq!(answers.iter().filter(|(_, allow)| *allow).count(), 107);
    assert_eq!(answers.iter().filter(|(_, allow)| !*allow).count(), 3);
    assert!(
        !answers.iter().any(|(rid, _)| *rid == 111),
        "unlisted pending call must not be answered by the batch decision"
    );

    // Unticked items cannot consume an approval.
    for n in [10, 55, 110] {
        assert!(book
            .consume(
                "alice",
                "t1",
                "commitments",
                "commitments.reject",
                &serde_json::json!({"candidateId": format!("cand-{n}")}),
            )
            .is_none());
    }
    // Unlisted call #111 and a fabricated parameter #999 are not covered.
    for n in [111, 999] {
        assert!(book
            .consume(
                "alice",
                "t1",
                "commitments",
                "commitments.reject",
                &serde_json::json!({"candidateId": format!("cand-{n}")}),
            )
            .is_none());
    }
    // Every ticked item still consumes cleanly (even though > MAX_RECORDS were approved and #111 was added).
    for n in 1..=110 {
        if matches!(n, 10 | 55 | 110) {
            continue;
        }
        assert!(book
            .consume(
                "alice",
                "t1",
                "commitments",
                "commitments.reject",
                &serde_json::json!({"candidateId": format!("cand-{n}")}),
            )
            .is_some());
    }
    // Unlisted call #111 remains pending in its own card.
    let views = book.views("alice");
    let pending: Vec<_> = views
        .iter()
        .filter(|v| v.state == ApprovalState::Pending)
        .collect();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, extra_id);
}

#[test]
fn destructive_and_outbound_batches_keep_danger_previews_and_reject_mixed_tools() {
    let mut book = Book::default();
    for (n, to) in [(1, "dana@example.com"), (2, "alex@example.com")] {
        let mut r = record("alice", "t1", ApprovalKind::Action, n);
        r.danger = true;
        r.target = "Email: Send an email".into();
        r.fields = vec![
            moss_shell_contract::CardField {
                label: "To".into(),
                value: to.into(),
            },
            moss_shell_contract::CardField {
                label: "Subject".into(),
                value: format!("Update {n}"),
            },
        ];
        r.content = Some(format!("Body for {to}"));
        r.action = Some(Action {
            module: "connectors".into(),
            tool: "connectors.sendEmail".into(),
            parameters: serde_json::json!({"to": to}),
            version: None,
        });
        book.add(r);
    }
    let other = commitment_reject("alice", "t1", 1, 99);
    let other_id = other.id.to_string();
    book.add(other);

    let views = book.views("alice");
    assert_eq!(
        views.len(),
        2,
        "different tools must stay in separate cards"
    );
    let email_card = &views[0];
    assert!(email_card.danger);
    assert_eq!(email_card.items.len(), 2);
    assert_eq!(
        email_card.items[0].content.as_deref(),
        Some("Body for dana@example.com")
    );
    assert_eq!(email_card.items[1].fields[0].value, "Update 2");

    // Mixing a benign tool id with an outbound tool id must fail atomically.
    assert_eq!(
        book.decide_batch("alice", &[email_card.items[0].id.clone(), other_id], &[]),
        Err(ChatError::Closed)
    );
    // Another account cannot decide alice's batch.
    assert_eq!(
        book.decide_batch("bob", &[email_card.items[0].id.clone()], &[]),
        Err(ChatError::NotFound)
    );
    // All records remained pending after the rejected attempts.
    assert_eq!(book.views("alice")[0].items.len(), 2);
}

#[test]
fn cancelling_a_turn_clears_every_pending_card_for_that_turn_only() {
    let mut book = Book::default();
    let settled = commitment_reject("alice", "t0", 1, 1);
    let settled_id = settled.id.to_string();
    book.add(settled);
    book.decide("alice", &settled_id, Decision::Reject).unwrap();

    // Two pending groups in turn t1, plus another account's pending card.
    for n in 1..=5 {
        book.add(commitment_reject("alice", "t1", n, 10 + n as u64));
    }
    book.add(record("alice", "t1", ApprovalKind::Permission, 99));
    book.add(commitment_reject("bob", "t1", 1, 200));

    let refused = book.cancel_turn("alice", "t1");
    assert_eq!(refused, vec![11, 12, 13, 14, 15, 99]);
    assert!(!book
        .views("alice")
        .iter()
        .any(|v| v.state == ApprovalState::Pending));
    // Earlier settled outcome stays; t1 pending cards are completely cleared.
    assert_eq!(book.views("alice").len(), 1);
    assert_eq!(book.views("alice")[0].id, settled_id);
    // Another account's pending card is untouched.
    assert_eq!(book.views("bob").len(), 1);
    assert_eq!(book.views("bob")[0].state, ApprovalState::Pending);
}

fn granted_book() -> Book {
    let mut book = Book::default();
    let first = commitment_reject("alice", "t1", 1, 1);
    let id = first.id.to_string();
    assert!(!book.add_or_cover(first));
    assert_eq!(book.decide_for_turn("alice", &id), Ok(1));
    book
}

#[test]
fn turn_grant_covers_later_same_tool_calls_in_one_folded_card() {
    let mut book = granted_book();
    for n in 2..=5 {
        assert!(book.add_or_cover(commitment_reject("alice", "t1", n, n as u64)));
    }
    let views = book.views("alice");
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].state, ApprovalState::Approved);
    assert!(views[0].title.contains("+4 more"), "{}", views[0].title);
    for n in 1..=5 {
        let p = serde_json::json!({"candidateId": format!("cand-{n}")});
        assert!(book
            .consume("alice", "t1", "commitments", "commitments.reject", &p)
            .is_some());
    }
}

#[test]
fn turn_grant_never_reaches_another_turn_actor_tool_or_unsafe_card() {
    let mut book = granted_book();
    assert!(!book.add_or_cover(commitment_reject("alice", "t2", 2, 2)));
    assert!(!book.add_or_cover(commitment_reject("bob", "t1", 3, 3)));
    let mut other_tool = commitment_reject("alice", "t1", 4, 4);
    other_tool.action.as_mut().unwrap().tool = "commitments.accept".into();
    assert!(!book.add_or_cover(other_tool));
    let mut danger = commitment_reject("alice", "t1", 5, 5);
    danger.danger = true;
    assert!(!book.add_or_cover(danger));
    let mut preview = commitment_reject("alice", "t1", 6, 6);
    preview.content = Some("body".into());
    assert!(!book.add_or_cover(preview));
    let mut batch = commitment_reject("alice", "t1", 7, 7);
    batch.batch = true;
    assert!(!book.add_or_cover(batch));
    assert!(book.add_or_cover(commitment_reject("alice", "t1", 8, 8)));
}

#[test]
fn turn_grant_ends_with_the_turn_or_a_stop() {
    let mut book = granted_book();
    book.void_turn("t1");
    assert!(!book.add_or_cover(commitment_reject("alice", "t1", 2, 2)));
    let mut book = granted_book();
    book.cancel_turn("alice", "t1");
    assert!(!book.add_or_cover(commitment_reject("alice", "t1", 2, 2)));
}

#[test]
fn only_a_plain_action_card_can_grant_for_the_turn() {
    let mut book = Book::default();
    let permission = record("alice", "t1", ApprovalKind::Permission, 1);
    let pid = permission.id.to_string();
    book.add(permission);
    assert_eq!(book.decide_for_turn("alice", &pid), Err(ChatError::Closed));
    let mut danger = commitment_reject("alice", "t1", 2, 2);
    danger.danger = true;
    let did = danger.id.to_string();
    book.add(danger);
    assert_eq!(book.decide_for_turn("alice", &did), Err(ChatError::Closed));
    let ok = commitment_reject("alice", "t1", 3, 3);
    let oid = ok.id.to_string();
    book.add(ok);
    assert_eq!(book.decide_for_turn("bob", &oid), Err(ChatError::NotFound));
}

#[test]
fn the_general_app_action_tool_cannot_carry_a_turn_grant() {
    let mut book = Book::default();
    let mut first = commitment_reject("alice", "t1", 1, 1);
    first.action = Some(Action {
        module: "_moss".into(),
        tool: "app.callAction".into(),
        parameters: serde_json::json!({"path": "/api/a"}),
        version: None,
    });
    let id = first.id.to_string();
    book.add(first);
    assert_eq!(book.decide_for_turn("alice", &id), Err(ChatError::Closed));
}

#[test]
fn a_long_run_of_covered_calls_keeps_the_card_and_the_true_count() {
    let mut book = granted_book();
    for n in 2..=120 {
        assert!(book.add_or_cover(commitment_reject("alice", "t1", n, n as u64)));
        let p = serde_json::json!({"candidateId": format!("cand-{n}")});
        assert!(book
            .consume("alice", "t1", "commitments", "commitments.reject", &p)
            .is_some());
    }
    let views = book.views("alice");
    assert_eq!(views.len(), 1);
    assert!(views[0].title.contains("+119 more"), "{}", views[0].title);
}

#[test]
fn a_card_raised_in_a_tainted_chat_cannot_grant_or_be_covered() {
    let mut book = Book::default();
    let mut first = commitment_reject("u", "turn-1", 1, 1);
    first.tainted = true;
    let id = first.id.to_string();
    book.add(first);
    assert!(!book.views("u")[0].allow_for_turn);
    assert!(book.decide_for_turn("u", &id).is_err());

    let mut clean = Book::default();
    let granting = commitment_reject("u", "turn-1", 1, 1);
    let gid = granting.id.to_string();
    clean.add(granting);
    clean.decide_for_turn("u", &gid).unwrap();
    let mut later = commitment_reject("u", "turn-1", 2, 2);
    later.tainted = true;
    assert!(!clean.add_or_cover(later));
}

#[test]
fn an_unknown_tool_has_its_own_card_and_is_never_grouped() {
    let (title, fields) = unknown_tool_card(
        "unknown",
        "Rewrite project notes",
        &serde_json::json!({}),
        &serde_json::json!({"agent": "goose", "kind": "edit", "files": ["garden/plan.md"]}),
    );
    assert_eq!(title, "goose wants to use a tool Moss doesn\u{2019}t know");
    let shown: Vec<_> = fields
        .iter()
        .map(|f| (f.label.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Tool", "Rewrite project notes"),
            ("Type", "Edit"),
            ("File", "garden/plan.md")
        ]
    );

    let (_, fields) = unknown_tool_card(
        "unknown",
        "Rewrite",
        &serde_json::json!({}),
        &serde_json::json!({"files": ["/srv/moss-data/a1b2/garden/plan.md", "/srv/sk-ant-api03-abcdefgh12345678/x"]}),
    );
    assert_eq!(
        fields[1].value,
        "/srv/moss-data/a1b2/garden/plan.md /srv/[hidden]/x"
    );

    let (_, fields) = unknown_tool_card(
        "unknown",
        "Run",
        &serde_json::json!({
            "args": ["-rf", "plans"],
            "body": "sk-ant-oat01-AbCdEf0123456789xyz",
            "command": "rm",
            "deletes": [{"id": 7}],
            "destination_directory": "plans",
            "password": "hunter2",
            "path": "/srv/work/plan.md",
        }),
        &serde_json::json!({"files": ["plan.md"], "command": "rm"}),
    );
    let shown: Vec<_> = fields
        .iter()
        .map(|f| (f.label.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Tool", "Run"),
            ("File", "plan.md"),
            ("Command", "rm"),
            ("Details", r#"args: ["-rf","plans"]"#),
            ("Details", "body: [hidden]"),
            ("Details", r#"deletes: [{"id":7}]"#),
            ("Details", "destination_directory: plans"),
            ("Details", "password: [hidden]")
        ]
    );

    let mut book = Book::default();
    for runner_id in [1, 2] {
        let mut r = record("a", "t", ApprovalKind::Permission, runner_id);
        r.fields = fields.clone();
        r.once = true;
        assert!(!book.add_or_cover(r));
    }
    let views = book.views("a");
    assert_eq!(views.len(), 2);
    assert!(views
        .iter()
        .all(|v| v.once && !v.allow_for_turn && v.items.is_empty()));
}

#[test]
fn a_tool_with_no_file_or_command_still_shows_what_it_was_given() {
    let (_, fields) = unknown_tool_card(
        "post_update",
        "",
        &serde_json::json!({"to": "team"}),
        &serde_json::json!({"agent": "goose", "files": []}),
    );
    let details = fields.iter().find(|f| f.label == "Details").unwrap();
    assert!(details.value.contains("team"));
}
