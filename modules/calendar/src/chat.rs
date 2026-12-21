//! Approval previews for Calendar's validated chat actions.
use crate::{events, plans, Error, Result};
use moss_module_sdk::Host;
use serde_json::{json, Value};

pub fn prepare(host: &impl Host, input: &Value) -> Result<Value> {
    let tool = input["tool"].as_str().unwrap_or("");
    let action = match tool {
        "calendar.createEvent" => "Create event",
        "calendar.deleteEvent" => "Delete event",
        "calendar.rescheduleEvent" => "Move event without guests",
        "calendar.dayPlanDraft" => "Save day-plan intent",
        _ => return Err(Error::new(400, "Unknown Calendar action")),
    };
    // Row 1 of the decision table: no working connection refuses before any card, switch on or off.
    if matches!(
        tool,
        "calendar.createEvent" | "calendar.deleteEvent" | "calendar.rescheduleEvent"
    ) {
        let check = moss_module_sdk::Client(host).api("connectors", "checkCalendarWrite", json!({}))?;
        if check["ok"] != true {
            let message = check["message"].as_str().unwrap_or("Connect Google in Settings first.");
            return Err(Error::new(409, message));
        }
    }
    let parameters = input["parameters"]
        .as_object()
        .ok_or_else(|| Error::new(400, "Invalid Calendar card input"))?;
    let mut fields = vec![json!({"label":"Action","value":action})];
    if tool == "calendar.deleteEvent" {
        let id = input["parameters"]["eventId"].as_str().unwrap_or("");
        let event =
            events::get(host, id)?.ok_or_else(|| Error::new(404, "Calendar event not found"))?;
        fields.push(json!({"label":"Saved event","value":event["title"].as_str().unwrap_or("")}));
        fields
            .push(json!({"label":"Saved start","value":event["startsAt"].as_str().unwrap_or("")}));
    }
    if tool == "calendar.dayPlanDraft" {
        plans::get_by_id(host, input["parameters"]["planId"].as_str().unwrap_or(""))?;
    }
    for (key, value) in parameters {
        let label = match key.as_str() {
            "date" => "Date",
            "partOfDay" => "Part of day",
            "start" => "Start",
            "durationMinutes" => "Minutes",
            "title" => "Title",
            "eventId" => "Event ID",
            "displayTitle" => "Requested display title",
            "displayWhen" => "Requested display time",
            "eventRef" => "Event reference",
            "newStart" => "New start",
            "newEnd" => "New end",
            "planId" => "Plan ID",
            "expectedRevision" => "Expected revision",
            "eveningIntent" => "Evening intent",
            "additions" => "Task additions",
            _ => return Err(Error::new(400, "Unknown Calendar card field")),
        };
        fields.push(json!({"label":label,"value":value.as_str().map(str::to_owned).unwrap_or_else(||value.to_string())}));
    }
    Ok(json!({"fields":fields}))
}

/// Keep a Done field inside the shell's byte limit, including with multibyte text.
pub fn shown(value: &Value) -> String {
    let text = value.to_string();
    if text.len() <= 8192 {
        return text;
    }
    let mut end = 8100;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} … (open Calendar for the full record)", &text[..end])
}

pub fn completed(tool: &str, mut result: Value) -> Value {
    if tool == "calendar.deleteEvent" {
        if result["data"]["deleted"] == true {
            let title = result["data"]["deletedTitle"].as_str().unwrap_or("Calendar event");
            result["data"]["changed"] =
                json!([{"label":"Deleted calendar event","before":title,"after":"Deleted"}]);
        }
        return result;
    }
    let label = match tool {
        "calendar.createEvent" => "Created calendar event",
        _ => return result,
    };
    let data = &result["data"];
    let ok = data["created"] == true;
    if ok {
        let after = data.to_string();
        if after.len() <= 8192 {
            result["data"]["changed"] =
                json!([{"label":label,"before":"No new event","after":after}]);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Answers only the connection check. Any provider call panics.
    struct Connected(bool);
    impl Host for Connected {
        fn call(&self, port: &str, _: &str, module: &str, args: Value) -> moss_module_sdk::Result<Value> {
            assert_eq!(
                (port, module, args["name"].as_str()),
                ("api", "connectors", Some("checkCalendarWrite")),
                "Preparing a card must not call a provider"
            );
            Ok(if self.0 {
                json!({"ok":true})
            } else {
                json!({"ok":false,"message":"Connect Google in Settings first."})
            })
        }
    }
    const NoCalls: Connected = Connected(true);
    #[test]
    fn a_switched_tool_with_no_connection_refuses_before_any_card() {
        for tool in ["calendar.createEvent", "calendar.deleteEvent", "calendar.rescheduleEvent"] {
            let refused = prepare(
                &Connected(false),
                &json!({"tool":tool,"parameters":{"eventId":"e1","title":"x"}}),
            )
            .unwrap_err();
            assert_eq!(refused.message, "Connect Google in Settings first.", "{tool}");
        }
    }
    #[test]
    fn a_deleted_event_gets_a_done_receipt_and_a_failed_delete_does_not() {
        let failed = json!({"data":{"deleted":false}});
        assert_eq!(completed("calendar.deleteEvent", failed.clone()), failed);
        let done = completed(
            "calendar.deleteEvent",
            json!({"data":{"deleted":true,"deletedTitle":"Standup"}}),
        );
        assert_eq!(done["data"]["changed"][0]["before"], "Standup");
    }
    #[test]
    fn requested_title_is_a_field_value_and_preparation_has_no_provider_effect() {
        let card = prepare(&NoCalls, &json!({"tool":"calendar.createEvent","parameters":{"title":"MODEL-MARKER","durationMinutes":60}})).unwrap();
        assert!(card.get("title").is_none());
        assert!(card.get("target").is_none());
        assert!(card["fields"]
            .as_array()
            .unwrap()
            .contains(&json!({"label":"Title","value":"MODEL-MARKER"})));
    }
    #[test]
    fn large_day_plan_fields_fit_done_rows() {
        let blocks = json!([{"title":"🥦".repeat(3000)}]);
        let text = shown(&blocks);
        assert!(text.len() <= 8192);
        assert!(text.ends_with("(open Calendar for the full record)"));
        assert_eq!(shown(&json!("small")), "\"small\"");
    }
    #[test]
    fn only_confirmed_creates_get_a_done_receipt() {
        let failed = json!({"data":{"created":false,"conflict":"busy"}});
        assert_eq!(completed("calendar.createEvent", failed.clone()), failed);
        let saved = completed(
            "calendar.createEvent",
            json!({"data":{"created":true,"resolvedStart":"2026-11-20T10:00:00Z"}}),
        );
        assert!(saved["data"]["changed"][0]["after"]
            .as_str()
            .unwrap()
            .contains("2026-11-20T10:00:00Z"));
    }
}
