//! The per-person "Ask me first" switch: its store, its manifest rules, the chat rule it forces,
//! the host's own re-check when the shell says the switch is off, and the card it shows.
mod common;
#[path = "chat_tools/fixture.rs"]
mod fixture;
use access_context::AccessContext;
use fixture::*;
use moss_module_host::{
    chat_tools::{chat_tool_rule, AskBefore, AskKind, ChatToolRule},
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
            (
                "sample.draft",
                switched("write", false, "save_draft", "Save a draft"),
            ),
            (
                "sample.reply",
                switched("outbound", true, "send_reply", "Send a reply"),
            ),
            (
                "sample.replyall",
                switched("outbound", true, "send_reply", "Send a reply"),
            ),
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
    f.host
        .set_ask_first(&f.a, MODULE, "send_reply", false)
        .unwrap();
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
    f.host
        .set_ask_first(&f.a, MODULE, "save_draft", false)
        .unwrap();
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
    f.host
        .set_ask_first(&f.b, MODULE, "save_draft", false)
        .unwrap();
    assert!(f
        .host
        .run_switch_off_chat_tool(&f.a, MODULE, "sample.draft", params())
        .is_err());
    // A tool with no switch can never be run through this door.
    assert!(f
        .host
        .run_switch_off_chat_tool(&f.a, MODULE, "sample.write", params())
        .is_err());
    f.host
        .set_ask_first(&f.a, MODULE, "save_draft", false)
        .unwrap();
    assert!(f
        .host
        .run_switch_off_chat_tool(&f.a, MODULE, "sample.draft", params())
        .is_ok());
}

