//! Public `listDriftTasks`: the overdue and at-risk facts the proactive scan may read.
use moss_module_sdk::{Host, Result};
use serde_json::{json, Value};

struct Rows;
impl Host for Rows {
    fn call(&self, port: &str, operation: &str, table: &str, _: Value) -> Result<Value> {
        match (port, operation) {
            ("context", "read") => Ok(json!({"actorUserId":"o","now":"2026-11-08T12:00:00.000Z"})),
            ("context", "local-date") => Ok(json!({"timezone":"UTC","date":"2026-11-08",
                "start":"2026-11-08T00:00:00Z","nextStart":"2026-11-09T00:00:00Z"})),
            ("db", "query") if table == "app.tasks" => {
                let stamp = "2026-11-08T00:00:00.000Z";
                Ok(
                    json!([{"id":"11111111-1111-4111-8111-111111111111","owner_user_id":"o",
                    "list_id":"l","parent_task_id":null,"title":"Pay rent","description":"Secret body",
                    "status":"todo","priority":5,"position":0,"due_at":"2026-11-08T14:00:00.000Z",
                    "do_at":null,"effort":"quick","source":"user","source_ref":null,
                    "completed_at":null,"created_at":stamp,"updated_at":stamp,
                    "suggestion_metadata":null,"recurrence":null,"recurrence_series_id":null}]),
                )
            }
            _ => Ok(json!([])),
        }
    }
}

#[test]
fn only_scan_fields_leave() {
    let request = json!({"name":"listDriftTasks","parameters":{}});
    let out: Value = serde_json::from_str(
        &moss_tasks_module::handle(&Rows, "api", &request.to_string()).unwrap(),
    )
    .unwrap();
    let task = json!({"id":"11111111-1111-4111-8111-111111111111","title":"Pay rent","priority":5,
        "dueAt":"2026-11-08T14:00:00.000Z","doAt":null,"effort":"quick"});
    assert_eq!(out, json!({"overdue":[task.clone()],"atRisk":[task]}));
}

#[test]
fn unknown_options_are_refused() {
    let request = json!({"name":"listDriftTasks","parameters":{"limit":1}});
    assert!(moss_tasks_module::handle(&Rows, "api", &request.to_string()).is_err());
}
