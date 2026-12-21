//! The per-person "Ask me first" switch: its store, its manifest rules, the chat rule it forces,
//! the host's own re-check when the shell says the switch is off, and the card it shows.
mod common;
#[path = "chat_tools/fixture.rs"]
mod fixture;
use fixture::*;
use moss_module_host::{
    chat_tools::{chat_tool_rule, ChatToolRule},
    manifest::{ApprovalSwitch, Manifest, Tool},
};
use serde_json::{json, Value};

fn switched(risk: &str, pinned: bool, key: &str, label: &str) -> Tool {
    Tool {
        approval_switch: Some(ApprovalSwitch {
            key: key.into(),
            label: label.into(),
            open_recipients: false,
            open_recipients_field: None,
        }),
        ..tool(risk, pinned)
    }
}
fn with_switches(extra: &[(&str, Tool)]) -> Manifest {
    let mut m = manifest();
    for (name, tool) in extra {
        m.tools.insert((*name).into(), tool.clone());
    }
    m
}
fn params() -> Value {
    json!({"text":"hello"})
}
fn base() -> Fixture {
    Fixture::new(
        with_switches(&[
            ("sample.draft", switched("write", false, "save_draft", "Save a draft")),
            ("sample.reply", switched("outbound", true, "send_reply", "Send a reply")),
            ("sample.replyall", switched("outbound", true, "send_reply", "Send a reply")),
        ]),
        card(),
        None,
    )
}

#[test]
fn a_key_with_no_saved_choice_reads_as_ask() {
    let f = base();
    let rows = f.services.ask_first_switches(&f.a, MODULE).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.ask), "{rows:?}");
    assert_eq!(
        rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        ["save_draft", "send_reply"]
    );
    assert!(f.host.ask_first(&f.a, MODULE, "save_draft").unwrap());
}

#[test]
fn two_tools_sharing_a_key_flip_together() {
    let f = base();
    f.host.set_ask_first(&f.a, MODULE, "send_reply", false).unwrap();
    let rows = f.services.ask_first_switches(&f.a, MODULE).unwrap();
    // One row for two tools, and it is off.
    assert_eq!(rows.iter().filter(|r| r.key == "send_reply").count(), 1);
    assert!(!rows.iter().find(|r| r.key == "send_reply").unwrap().ask);
    for tool in ["sample.reply", "sample.replyall"] {
        // Off lets the shell vouch for the call; the host accepts it only when the stored
        // switch is off, and that one switch covers both tools.
        assert!(
            f.host
                .run_switch_off_chat_tool(&f.a, MODULE, tool, params())
                .is_ok(),
            "{tool}"
        );
    }
    assert!(rows.iter().find(|r| r.key == "save_draft").unwrap().ask);
}

#[test]
fn a_manifest_with_one_key_and_two_labels_is_refused() {
    let moss = "0.1.0".parse().unwrap();
    let good = with_switches(&[
        ("sample.a", switched("write", false, "k", "Same label")),
        ("sample.b", switched("write", false, "k", "Same label")),
    ]);
    good.validate(&moss).unwrap();
    let bad = with_switches(&[
        ("sample.a", switched("write", false, "k", "One label")),
        ("sample.b", switched("write", false, "k", "Another label")),
    ]);
    let error = bad.validate(&moss).unwrap_err().to_string();
    assert!(error.contains("share its label"), "{error}");
}

#[test]
fn set_ask_first_on_an_undeclared_key_errors() {
    let f = base();
    assert!(f
        .host
        .set_ask_first(&f.a, MODULE, "not_declared", false)
        .is_err());
    assert!(f.host.set_ask_first(&f.a, MODULE, "", false).is_err());
    // Nothing was written for the bad key.
    assert!(f
        .services
        .ask_first_switches(&f.a, MODULE)
        .unwrap()
        .iter()
        .all(|r| r.ask));
}

#[test]
fn one_persons_choice_does_not_change_anothers() {
    let f = base();
    f.host.set_ask_first(&f.a, MODULE, "save_draft", false).unwrap();
    assert!(!f.host.ask_first(&f.a, MODULE, "save_draft").unwrap());
    assert!(f.host.ask_first(&f.b, MODULE, "save_draft").unwrap());
}

