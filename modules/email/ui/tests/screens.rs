use leptos::prelude::*;
use moss_email_ui::{
    model::{self, AskFirstSwitch},
    views::{AskFirstSection, SettingsForm},
};
use serde_json::{json, Value};

fn default_switches() -> Vec<AskFirstSwitch> {
    model::parse_ask_first(&json!([
        {"key": "save_draft", "label": "Save a draft", "ask": true},
        {"key": "send_reply", "label": "Send a reply", "ask": true},
    ]))
}

fn render(settings: Value, ask_first: Vec<AskFirstSwitch>, ask_first_failed: bool) -> String {
    view! {
        <SettingsForm
            settings
            busy=Signal::derive(|| false)
            on_change=Callback::new(|_| {})
            ask_first
            ask_first_failed
            on_ask_first_change=Callback::new(|_| {})/>
    }
    .to_html()
}

#[test]
fn shows_every_email_label_ask_first_section_and_removes_legacy_draft_toggle() {
    let html = render(
        json!({"alertsEnabled":true,"quietHoursEnabled":false,
            "quietHoursStart":"22:00","quietHoursEnd":"07:00",
            "enabled":true,"mode":"suggest","createTasks":true,
            "suggestReplies":true,"draftReplies":true,"autoSend":false}),
        default_switches(),
        false,
    );
    for text in [
        "Raise important email in chat",
        "Quiet hours",
        "Start",
        "End",
        "Include important email in briefings",
        "Task creation",
        "Suggest tasks in briefings",
        "Suggest replies",
        "Draft replies",
        "Suggest sending replies",
        "Ask me first",
        "Save a draft",
        "Send a reply",
        "Never create tasks from email.",
        "Stage suggestions for your review (default).",
        "Auto-add bills and hard deadlines; stage the rest.",
        "Auto-add anything your assistant is confident about.",
    ] {
        assert!(html.contains(text), "missing {text}: {html}");
    }
    assert!(
        !html.contains("Let your assistant draft email replies without asking"),
        "legacy draft toggle should be removed: {html}"
    );
    // Ask me first section sits after Replies.
    assert!(
        html.find("aria-label=\"Replies\"").unwrap()
            < html.find("aria-label=\"Ask me first\"").unwrap()
    );
}

#[test]
fn ask_first_lists_every_declared_switch_once_in_spec_order_and_defaults_on() {
    // Out-of-order input with a duplicate key and a missing `ask` field.
    let parsed = model::parse_ask_first(&json!([
        {"key": "delete", "label": "Delete"},
        {"key": "send_reply", "label": "Send a reply", "ask": true},
        {"key": "save_draft", "label": "Save a draft"},
        {"key": "send_reply", "label": "Send a reply", "ask": false},
    ]));
    assert_eq!(
        parsed.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
        ["save_draft", "send_reply", "delete"]
    );
    assert!(parsed.iter().all(|s| s.ask), "missing ask defaults on: {parsed:?}");
}

#[test]
fn switch_state_follows_the_settings() {
    let on = render(
        json!({"alertsEnabled":true,"quietHoursEnabled":true,
            "quietHoursStart":"22:00","quietHoursEnd":"07:00",
            "enabled":true,"mode":"off","createTasks":true,"suggestReplies":true,
            "draftReplies":true,"autoSend":true}),
        default_switches(),
        false,
    );
    assert_eq!(on.matches("checked").count(), 9, "{on}");
    let off = render(
        json!({"alertsEnabled":false,"quietHoursEnabled":false,
            "quietHoursStart":"22:00","quietHoursEnd":"07:00",
            "enabled":false,"mode":"auto","createTasks":false,"suggestReplies":false,
            "draftReplies":false,"autoSend":false}),
        vec![
            AskFirstSwitch {
                key: "save_draft".into(),
                label: "Save a draft".into(),
                ask: false,
            },
            AskFirstSwitch {
                key: "send_reply".into(),
                label: "Send a reply".into(),
                ask: false,
            },
        ],
        false,
    );
    assert!(!off.contains("checked"), "{off}");
}

