//! A morning run reads Calendar, Tasks and Connectors through many host calls inside one
//! module call. A slow computer needs more than the 5 second default to finish it.
use moss_module_host::runtime::Limits;
use std::time::Duration;

#[test]
fn briefings_asks_for_the_longest_call_time_the_host_allows() {
    let manifest = moss_briefings_host::package::manifest().unwrap();
    let deadline = Limits::default().effective_deadline(manifest.call_limit_ms);
    assert!(
        deadline >= Duration::from_secs(30),
        "a morning run gets only {deadline:?} per call"
    );
}

#[test]
fn scheduled_evening_and_morning_runs_with_thirty_emails_fit_within_fuel_budget() {
    use access_context::AccessContext;
    use moss_module_host::runtime::{CallScope, Host, Ports, Request};
    use serde_json::{json, Value};
    use std::sync::Arc;

    let wasm = std::fs::read(
        std::env::var("BRIEFINGS_COMPONENT_WASM")
            .expect("Run modules/briefings/tools/check.sh to build the component"),
    )
    .unwrap();
    let manifest = Arc::new(moss_briefings_host::package::manifest().unwrap());
    let actor = uuid::Uuid::new_v4();
    let def_id = uuid::Uuid::new_v4();

    struct ThirtyEmailPorts {
        actor: uuid::Uuid,
        def_id: uuid::Uuid,
        briefing_type: &'static str,
        cron: &'static str,
        target_time: &'static str,
    }
    impl Ports for ThirtyEmailPorts {
        fn invoke(&self, _: &CallScope, port: &str, r: &Request) -> anyhow::Result<Value> {
            match (port, r.operation.as_str(), r.resource.as_str()) {
                ("context", "read", "call") => Ok(json!({
                    "actorUserId": self.actor,
                    "requestId": "req-budget",
                    "now": "2026-12-18T03:00:00.000Z"
                })),
                ("context", "uuid", "new") => Ok(json!({"id": uuid::Uuid::new_v4()})),
                ("context", "local-date", "account") => Ok(json!({
                    "timezone": "America/Los_Angeles",
                    "date": "2026-12-17",
                    "start": "2026-12-17T08:00:00.000Z",
                    "nextStart": "2026-12-18T08:00:00.000Z",
                    "now": "2026-12-18T03:00:00.000Z",
                    "offsetMinutes": -480
                })),
                ("db", "query", "app.briefing_definitions") => {
                    if r.parameters["kind"] == "select" {
                        Ok(json!([{
                            "id": self.def_id,
                            "owner_user_id": self.actor,
                            "title": "Scheduled Briefing",
                            "briefing_type": self.briefing_type,
                            "cadence": "daily",
                            "enabled": true,
                            "selected_tool_names": [
                                "tasks.list",
                                "calendar.listVisibleEvents",
                                "email.listVisibleMessages",
                                "chat.listTodaysTurns",
                                "goals.list",
                                "sports.followedFactsToday",
                                "news.topHeadlinesToday"
                            ],
                            "schedule_metadata": {
                                "targetTime": self.target_time,
                                "timezone": "America/Los_Angeles"
                            },
                            "created_at": "2026-10-01T00:00:00Z",
                            "updated_at": "2026-10-01T00:00:00Z"
                        }]))
                    } else {
                        Ok(json!([]))
                    }
                }
                ("db", "query", "app.briefing_runs") => Ok(json!([])),
                ("jobs", "read-schedule", "briefings-run") => Ok(json!({
                    "schedule": {"timezone": "America/Los_Angeles", "cron": self.cron}
                })),
                ("api", "call", "tasks") => Ok(json!({"items": []})),
                ("api", "call", "calendar") => match r.parameters["name"].as_str() {
                    Some("getSourceSwitches") => Ok(json!({"briefings": true, "planning": false})),
                    Some("getBriefingSettings") => Ok(json!({"settings": {}})),
                    Some("getPlan") => Ok(json!({"plan": null})),
                    _ => Ok(json!({})),
                },
                ("api", "call", "connectors") => match r.parameters["name"].as_str() {
                    Some("listCalendarContext") => Ok(json!({
                        "items": [{
                            "id": "evt-1",
                            "title": "Client review presentation",
                            "startsAt": "2026-12-18T17:00:00.000Z",
                            "endsAt": "2026-12-18T18:00:00.000Z",
                            "attendeeCount": 6
                        }],
                        "accounts": [],
                        "gaps": []
                    })),
                    Some("listEmailContext") => {
                        let items: Vec<Value> = (0..30)
                            .map(|i| {
                                let (category, subject, snippet) = match i % 4 {
                                    0 => (
                                        "needs_reply",
                                        format!("Project update and question #{i}"),
                                        "Could you review the attached draft before tomorrow's meeting?",
                                    ),
                                    1 => (
                                        "needs_action",
                                        format!("Invoice number INV-{i:04} payment due"),
                                        "Statement balance $42.00 is due tomorrow; please review your bill.",
                                    ),
                                    2 => (
                                        "receipt_or_notice",
                                        format!("Order confirmation #{i}"),
                                        "Your order has been shipped. No further action is required.",
                                    ),
                                    _ => (
                                        "waiting_on_someone",
                                        format!("Contract draft follow-up #{i}"),
                                        "Waiting on legal review before the meeting.",
                                    ),
                                };
                                json!({
                                    "id": format!("msg-{i}"),
                                    "messageKey": format!("msg-{i}"),
                                    "connectorAccountId": "acc-1",
                                    "account": {"connectorAccountId": "acc-1"},
                                    "sender": format!("Sender {i} <sender{i}@example.test>"),
                                    "subject": subject,
                                    "snippet": snippet,
                                    "summary": "Triaged summary.",
                                    "receivedAt": "2026-12-17T22:00:00.000Z",
                                    "threadId": format!("t-{i}"),
                                    "actionability": category,
                                    "importance": "high",
                                    "confidence": 0.85,
                                    "answered": false,
                                    "awaitingJudgement": false,
                                    "bulk": false,
                                })
                            })
                            .collect();
                        Ok(json!({
                            "items": items,
                            "accounts": [{"account": {"connectorAccountId": "acc-1"}, "source": "live", "degradedReason": null}],
                            "gaps": [],
                            "truncated": false
                        }))
                    }
                    _ => Ok(json!({})),
                },
                ("api", "call", _) => Ok(json!({"items": []})),
                ("ai", "generate", "summarization") => Ok(json!({
                    "text": "Steady day.\n\n## 2:00\u{2013}3:00\u{202F}PM\nPrepare notes.\n\n## 9:00\u{00A0}AM\nMorning stand-up."
                })),
                ("notify", "post", "briefings") => Ok(json!({"posted": true})),
                _ => anyhow::bail!("unexpected port {port} {} {}", r.operation, r.resource),
            }
        }
    }

    let host = Host::new(Limits {
        fuel_ceiling: 250_000_000,
        ..Limits::default()
    })
    .unwrap();

    for (kind, cron, target_time) in [
        ("evening", "0 19 * * *", "19:00"),
        ("morning", "0 7 * * *", "07:00"),
    ] {
        let payload = json!({
            "queue": "briefings-run",
            "parameters": {
                "definition-id": def_id.to_string(),
                "run-kind": "scheduled",
                "briefing-type": kind,
            }
        })
        .to_string();
        let raw = host
            .call(
                &wasm,
                manifest.clone(),
                AccessContext::new(actor, "scheduled-run-budget"),
                Arc::new(ThirtyEmailPorts {
                    actor,
                    def_id,
                    briefing_type: kind,
                    cron,
                    target_time,
                }),
                "job",
                &payload,
            )
            .unwrap_or_else(|err| panic!("scheduled {kind} run with 30 emails trapped: {err:?}"));
        let reply: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(reply["status"], "created", "{kind} reply: {raw}");
        assert_eq!(reply["notified"], true, "{kind} reply: {raw}");
    }
}