#[test]
fn a_switched_tool_gets_a_card_rule_even_when_it_is_a_plain_write() {
    let f = base();
    for (risk, pinned, expected) in [
        ("write", false, ChatToolRule::Card { pinned: false }),
        ("write", true, ChatToolRule::Card { pinned: true }),
        ("outbound", false, ChatToolRule::Card { pinned: false }),
        ("destructive", true, ChatToolRule::Card { pinned: true }),
    ] {
        assert_eq!(
            chat_tool_rule(&switched(risk, pinned, "k", "L"), Some(false)),
            expected
        );
    }
    // A write tool without a switch still runs unless a policy says ask.
    assert_eq!(
        chat_tool_rule(&tool("write", false), None),
        ChatToolRule::RunUnlessPolicy
    );
    // Through the host: no saved choice, so a plain `run` is refused and needs a card.
    assert!(f
        .host
        .run_chat_tool(&f.a, MODULE, "sample.draft", params())
        .is_err());
    let list = f.host.chat_tools(&f.a).unwrap();
    let draft = list.iter().find(|t| t.tool == "sample.draft").unwrap();
    assert_eq!(draft.rule, ChatToolRule::Card { pinned: false });
    assert_eq!(draft.approval_switch.as_ref().unwrap().key, "save_draft");
}

#[test]
fn the_host_refuses_switch_off_when_the_stored_switch_is_on() {
    let f = base();
    for tool in ["sample.draft", "sample.reply"] {
        assert!(
            f.host
                .run_switch_off_chat_tool(&f.a, MODULE, tool, params())
                .is_err(),
            "{tool} ran with its switch on"
        );
    }
    // Another person turning theirs off does not lift mine.
    f.host.set_ask_first(&f.b, MODULE, "save_draft", false).unwrap();
    assert!(f
        .host
        .run_switch_off_chat_tool(&f.a, MODULE, "sample.draft", params())
        .is_err());
    // A tool with no switch can never be run through this door.
    assert!(f
        .host
        .run_switch_off_chat_tool(&f.a, MODULE, "sample.write", params())
        .is_err());
    f.host.set_ask_first(&f.a, MODULE, "save_draft", false).unwrap();
    assert!(f
        .host
        .run_switch_off_chat_tool(&f.a, MODULE, "sample.draft", params())
        .is_ok());
}

#[test]
fn a_switch_off_exact_text_run_ignores_a_version_in_the_tool_input() {
    let f = base();
    f.host.set_ask_first(&f.a, MODULE, "send_reply", false).unwrap();
    let out = f
        .host
        .run_switch_off_chat_tool(
            &f.a,
            MODULE,
            "sample.reply",
            params(),
        )
        .unwrap();
    // The inputs carry no version (the closed schema refuses one), so the run succeeds only
    // because the host minted the version from its own prepare step (the fixture card's).
    assert_eq!(out["approvalVersion"], "row-v1");
    assert!(f
        .host
        .run_switch_off_chat_tool(
            &f.a,
            MODULE,
            "sample.reply",
            json!({"text":"hello","approvalVersion":"model-made-this-up"}),
        )
        .is_err());
}

#[test]
fn a_card_shows_the_modules_title_and_only_destructive_is_red() {
    let f = Fixture::new(
        with_switches(&[
            ("sample.reply", switched("outbound", true, "send_reply", "Send a reply")),
            ("sample.trash", switched("destructive", true, "trash", "Delete")),
        ]),
        json!({"title":"Send this reply?","target":"x","fields":[{"label":"To","value":"a@b"}],"version":"v1"}),
        None,
    );
    let sent = f
        .host
        .chat_tool_card(&f.a, MODULE, "sample.reply", &params())
        .unwrap()
        .unwrap();
    assert_eq!(sent.title, "Send this reply?");
    assert!(!sent.danger, "an outbound Approve must not be red");
    let trash = f
        .host
        .chat_tool_card(&f.a, MODULE, "sample.trash", &params())
        .unwrap()
        .unwrap();
    assert!(trash.danger);
}

#[test]
fn a_card_without_a_title_says_action_request() {
    let f = Fixture::new(
        with_switches(&[]),
        json!({"target":"x","fields":[{"label":"To","value":"a@b"}],"version":"v1"}),
        None,
    );
    let card = f
        .host
        .chat_tool_card(&f.a, MODULE, "sample.erase", &params())
        .unwrap()
        .unwrap();
    assert_eq!(card.title, "Action request");
}