#[test]
fn failed_ask_first_save_shows_error_under_section_and_keeps_saved_state() {
    let html = view! {
        <AskFirstSection
            switches=default_switches()
            busy=Signal::derive(|| false)
            save_failed=true
            on_toggle=Callback::new(|_| {})/>
    }
    .to_html();
    assert!(html.contains("role=\"alert\""), "{html}");
    assert!(html.contains("Could not save your ask-first choice"), "{html}");
    // Both switches remain checked (the saved state).
    assert_eq!(html.matches("checked").count(), 2, "{html}");
}

#[test]
fn stored_trusted_auto_tier_folds_to_save_draft_off_once_only() {
    let mut switches = default_switches();
    let mut stored_tier = "trusted_auto".to_string();
    let mut calls: Vec<(String, String, Value)> = Vec::new();

    let folded = model::fold_draft_policy_with(
        &json!({"tier": stored_tier}),
        &mut switches,
        |method, path, body| {
            calls.push((method.into(), path.into(), body.clone()));
            if path == "/draft-policy" {
                stored_tier = body["tier"].as_str().unwrap().into();
            }
            Ok(())
        },
    );
    assert!(folded);
    assert!(!switches.iter().find(|s| s.key == "save_draft").unwrap().ask);
    assert_eq!(stored_tier, "ask_each_time");
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], ("PUT".into(), "/ask-first/save_draft".into(), json!({"ask": false})));
    assert_eq!(calls[1], ("PUT".into(), "/draft-policy".into(), json!({"tier": "ask_each_time"})));

    // Person turns "Save a draft" back on; a second load must not fold again.
    switches.iter_mut().find(|s| s.key == "save_draft").unwrap().ask = true;
    calls.clear();
    let folded_again = model::fold_draft_policy_with(
        &json!({"tier": stored_tier}),
        &mut switches,
        |method, path, body| {
            calls.push((method.into(), path.into(), body));
            Ok(())
        },
    );
    assert!(!folded_again);
    assert!(calls.is_empty());
    assert!(switches.iter().find(|s| s.key == "save_draft").unwrap().ask);
}

#[test]
fn each_choice_saves_through_its_own_route() {
    assert_eq!(
        model::save_request("alertsEnabled", &json!(false)),
        Some(("PUT", "/alert-settings", json!({"enabled":false})))
    );
    assert_eq!(
        model::save_request("quietHoursEnabled", &json!(true)),
        Some(("PUT", "/alert-settings", json!({"quietHours":{"enabled":true}})))
    );
    assert_eq!(
        model::save_request("quietHoursStart", &json!("21:30")),
        Some(("PUT", "/alert-settings", json!({"quietHours":{"start":"21:30"}})))
    );
    assert_eq!(
        model::save_request("quietHoursEnd", &json!("06:30")),
        Some(("PUT", "/alert-settings", json!({"quietHours":{"end":"06:30"}})))
    );
    assert_eq!(
        model::save_request("enabled", &json!(false)),
        Some(("PUT", "/briefing-source", json!({"enabled":false})))
    );
    assert_eq!(
        model::save_request("mode", &json!("auto")),
        Some(("PUT", "/task-creation-mode", json!({"mode":"auto"})))
    );
    assert_eq!(
        model::save_request("autoSend", &json!(true)),
        Some(("PATCH", "/briefing-settings", json!({"autoSend":true})))
    );
    assert_eq!(
        model::ask_first_save_request("send_reply", false),
        ("PUT", "/ask-first/send_reply".into(), json!({"ask": false}))
    );
    assert_eq!(model::save_request("tier", &json!("trusted_auto")), None);
    assert_eq!(model::save_request("bogus", &json!(1)), None);
}
