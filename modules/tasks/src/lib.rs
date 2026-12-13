//! Tasks package data core. All effects cross the guest-safe SDK Host interface.
pub mod account;
mod approval;
mod breakdown;
mod briefing_api;
mod chat;
pub mod dates;
mod delete_list;
mod drift;
mod heartbeat;
mod jobs;
mod list;
mod mutations;
pub mod parse;
pub mod recurrence;
pub mod repository;
mod roll_forward;
pub mod routes;
pub mod rows;
mod search_interpret;
mod summary;
pub mod task_fields;
pub mod tasks;
mod tool_fields;
mod tool_schemas;
pub mod tools;
pub mod validation;

pub mod schema;
pub mod schemas;

#[cfg(target_arch = "wasm32")]
mod component;

/// The same entry point runs natively in tests and inside the packaged component.
pub fn handle<H: moss_module_sdk::Host + ?Sized>(
    host: &H,
    kind: &str,
    payload: &str,
) -> moss_module_sdk::Result<String> {
    match kind {
        "health" | "install" => Ok("{}".into()),
        "route" => {
            let request = serde_json::from_str(payload)?;
            Ok(serde_json::to_string(&routes::handle(host, request))?)
        }
        "tool" => {
            let request = serde_json::from_str(payload)?;
            let result = tools::handle(host, request)
                .map_err(|_| moss_module_sdk::Error::new("Tasks tool failed"))?;
            Ok(serde_json::to_string(&result)?)
        }
        "job" => jobs::handle(host, payload),
        "api" => {
            let call: serde_json::Value = serde_json::from_str(payload)?;
            if call["name"] == "prepareChatAction" {
                return Ok(chat::prepare(host, &call["parameters"]).to_string());
            }
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            #[serde(tag = "name", content = "parameters")]
            enum Api {
                #[serde(rename = "prepareTaskAction")]
                Prepare(Prepare),
                #[serde(rename = "prepareTaskRoute")]
                PrepareRoute(PrepareRoute),
                #[serde(rename = "getTaskReference")]
                Reference(Reference),
                #[serde(rename = "createMeetingTask")]
                MeetingTask(MeetingTask),
                #[serde(rename = "createCalendarTask")]
                CalendarTask(CalendarTask),
                #[serde(rename = "listBriefingTasks")]
                Briefing(briefing_api::BriefingTasks),
                #[serde(rename = "listDriftTasks")]
                Drift(briefing_api::DriftTasks),
                #[serde(rename = "setBriefingTaskStatus")]
                SetStatus(briefing_api::SetStatus),
                #[serde(rename = "createFollowUpTask")]
                FollowUp(briefing_api::FollowUp),
            }
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct MeetingTask {
                title: String,
                due_at: Option<String>,
                source_ref: String,
                external_key: String,
            }
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct CalendarTask {
                title: String,
                source_ref: String,
            }
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Reference {
                id: String,
            }
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct PrepareRoute {
                route: String,
                params_json: Option<String>,
                query_json: Option<String>,
                body_json: Option<String>,
            }
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Prepare {
                tool: String,
                // A JSON string keeps field order, which sets the card's row order.
                input_json: String,
            }
            let api: Api = serde_json::from_str(payload)?;
            if let Api::Reference(r) = api {
                // The host reads through the caller's account, so another account's task is absent.
                let Some(task) = repository::Repository::new(host)
                    .task(&r.id)
                    .map_err(|_| moss_module_sdk::Error::new("Task reference unavailable"))?
                else {
                    return Ok(serde_json::json!({"task":null}).to_string());
                };
                let dto = task.dto(&[]);
                return Ok(serde_json::json!({"task":{
                    "id":dto["id"],"ownerUserId":dto["ownerUserId"],
                    "status":dto["status"],"dueAt":dto["dueAt"],
                    "title":dto["title"],"doAt":dto["doAt"],"effort":dto["effort"]}})
                .to_string());
            }
            if let Api::Briefing(b) = api {
                return Ok(briefing_api::list_tasks(host, b)?.to_string());
            }
            if let Api::Drift(d) = api {
                return Ok(briefing_api::drift_tasks(host, d)?.to_string());
            }
            if let Api::SetStatus(r) = api {
                return Ok(briefing_api::set_status(host, r)?.to_string());
            }
            if let Api::FollowUp(r) = api {
                return Ok(briefing_api::follow_up(host, r)?.to_string());
            }
            if let Api::MeetingTask(m) = api {
                let task = repository::Repository::new(host)
                    .create_meeting_task(
                        &m.title,
                        m.due_at.as_deref(),
                        &m.source_ref,
                        &m.external_key,
                    )
                    .map_err(|_| moss_module_sdk::Error::new("Meeting task unavailable"))?;
                return Ok(serde_json::json!({"task":{"id":task.id}}).to_string());
            }
            if let Api::CalendarTask(m) = api {
                let (title, source_ref) = (m.title.trim(), m.source_ref.trim());
                if title.is_empty() || title.chars().count() > 500 || source_ref.is_empty() {
                    return Err(moss_module_sdk::Error::new("Calendar task is invalid"));
                }
                let task = repository::Repository::new(host)
                    .create_calendar_task(title, source_ref)
                    .map_err(|_| moss_module_sdk::Error::new("Calendar task unavailable"))?;
                return Ok(serde_json::json!({"task":{"id":task.id}}).to_string());
            }
            Ok(match api {
                Api::Prepare(request) => {
                    approval::prepare(host, &request.tool, &request.input_json)
                }
                Api::Reference(_)
                | Api::MeetingTask(_)
                | Api::CalendarTask(_)
                | Api::Briefing(_)
                | Api::Drift(_)
                | Api::SetStatus(_)
                | Api::FollowUp(_) => unreachable!(),
                Api::PrepareRoute(r) => approval::prepare_route(
                    host,
                    &r.route,
                    r.params_json.as_deref(),
                    r.query_json.as_deref(),
                    r.body_json.as_deref(),
                ),
            }
            .to_string())
        }
        _ => Err(moss_module_sdk::Error::new("Unsupported Tasks invocation")),
    }
}