#[test]
fn a_switch_off_exact_text_run_ignores_a_version_in_the_tool_input() {
    let f = base();
    f.host
        .set_ask_first(&f.a, MODULE, "send_reply", false)
        .unwrap();
    let out = f
        .host
        .run_switch_off_chat_tool(&f.a, MODULE, "sample.reply", params())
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
            (
                "sample.reply",
                switched("outbound", true, "send_reply", "Send a reply"),
            ),
            (
                "sample.trash",
                switched("destructive", true, "trash", "Delete"),
            ),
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

#[test]
fn a_send_reply_switch_turned_off_in_connectors_is_copied_once_to_email() {
    use moss_module_host::{
        registry::{Index, Source},
        trust::{self, Publisher, RegistryIdentity},
    };
    use ring::signature::KeyPair;
    use std::collections::{BTreeMap, BTreeSet};

    let f = base();
    let registry = tempfile::tempdir().unwrap();
    let keys = common::Keys::new();
    let identity = RegistryIdentity {
        id: "first-party".into(),
        name: "First party".into(),
        root_fingerprint: trust::digest(keys.root.public_key().as_ref()),
        index_keys: BTreeMap::from([("online".into(), common::Keys::public(&keys.index))]),
        publishers: BTreeMap::from([(
            "first-party".into(),
            Publisher {
                key: common::Keys::public(&keys.root),
                prefix: String::new(),
                replaces: BTreeSet::new(),
            },
        )]),
        lifted_revocations: BTreeSet::new(),
    };
    let index = Index {
        publish_reviews: Default::default(),
        serial: 1,
        expires: chrono::Utc::now() + chrono::Duration::days(1),
        signing_key: "online".into(),
        modules: vec![],
        revoked: vec![],
    };
    for (name, data, key) in [
        (
            "registry.json",
            serde_json::to_vec(&identity).unwrap(),
            &keys.root,
        ),
        (
            "index.json",
            serde_json::to_vec(&index).unwrap(),
            &keys.index,
        ),
    ] {
        std::fs::write(registry.path().join(name), &data).unwrap();
        std::fs::write(
            registry.path().join(format!("{name}.sig")),
            common::Keys::sign(key, &data),
        )
        .unwrap();
    }
    let root = common::Keys::public(&keys.root);
    let source = f
        .host
        .refresh(
            &f.a,
            Source::Folder(registry.path().into()),
            &root,
            &root,
            "first-party",
        )
        .unwrap();
    let install = |id: &str| {
        let mut m = with_switches(&[
            (
                "email.draftReply",
                switched("write", false, "save_draft", "Save a draft"),
            ),
            (
                "email.sendReply",
                switched("outbound", true, "send_reply", "Send a reply"),
            ),
        ]);
        m.id = id.into();
        let mut files = common::files(&m);
        files.insert("code/module.wasm".into(), wasm(&card(), "kv", None));
        let bytes = moss_module_host::archive::pack(&files).unwrap();
        let digest = trust::digest(&bytes);
        f.host
            .import_file(
                &f.a,
                &source,
                &bytes,
                &common::Keys::sign(&keys.root, digest.as_bytes()),
                "first-party",
                true,
            )
            .unwrap();
    };

    install("connectors");
    f.host
        .set_ask_first(&f.a, "connectors", "send_reply", false)
        .unwrap();
    install("email");

    // After the move, person A's off choice is preserved in Email; save_draft stays on;
    // person B is unaffected.
    assert!(!f.host.ask_first(&f.a, "email", "send_reply").unwrap());
    assert!(f.host.ask_first(&f.a, "email", "save_draft").unwrap());
    assert!(f.host.ask_first(&f.b, "email", "send_reply").unwrap());

    let rows = f.services.ask_first_switches(&f.a, "email").unwrap();
    assert!(!rows.iter().find(|r| r.key == "send_reply").unwrap().ask);
    assert!(rows.iter().find(|r| r.key == "save_draft").unwrap().ask);

    // Turning send_reply back on in Email sticks (the copy runs once only).
    f.host
        .set_ask_first(&f.a, "email", "send_reply", true)
        .unwrap();
    assert!(f.host.ask_first(&f.a, "email", "send_reply").unwrap());

    // Legacy `trusted_auto` draft policy folds once into `save_draft = false` behind a done
    // marker, and turning `save_draft` back on is never overwritten even if called again.
    f.host.fold_email_draft_policy_once(&f.a, true).unwrap();
    assert!(!f.host.ask_first(&f.a, "email", "save_draft").unwrap());
    assert!(f.host.ask_first(&f.b, "email", "save_draft").unwrap());
    f.host
        .set_ask_first(&f.a, "email", "save_draft", true)
        .unwrap();
    f.host.fold_email_draft_policy_once(&f.a, true).unwrap();
    assert!(f.host.ask_first(&f.a, "email", "save_draft").unwrap());
}

#[test]
fn non_email_module_cannot_call_connectors_mail_write_apis() {
    use access_context::AccessContext;
    use moss_module_host::{
        lifecycle::FileLifecycle,
        local::LocalPorts,
        manifest::Capability,
        registry::{Index, Source},
        trust::{self, Publisher, RegistryIdentity},
    };
    use ring::signature::KeyPair;
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };

    let mut caller = manifest();
    caller
        .optional_requires
        .insert("connectors".into(), ">=0.1.0, <2.0.0".parse().unwrap());
    caller.capabilities.push(Capability {
        port: "api".into(),
        operations: ["call".into()].into(),
        resources: ["connectors".into()].into(),
        allow_private: false,
    });
    let data = tempfile::tempdir().unwrap();
    let a = AccessContext::new(uuid::Uuid::new_v4(), "chat-a");
    let b = AccessContext::new(uuid::Uuid::new_v4(), "chat-b");
    let admin = AccessContext::new(uuid::Uuid::new_v4(), "chat-admin");
    let lifecycle = Arc::new(
        FileLifecycle::new(
            data.path(),
            [a.actor_user_id(), admin.actor_user_id()].into(),
        )
        .unwrap(),
    );
    let local = Arc::new(LocalPorts::new(data.path()).unwrap());
    let f = Fixture::open(
        data,
        a,
        b,
        admin,
        caller,
        card(),
        "api",
        Some(json!({
            "operation": "call",
            "resource": "connectors",
            "parameters": {"name": "sendEmailReply", "parameters": {"parameters": {}}}
        })),
        lifecycle,
        local,
    );

    let registry = tempfile::tempdir().unwrap();
    let keys = common::Keys::new();
    let identity = RegistryIdentity {
        id: "first-party".into(),
        name: "First party".into(),
        root_fingerprint: trust::digest(keys.root.public_key().as_ref()),
        index_keys: BTreeMap::from([("online".into(), common::Keys::public(&keys.index))]),
        publishers: BTreeMap::from([(
            "first-party".into(),
            Publisher {
                key: common::Keys::public(&keys.root),
                prefix: String::new(),
                replaces: BTreeSet::new(),
            },
        )]),
        lifted_revocations: BTreeSet::new(),
    };
    let index = Index {
        publish_reviews: Default::default(),
        serial: 1,
        expires: chrono::Utc::now() + chrono::Duration::days(1),
        signing_key: "online".into(),
        modules: vec![],
        revoked: vec![],
    };
    for (name, data, key) in [
        (
            "registry.json",
            serde_json::to_vec(&identity).unwrap(),
            &keys.root,
        ),
        (
            "index.json",
            serde_json::to_vec(&index).unwrap(),
            &keys.index,
        ),
    ] {
        std::fs::write(registry.path().join(name), &data).unwrap();
        std::fs::write(
            registry.path().join(format!("{name}.sig")),
            common::Keys::sign(key, &data),
        )
        .unwrap();
    }
    let root = common::Keys::public(&keys.root);
    let source = f
        .host
        .refresh(
            &f.a,
            Source::Folder(registry.path().into()),
            &root,
            &root,
            "first-party",
        )
        .unwrap();
    let mut connectors = common::manifest("1.0.0");
    connectors.id = "connectors".into();
    connectors
        .provides
        .insert("sendEmailReply".into(), "1.0.0".parse().unwrap());
    connectors
        .provides
        .insert("draftEmailReply".into(), "1.0.0".parse().unwrap());
    let mut files = common::files(&connectors);
    files.insert("code/module.wasm".into(), wasm(&card(), "kv", None));
    let bytes = moss_module_host::archive::pack(&files).unwrap();
    let digest = trust::digest(&bytes);
    f.host
        .import_file(
            &f.a,
            &source,
            &bytes,
            &common::Keys::sign(&keys.root, digest.as_bytes()),
            "first-party",
            true,
        )
        .unwrap();

    // `sample.counter` declares `optionalRequires: connectors` and `api: connectors`, yet the host
    // refuses its call to `sendEmailReply` because only Email may call Connectors mail-write APIs.
    assert!(f
        .host
        .run_chat_tool(&f.a, MODULE, "sample.read", params())
        .is_err());

    // Positive control: `email` declaring the same `optionalRequires` and `api` capability IS
    // allowed by the host to call `connectors`'s `sendEmailReply`.
    let mut email = manifest();
    email.id = "email".into();
    email
        .optional_requires
        .insert("connectors".into(), ">=0.1.0, <2.0.0".parse().unwrap());
    email.capabilities.push(Capability {
        port: "api".into(),
        operations: ["call".into()].into(),
        resources: ["connectors".into()].into(),
        allow_private: false,
    });
    let mut email_files = common::files(&email);
    email_files.insert(
        "code/module.wasm".into(),
        wasm(
            &card(),
            "api",
            Some(json!({
                "operation": "call",
                "resource": "connectors",
                "parameters": {"name": "sendEmailReply", "parameters": {"parameters": {}}}
            })),
        ),
    );
    let email_bytes = moss_module_host::archive::pack(&email_files).unwrap();
    let email_digest = trust::digest(&email_bytes);
    f.host
        .import_file(
            &f.a,
            &source,
            &email_bytes,
            &common::Keys::sign(&keys.root, email_digest.as_bytes()),
            "first-party",
            true,
        )
        .unwrap();
    assert!(f
        .host
        .run_chat_tool(&f.a, "email", "sample.read", params())
        .is_ok());
}

