//! Approval previews for Calendar's validated chat actions.
use crate::{
    events, plans,
    visible_events::{resolve_zone, Zone},
    Error, Result,
};
use chrono::{DateTime, Duration, TimeZone, Utc};
use moss_module_sdk::Host;
use serde_json::{json, Value};

fn account_zone(host: &impl Host) -> String {
    host.call("kv", "get", "calendar.chat-context", json!({}))
        .ok()
        .and_then(|locale| {
            locale["timezone"]
                .as_str()
                .filter(|z| z.len() <= 100)
                .and_then(moss_zone::canonical)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "UTC".to_string())
}

fn format_in_zone<Z: TimeZone>(
    zone: &Z,
    zone_name: &str,
    start: DateTime<Utc>,
    end: Option<DateTime<Utc>>,
) -> String
where
    Z::Offset: std::fmt::Display,
{
    let s = start.with_timezone(zone);
    match end {
        Some(e) => {
            let e = e.with_timezone(zone);
            if s.date_naive() == e.date_naive() {
                format!(
                    "{} – {} ({zone_name})",
                    s.format("%Y-%m-%d %H:%M"),
                    e.format("%H:%M")
                )
            } else {
                format!(
                    "{} – {} ({zone_name})",
                    s.format("%Y-%m-%d %H:%M"),
                    e.format("%Y-%m-%d %H:%M")
                )
            }
        }
        None => format!("{} ({zone_name})", s.format("%Y-%m-%d %H:%M")),
    }
}

fn parse_utc(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn format_when(zone_name: &str, start: Option<&str>, end: Option<&str>) -> String {
    let parsed_start = start.and_then(parse_utc);
    let parsed_end = end.and_then(parse_utc);
    if let (Some(s), Some(zone)) = (parsed_start, resolve_zone(zone_name)) {
        return match &zone {
            Zone::Named(z) => format_in_zone(z, zone_name, s, parsed_end),
            Zone::Fixed(z) => format_in_zone(z, zone_name, s, parsed_end),
        };
    }
    match (
        start.filter(|s| !s.is_empty()),
        end.filter(|s| !s.is_empty()),
    ) {
        (Some(s), Some(e)) => format!("{s} – {e}"),
        (Some(s), None) => s.to_string(),
        _ => String::new(),
    }
}

fn guests_told_label(event: &Value) -> Option<String> {
    if let Some(attendees) = event["attendees"].as_array() {
        let names: Vec<String> = attendees
            .iter()
            .filter(|a| a["self"] != true)
            .filter_map(|a| {
                a["displayName"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| a["email"].as_str().filter(|s| !s.trim().is_empty()))
                    .map(|s| s.trim().to_string())
            })
            .collect();
        if !names.is_empty() {
            return Some(names.join(", "));
        }
    }
    if let Some(names) = event["attendeeNames"].as_array() {
        let list: Vec<&str> = names
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .collect();
        if !list.is_empty() {
            return Some(list.join(", "));
        }
    }
    match event["attendeeCount"].as_u64() {
        Some(1) => Some("1 guest".into()),
        Some(n) if n > 1 => Some(format!("{n} guests")),
        _ => None,
    }
}

fn organizer_label(event: &Value) -> String {
    let org = &event["organizer"];
    org["displayName"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| org["email"].as_str().filter(|s| !s.trim().is_empty()))
        .unwrap_or("Unknown")
        .trim()
        .to_string()
}

pub fn prepare(host: &impl Host, input: &Value) -> Result<Value> {
    let tool = input["tool"].as_str().unwrap_or("");
    let (card_title, action) = match tool {
        "calendar.createEvent" => (Some("Add this event?"), "Create event"),
        "calendar.deleteEvent" => (Some("Cancel this event?"), "Cancel event"),
        "calendar.rescheduleEvent" => (Some("Change this event?"), "Change event"),
        "calendar.respondInvite" => (Some("Reply to this invite?"), "Reply to invite"),
        "calendar.dayPlanDraft" => (None, "Save day-plan intent"),
        _ => return Err(Error::new(400, "Unknown Calendar action")),
    };
    // Row 1 of the decision table: no working connection refuses before any card, switch on or off.
    if matches!(
        tool,
        "calendar.createEvent"
            | "calendar.deleteEvent"
            | "calendar.rescheduleEvent"
            | "calendar.respondInvite"
    ) {
        let check =
            moss_module_sdk::Client(host).api("connectors", "checkCalendarWrite", json!({}))?;
        if check["ok"] != true {
            let message = check["message"]
                .as_str()
                .unwrap_or("Connect Google in Settings first.");
            return Err(Error::new(409, message));
        }
    }
    let parameters = input["parameters"]
        .as_object()
        .ok_or_else(|| Error::new(400, "Invalid Calendar card input"))?;
    let mut fields = Vec::new();
    match tool {
        "calendar.deleteEvent" => {
            let zone = account_zone(host);
            let id = parameters
                .get("eventId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let event = events::find_by_ref(host, id)?
                .ok_or_else(|| Error::new(404, "Calendar event not found"))?;
            fields.push(json!({"label":"Event","value":event["title"].as_str().unwrap_or("")}));
            fields.push(json!({
                "label":"When",
                "value":format_when(&zone, event["startsAt"].as_str(), event["endsAt"].as_str())
            }));
            if let Some(guests) = guests_told_label(&event) {
                fields.push(json!({"label":"Guests told","value":guests}));
            }
        }
        "calendar.rescheduleEvent" => {
            let zone = account_zone(host);
            let reference = parameters
                .get("eventRef")
                .and_then(Value::as_str)
                .unwrap_or("");
            let event = events::find_by_ref(host, reference)?;
            if let Some(event) = event.as_ref() {
                fields.push(json!({"label":"Event","value":event["title"].as_str().unwrap_or("")}));
                fields.push(json!({
                    "label":"Before",
                    "value":format_when(&zone, event["startsAt"].as_str(), event["endsAt"].as_str())
                }));
            } else {
                fields.push(json!({"label":"Event","value":reference}));
            }
            let after = format_when(
                &zone,
                parameters.get("newStart").and_then(Value::as_str),
                parameters.get("newEnd").and_then(Value::as_str),
            );
            if !after.is_empty() {
                fields.push(json!({"label":"After","value":after}));
            }
            if let Some(title) = parameters
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                fields.push(json!({"label":"New title","value":title.trim()}));
            }
            if let Some(loc) = parameters
                .get("where")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                fields.push(json!({"label":"Where","value":loc.trim()}));
            }
            if let Some(notes) = parameters
                .get("notes")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                fields.push(json!({"label":"Notes","value":notes.trim()}));
            }
            if let Some(guests) = event.as_ref().and_then(guests_told_label) {
                fields.push(json!({"label":"Guests told","value":guests}));
            }
        }
        "calendar.respondInvite" => {
            let zone = account_zone(host);
            let reference = parameters
                .get("eventRef")
                .and_then(Value::as_str)
                .unwrap_or("");
            let answer = match parameters.get("response").and_then(Value::as_str) {
                Some("accepted") => "Accepted",
                Some("declined") => "Declined",
                Some("tentative") => "Tentative",
                _ => {
                    return Err(Error::new(
                        400,
                        "response must be accepted, declined or tentative",
                    ))
                }
            };
            let event = events::find_by_ref(host, reference)?
                .ok_or_else(|| Error::new(404, "Calendar event not found"))?;
            fields.push(json!({"label":"Event","value":event["title"].as_str().unwrap_or("")}));
            fields.push(json!({
                "label":"When",
                "value":format_when(&zone, event["startsAt"].as_str(), event["endsAt"].as_str())
            }));
            fields.push(json!({"label":"Organiser","value":organizer_label(&event)}));
            fields.push(json!({"label":"Your answer","value":answer}));
        }
        "calendar.createEvent" => {
            let zone = account_zone(host);
            let title = parameters
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Focus time");
            fields.push(json!({"label":"Title","value":title}));
            let start_str = parameters.get("start").and_then(Value::as_str);
            let end_str = parameters.get("end").and_then(Value::as_str);
            let duration_mins = parameters
                .get("durationMinutes")
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
                .map(|n| (n.trunc() as i64).clamp(15, 480))
                .unwrap_or(120);
            let when = if let Some(s_str) = start_str.filter(|s| !s.is_empty()) {
                if let Some(s) = parse_utc(s_str) {
                    let e = end_str
                        .and_then(parse_utc)
                        .unwrap_or_else(|| s + Duration::minutes(duration_mins));
                    match resolve_zone(&zone) {
                        Some(Zone::Named(z)) => format_in_zone(&z, &zone, s, Some(e)),
                        Some(Zone::Fixed(z)) => format_in_zone(&z, &zone, s, Some(e)),
                        None => format_when(&zone, Some(s_str), end_str),
                    }
                } else {
                    format_when(&zone, Some(s_str), end_str)
                }
            } else {
                let date = parameters
                    .get("date")
                    .and_then(Value::as_str)
                    .unwrap_or("tomorrow");
                let part = parameters
                    .get("partOfDay")
                    .and_then(Value::as_str)
                    .unwrap_or("morning");
                format!("First free slot in {date} {part} ({duration_mins} min, {zone})")
            };
            fields.push(json!({"label":"When","value":when}));
            if let Some(loc) = parameters
                .get("where")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                fields.push(json!({"label":"Where","value":loc.trim()}));
            }
            if let Some(notes) = parameters
                .get("notes")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                fields.push(json!({"label":"Notes","value":notes.trim()}));
            }
            if let Some(guests) = parameters.get("guests").and_then(Value::as_array) {
                let list: Vec<&str> = guests
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                if !list.is_empty() {
                    fields.push(json!({
                        "label":"Guests",
                        "value":format!("{} (each gets an invite)", list.join(", "))
                    }));
                }
            }
            for key in parameters.keys() {
                if !matches!(
                    key.as_str(),
                    "date"
                        | "partOfDay"
                        | "start"
                        | "end"
                        | "durationMinutes"
                        | "title"
                        | "where"
                        | "notes"
                        | "guests"
                ) {
                    return Err(Error::new(400, "Unknown Calendar card field"));
                }
            }
        }
        "calendar.dayPlanDraft" => {
            fields.push(json!({"label":"Action","value":action}));
            plans::get_by_id(
                host,
                parameters
                    .get("planId")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            )?;
            for (key, value) in parameters {
                let label = match key.as_str() {
                    "planId" => "Plan ID",
                    "expectedRevision" => "Expected revision",
                    "eveningIntent" => "Evening intent",
                    "additions" => "Task additions",
                    _ => return Err(Error::new(400, "Unknown Calendar card field")),
                };
                fields.push(json!({
                    "label":label,
                    "value":value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string())
                }));
            }
        }
        _ => return Err(Error::new(400, "Unknown Calendar action")),
    }
    let mut out = json!({"fields": fields});
    if let Some(title) = card_title {
        out["title"] = json!(title);
    }
    Ok(out)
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
            let title = result["data"]["deletedTitle"]
                .as_str()
                .unwrap_or("Calendar event");
            let mut rows =
                vec![json!({"label":"Deleted calendar event","before":title,"after":"Deleted"})];
            if let Some(guests) = result["data"]["guestsTold"]
                .as_array()
                .filter(|g| !g.is_empty())
            {
                let names: Vec<&str> = guests.iter().filter_map(Value::as_str).collect();
                if !names.is_empty() {
                    rows.push(json!({
                        "label":"Guests told",
                        "before":"Invited",
                        "after":names.join(", ")
                    }));
                }
            }
            result["data"]["changed"] = Value::Array(rows);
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
    /// Answers only the connection check and saved timezone. Any provider call panics.
    struct Connected(bool);
    impl Host for Connected {
        fn call(
            &self,
            port: &str,
            op: &str,
            module: &str,
            args: Value,
        ) -> moss_module_sdk::Result<Value> {
            if (port, op, module) == ("kv", "get", "calendar.chat-context") {
                return Ok(json!({"timezone": "America/Los_Angeles"}));
            }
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
    const NO_CALLS: Connected = Connected(true);
    #[test]
    fn a_switched_tool_with_no_connection_refuses_before_any_card() {
        for tool in [
            "calendar.createEvent",
            "calendar.deleteEvent",
            "calendar.rescheduleEvent",
            "calendar.respondInvite",
        ] {
            let refused = prepare(
                &Connected(false),
                &json!({"tool":tool,"parameters":{"eventId":"e1","eventRef":"e1","response":"accepted","title":"x"}}),
            )
            .unwrap_err();
            assert_eq!(
                refused.message, "Connect Google in Settings first.",
                "{tool}"
            );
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
        let card = prepare(
            &NO_CALLS,
            &json!({"tool":"calendar.createEvent","parameters":{"title":"MODEL-MARKER","durationMinutes":60}}),
        )
        .unwrap();
        assert_eq!(card["title"], "Add this event?");
        assert!(card.get("target").is_none());
        let fields = card["fields"].as_array().unwrap();
        assert!(fields.contains(&json!({"label":"Title","value":"MODEL-MARKER"})));
        assert!(
            fields.iter().all(|f| f["label"] != "Minutes"),
            "duration folds into When rather than an extra Minutes row: {fields:?}"
        );
        assert!(fields.contains(&json!({
            "label": "When",
            "value": "First free slot in tomorrow morning (60 min, America/Los_Angeles)"
        })));
    }
    #[test]
    fn cancel_with_guests_lists_who_is_told_in_account_timezone() {
        struct WithEvent;
        impl Host for WithEvent {
            fn call(
                &self,
                port: &str,
                op: &str,
                resource: &str,
                args: Value,
            ) -> moss_module_sdk::Result<Value> {
                match (port, op, resource) {
                    ("api", _, "connectors") if args["name"] == "checkCalendarWrite" => {
                        Ok(json!({"ok":true}))
                    }
                    ("kv", "get", "calendar.chat-context") => {
                        Ok(json!({"timezone": "America/Los_Angeles"}))
                    }
                    ("db", "query", "app.calendar_events") => Ok(json!([{
                        "id": "e1",
                        "connector_account_id": "g1",
                        "owner_user_id": "u1",
                        "title": "Design review",
                        "starts_at": "2026-11-20T15:00:00Z",
                        "ends_at": "2026-11-20T16:00:00Z",
                        "external_id": "g-ev-1",
                        "external_metadata": {
                            "attendeeCount": 2,
                            "attendees": [
                                {"email": "bob@example.com", "self": true, "responseStatus": "accepted"},
                                {"email": "alice@example.com", "displayName": "Alice", "responseStatus": "accepted"}
                            ]
                        }
                    }])),
                    _ => panic!("unexpected call {port}/{op}/{resource}: {args}"),
                }
            }
        }
        let card = prepare(
            &WithEvent,
            &json!({"tool":"calendar.deleteEvent","parameters":{"eventId":"e1"}}),
        )
        .unwrap();
        assert_eq!(card["title"], "Cancel this event?");
        let fields = card["fields"].as_array().unwrap();
        assert!(fields.contains(&json!({"label":"Event","value":"Design review"})));
        assert!(fields.contains(&json!({
            "label": "When",
            "value": "2026-11-20 07:00 – 08:00 (America/Los_Angeles)"
        })));
        assert!(fields.contains(&json!({"label":"Guests told","value":"Alice"})));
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