#[test]
fn calendar_cancel_with_guests_builds_a_red_card_listing_who_is_told() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(root.join("modules/calendar/moss.module.json")).unwrap();
    let cal: Manifest = serde_json::from_str(&text).unwrap();
    let mut delete_tool = cal.tools["calendar.deleteEvent"].clone();
    assert_eq!(delete_tool.risk, "destructive");
    delete_tool.card = Some("prepare".into());
    let f = Fixture::new(
        with_switches(&[("calendar.deleteEvent", delete_tool)]),
        json!({
            "title": "Cancel this event?",
            "fields": [
                {"label": "Event", "value": "Design review"},
                {"label": "When", "value": "2026-11-20 07:00 – 08:00 (America/Los_Angeles)"},
                {"label": "Guests told", "value": "Alice"}
            ]
        }),
        None,
    );
    let card = f
        .host
        .chat_tool_card(
            &f.a,
            MODULE,
            "calendar.deleteEvent",
            &json!({"eventId": "00000000-0000-4000-8000-000000000004"}),
        )
        .unwrap()
        .unwrap();
    assert!(card.danger, "cancel card Approve button must be red");
    assert_eq!(card.title, "Cancel this event?");
    assert!(
        card.fields
            .iter()
            .any(|field| field.label == "Guests told" && field.value == "Alice"),
        "cancel card must list who is told: {:?}",
        card.fields
    );
}

#[test]
fn a_scheduled_time_block_write_ignores_the_ask_first_switches() {
    use access_context::AccessContext;
    use moss_module_host::{
        lifecycle::FileLifecycle,
        local::LocalPorts,
        manifest::Capability,
        registry::{Index, Source},
        trust::{self, Publisher, RegistryIdentity},
    };
    use ring::signature::KeyPair;
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };

    // Load Calendar's real `calendar.createEvent` (switched on by default under `add_event`).
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(root.join("modules/calendar/moss.module.json")).unwrap();
    let cal_manifest: Manifest = serde_json::from_str(&text).unwrap();
    let mut create_tool = cal_manifest.tools["calendar.createEvent"].clone();
    assert_eq!(
        create_tool.approval_switch.as_ref().unwrap().key,
        "add_event"
    );
    create_tool.card = Some("prepare".into());

    // Install a module representing Calendar's scheduled time-block writer (calling Connectors'
    // `createCalendarEvent` public API) while `add_event` ask-first switch is ON.
    let mut cal = with_switches(&[("calendar.createEvent", create_tool)]);
    cal.optional_requires
        .insert("connectors".into(), ">=0.1.0, <2.0.0".parse().unwrap());
    cal.capabilities.push(Capability {
        port: "api".into(),
        operations: ["call".into()].into(),
        resources: ["connectors".into()].into(),
        allow_private: false,
    });
    let data = tempfile::tempdir().unwrap();
    let a = AccessContext::new(uuid::Uuid::new_v4(), "chat-a");
    let b = AccessContext::new(uuid::Uuid::new_v4(), "chat-b");
    let admin = AccessContext::new(uuid::Uuid::new_v4(), "chat-admin");
    let lifecycle = Arc::new(
        FileLifecycle::new(
            data.path(),
            [a.actor_user_id(), admin.actor_user_id()].into(),
        )
        .unwrap(),
    );
    let local = Arc::new(LocalPorts::new(data.path()).unwrap());
    let f = Fixture::open(
        data,
        a,
        b,
        admin,
        cal,
        card(),
        "api",
        Some(json!({
            "operation": "call",
            "resource": "connectors",
            "parameters": {"name": "createCalendarEvent", "parameters": {}}
        })),
        lifecycle,
        local,
    );

    // Install Connectors providing `createCalendarEvent`.
    let registry = tempfile::tempdir().unwrap();
    let keys = common::Keys::new();
    let identity = RegistryIdentity {
        id: "first-party".into(),
        name: "First party".into(),
        root_fingerprint: trust::digest(keys.root.public_key().as_ref()),
        index_keys: BTreeMap::from([("online".into(), common::Keys::public(&keys.index))]),
        publishers: BTreeMap::from([(
            "first-party".into(),
            Publisher {
                key: common::Keys::public(&keys.root),
                prefix: String::new(),
                replaces: BTreeSet::new(),
            },
        )]),
        lifted_revocations: BTreeSet::new(),
    };
    let index = Index {
        publish_reviews: Default::default(),
        serial: 1,
        expires: chrono::Utc::now() + chrono::Duration::days(1),
        signing_key: "online".into(),
        modules: vec![],
        revoked: vec![],
    };
    for (name, data, key) in [
        (
            "registry.json",
            serde_json::to_vec(&identity).unwrap(),
            &keys.root,
        ),
        (
            "index.json",
            serde_json::to_vec(&index).unwrap(),
            &keys.index,
        ),
    ] {
        std::fs::write(registry.path().join(name), &data).unwrap();
        std::fs::write(
            registry.path().join(format!("{name}.sig")),
            common::Keys::sign(key, &data),
        )
        .unwrap();
    }
    let root = common::Keys::public(&keys.root);
    let source = f
        .host
        .refresh(
            &f.a,
            Source::Folder(registry.path().into()),
            &root,
            &root,
            "first-party",
        )
        .unwrap();

    let mut connectors = common::manifest("1.0.0");
    connectors.id = "connectors".into();
    connectors
        .provides
        .insert("createCalendarEvent".into(), "1.0.0".parse().unwrap());
    let mut files = common::files(&connectors);
    files.insert("code/module.wasm".into(), wasm(&card(), "kv", None));
    let bytes = moss_module_host::archive::pack(&files).unwrap();
    let digest = trust::digest(&bytes);
    f.host
        .import_file(
            &f.a,
            &source,
            &bytes,
            &common::Keys::sign(&keys.root, digest.as_bytes()),
            "first-party",
            true,
        )
        .unwrap();

    // `add_event` switch is ON by default: chat tool refuses to run without a card.
    assert!(f.host.ask_first(&f.a, MODULE, "add_event").unwrap());
    assert!(
        f.host
            .run_chat_tool(&f.a, MODULE, "calendar.createEvent", json!({}))
            .is_err(),
        "chat createEvent must require a card while add_event switch is on"
    );

    // Scheduled time-block write goes through the cross-module API (not the chat switch) and
    // succeeds even while `add_event` is ON.
    assert!(
        f.host
            .run_chat_tool(&f.a, MODULE, "sample.read", params())
            .is_ok(),
        "scheduled time-block write must ignore the add_event ask-first switch"
    );
}

fn ask_before_fixture() -> Fixture {
    let mut extra = vec![("sample.pinerase", tool("destructive", true))];
    extra.push((
        "sample.drop",
        switched("destructive", false, "drop", "Drop"),
    ));
    Fixture::new(with_switches(&extra), card(), None)
}

fn ask_off(f: &Fixture, who: &AccessContext, tool: &str) -> bool {
    f.host
        .run_ask_off_chat_tool(who, MODULE, tool, params())
        .is_ok()
}

#[test]
fn both_ask_before_switches_start_on_and_each_person_has_their_own() {
    let f = ask_before_fixture();
    assert_eq!(f.host.ask_before(&f.a), AskBefore::default());
    f.host.set_ask_before(&f.a, AskKind::Delete, false).unwrap();
    let off = AskBefore {
        delete: false,
        send: true,
    };
    assert_eq!(f.host.ask_before(&f.a), off);
    assert_eq!(f.host.ask_before(&f.b), AskBefore::default());
    assert!(!ask_off(&f, &f.b, "sample.erase"));
}

#[test]
fn an_unreadable_ask_before_choice_reads_as_on() {
    let f = ask_before_fixture();
    f.host.set_ask_before(&f.a, AskKind::Delete, false).unwrap();
    let saved = find(f._data.path(), "ask-before.json").expect("saved switches");
    std::fs::write(saved, b"not json").unwrap();
    assert_eq!(f.host.ask_before(&f.a), AskBefore::default());
    assert!(!ask_off(&f, &f.a, "sample.erase"));
}

fn find(dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    for entry in std::fs::read_dir(dir).ok()? {
        let path = entry.ok()?.path();
        if path.is_dir() {
            if let Some(found) = find(&path, name) {
                return Some(found);
            }
        } else if path.ends_with(name) {
            return Some(path);
        }
    }
    None
}

#[test]
fn a_delete_or_send_runs_without_a_card_only_while_its_own_switch_is_off() {
    let f = ask_before_fixture();
    for tool in ["sample.erase", "sample.pinerase", "sample.send"] {
        assert!(!ask_off(&f, &f.a, tool), "{tool} ran with its switch on");
    }
    f.host.set_ask_before(&f.a, AskKind::Delete, false).unwrap();
    assert!(ask_off(&f, &f.a, "sample.erase"));
    assert!(!ask_off(&f, &f.a, "sample.send"));
    // A version-checked delete carries the version the host read at the start of the call.
    let out = f
        .host
        .run_ask_off_chat_tool(&f.a, MODULE, "sample.pinerase", params())
        .unwrap();
    assert_eq!(out["approvalVersion"], "row-v1");
    f.host.set_ask_before(&f.a, AskKind::Send, false).unwrap();
    assert!(ask_off(&f, &f.a, "sample.send"));
}

#[test]
fn the_ask_off_door_refuses_other_tools_switched_tools_and_a_saved_always_ask() {
    let f = ask_before_fixture();
    for kind in [AskKind::Delete, AskKind::Send] {
        f.host.set_ask_before(&f.a, kind, false).unwrap();
    }
    assert!(!ask_off(&f, &f.a, "sample.write"));
    assert!(!ask_off(&f, &f.a, "sample.pin"));
    assert!(!ask_off(&f, &f.a, "sample.drop"));
    f.services
        .set_action_policy(&f.a, MODULE, &[("sample.erase".to_owned(), true)].into())
        .unwrap();
    assert!(!ask_off(&f, &f.a, "sample.erase"));
}
