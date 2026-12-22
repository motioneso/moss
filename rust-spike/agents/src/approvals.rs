//! Whether a Moss tool call runs at once, asks a person, or runs under YOLO.
//!
//! Port of `resolvePolicy` (`packages/ai/src/gateway/policy.ts`) and the route choice in
//! `planCall` (`packages/ai/src/gateway/gateway.ts`). The database lookups those make (family
//! manifest, stored tier, YOLO switch, conversation taint) are passed in already resolved, so
//! this stays a pure function the parity check can drive.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Read,
    Write,
    Outbound,
    Destructive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    TrustedAuto,
    AlwaysConfirm,
}

/// A tool's action family as the module declares it, plus the person's stored choice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FamilyFacts {
    pub default_tier: Tier,
    pub allowed_tiers: Vec<Tier>,
    pub stored_tier: Option<Tier>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolFacts {
    pub risk: Risk,
    #[serde(default)]
    pub is_external: bool,
    /// `auto` lets a trusted family run it with no card.
    #[serde(default)]
    pub execution_auto: bool,
    #[serde(default)]
    pub confirm_under_yolo: bool,
    /// The declared family, if any; `None` inside `Some` means declared but unreadable.
    #[serde(default)]
    pub family: Option<Option<FamilyFacts>>,
    /// The tool's per-person "ask me first" switch, when its module declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switch: Option<SwitchFacts>,
}

/// What the module declared about a switched tool. Only the switch's key and how the tool's
/// recipients are fixed travel here; whether the switch is on is read fresh for every call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchFacts {
    pub key: String,
    /// Recipients are always chosen by Moss (new email, forward).
    #[serde(default)]
    pub open_recipients: bool,
    /// Input field whose non-empty list makes one call open-recipient (event guests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_recipients_field: Option<String>,
}

impl SwitchFacts {
    /// Whether this call sends to an address Moss chose rather than one the original fixed.
    pub fn open_for(&self, arguments: &serde_json::Value) -> bool {
        self.open_recipients
            || self.open_recipients_field.as_deref().is_some_and(|field| {
                arguments
                    .get(field)
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|list| !list.is_empty())
            })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CallFacts {
    #[serde(default)]
    pub force_confirm: bool,
    #[serde(default)]
    pub confirm_when_tainted: bool,
    #[serde(default)]
    pub per_call_resolved: bool,
    #[serde(default)]
    pub confirm_override: bool,
    #[serde(default)]
    pub sorted_safe: bool,
    #[serde(default)]
    pub yolo: bool,
    /// Outside content entered this conversation.
    #[serde(default)]
    pub tainted: bool,
    /// The person marked that outside content as trusted.
    #[serde(default)]
    pub marked: bool,
    /// For a switched tool: whether the person's switch is on. Missing reads as on.
    #[serde(default)]
    pub ask_first: Option<bool>,
    /// For a switched tool: this call sends to an address Moss chose.
    #[serde(default)]
    pub open_recipients: bool,
    /// The person's "Ask before deleting" switch. Missing reads as on.
    #[serde(default)]
    pub ask_delete: Option<bool>,
    /// The person's "Ask before sending" switch. Missing reads as on.
    #[serde(default)]
    pub ask_send: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Route {
    AutoRun,
    Confirm,
    YoloRun,
    YoloConfirm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Run,
    Confirm,
}

pub fn resolve_policy(
    tool: &ToolFacts,
    call: &CallFacts,
    sorted_safe: bool,
    tainted: bool,
) -> Policy {
    if tainted && call.confirm_when_tainted {
        return Policy::Confirm;
    }
    match tool.risk {
        Risk::Read => return Policy::Run,
        Risk::Destructive => return Policy::Confirm,
        _ => {}
    }
    if sorted_safe && tool.is_external && !tainted {
        return if call.confirm_override {
            Policy::Confirm
        } else {
            Policy::Run
        };
    }
    if tool.risk == Risk::Outbound || call.confirm_override {
        return Policy::Confirm;
    }
    if call.per_call_resolved {
        return if tainted {
            Policy::Confirm
        } else {
            Policy::Run
        };
    }
    let Some(Some(family)) = &tool.family else {
        return Policy::Confirm;
    };
    let tier = family.stored_tier.unwrap_or(family.default_tier);
    if tier == Tier::TrustedAuto
        && tool.execution_auto
        && family.allowed_tiers.contains(&Tier::TrustedAuto)
    {
        Policy::Run
    } else {
        Policy::Confirm
    }
}

/// Whether YOLO may run this tool with no card. Fails closed.
pub fn family_allows_auto_run(tool: &ToolFacts, per_call_resolved: bool) -> bool {
    if tool.risk == Risk::Destructive || tool.confirm_under_yolo {
        return false;
    }
    if tool.is_external {
        return match &tool.family {
            None => true,
            Some(None) => false,
            Some(Some(f)) => f.allowed_tiers.contains(&Tier::TrustedAuto),
        };
    }
    // Outbound first: a per-call resolution never lets unattended mode send something out.
    if tool.risk == Risk::Outbound {
        return false;
    }
    if per_call_resolved {
        return true;
    }
    match &tool.family {
        Some(Some(f)) => tool.execution_auto && f.allowed_tiers.contains(&Tier::TrustedAuto),
        _ => false,
    }
}

/// What a switched tool does. Rows 2-4 of the decision table: the switch on asks (YOLO and
/// the risk class do not matter), the switch off asks only when Moss chose the recipient and the
/// chat holds outside content, otherwise it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchedDecision {
    Card,
    Run,
}

pub fn route_switched(ask_first: bool, open_recipients: bool, tainted: bool) -> SwitchedDecision {
    if ask_first || (open_recipients && tainted) {
        SwitchedDecision::Card
    } else {
        SwitchedDecision::Run
    }
}

pub fn route(tool: &ToolFacts, call: &CallFacts) -> Route {
    if call.force_confirm {
        return Route::Confirm;
    }
    if tool.risk == Risk::Read && !call.confirm_when_tainted {
        return Route::AutoRun;
    }
    // The one narrow lift: only a tool that declared a switch, and only for a call the shell
    // resolved with the person's own switch. No saved choice means ask.
    if tool.switch.is_some() && tool.risk != Risk::Read {
        return match route_switched(
            call.ask_first.unwrap_or(true),
            call.open_recipients,
            call.tainted,
        ) {
            SwitchedDecision::Card => Route::Confirm,
            SwitchedDecision::Run => Route::AutoRun,
        };
    }
    // Deletes and sends ask, under YOLO too, while the person's switch is on. A tool marked
    // `confirm_under_yolo` has its own reason to ask, which no switch lifts.
    let ask = match tool.risk {
        Risk::Destructive => Some(call.ask_delete),
        Risk::Outbound => Some(call.ask_send),
        _ => None,
    };
    let Some(ask) = ask else {
        return route_change(tool, call);
    };
    if ask.unwrap_or(true) || tool.confirm_under_yolo {
        return if call.yolo {
            Route::YoloConfirm
        } else {
            Route::Confirm
        };
    }
    // Switch off: the call is treated like any other change.
    let change = ToolFacts {
        risk: Risk::Write,
        ..tool.clone()
    };
    route_change(&change, call)
}

/// The rules for a call no switch decides.
fn route_change(tool: &ToolFacts, call: &CallFacts) -> Route {
    let yolo = tool.risk != Risk::Read && call.yolo;
    let yolo_runs =
        yolo && !call.confirm_override && family_allows_auto_run(tool, call.per_call_resolved);
    if yolo {
        // Ben's 2026-10-11 ruling (#3417) & F116 §3.4: YOLO beats the outside-content mark for
        // writes, while explicit confirmation overrides still ask (`YoloConfirm`).
        return if yolo_runs {
            Route::YoloRun
        } else {
            Route::YoloConfirm
        };
    }
    // With YOLO off, once outside content enters the conversation (`call.tainted`), every
    // non-read action (and any `confirm_when_tainted` read) asks first.
    if call.tainted {
        return Route::Confirm;
    }
    match resolve_policy(tool, call, call.sorted_safe, false) {
        Policy::Run => Route::AutoRun,
        Policy::Confirm => Route::Confirm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(risk: Risk) -> ToolFacts {
        ToolFacts {
            risk,
            is_external: false,
            execution_auto: true,
            confirm_under_yolo: false,
            switch: None,
            family: Some(Some(FamilyFacts {
                default_tier: Tier::TrustedAuto,
                allowed_tiers: vec![Tier::TrustedAuto, Tier::AlwaysConfirm],
                stored_tier: None,
            })),
        }
    }

    #[test]
    fn reads_run_and_destructive_always_asks() {
        let c = CallFacts::default();
        assert_eq!(route(&tool(Risk::Read), &c), Route::AutoRun);
        assert_eq!(route(&tool(Risk::Destructive), &c), Route::Confirm);
        let yolo = CallFacts { yolo: true, ..c };
        assert_eq!(route(&tool(Risk::Destructive), &yolo), Route::YoloConfirm);
    }

    #[test]
    fn trusted_family_writes_run_and_outside_content_asks() {
        assert_eq!(
            route(&tool(Risk::Write), &CallFacts::default()),
            Route::AutoRun
        );
        for marked in [false, true] {
            let tainted = CallFacts {
                tainted: true,
                marked,
                ..Default::default()
            };
            assert_eq!(route(&tool(Risk::Write), &tainted), Route::Confirm);
            assert_eq!(route(&tool(Risk::Read), &tainted), Route::AutoRun);
        }
    }

    #[test]
    fn yolo_runs_writes_past_outside_content_while_destructive_and_outbound_always_ask() {
        for marked in [false, true] {
            let c = CallFacts {
                yolo: true,
                tainted: true,
                marked,
                ..Default::default()
            };
            assert_eq!(route(&tool(Risk::Write), &c), Route::YoloRun);
            assert_eq!(route(&tool(Risk::Destructive), &c), Route::YoloConfirm);
            assert_eq!(route(&tool(Risk::Outbound), &c), Route::YoloConfirm);
        }
    }

    #[test]
    fn missing_family_asks() {
        let mut t = tool(Risk::Write);
        t.family = None;
        assert_eq!(route(&t, &CallFacts::default()), Route::Confirm);
    }

    #[test]
    fn outbound_never_runs_unattended_even_when_resolved_per_call() {
        let tool = ToolFacts {
            risk: Risk::Outbound,
            is_external: false,
            execution_auto: true,
            confirm_under_yolo: false,
            switch: None,
            family: None,
        };
        assert!(!family_allows_auto_run(&tool, true));
        let call = CallFacts {
            yolo: true,
            per_call_resolved: true,
            ..Default::default()
        };
        assert_ne!(route(&tool, &call), Route::YoloRun);
    }

    fn switched(risk: Risk, open_recipients: bool, field: Option<&str>) -> ToolFacts {
        ToolFacts {
            switch: Some(SwitchFacts {
                key: "send_reply".into(),
                open_recipients,
                open_recipients_field: field.map(str::to_owned),
            }),
            ..tool(risk)
        }
    }

    #[test]
    fn a_switched_tool_with_the_switch_on_or_unset_gets_a_card_even_under_yolo() {
        for risk in [Risk::Write, Risk::Outbound, Risk::Destructive] {
            for ask_first in [Some(true), None] {
                let call = CallFacts {
                    yolo: true,
                    per_call_resolved: true,
                    ask_first,
                    ..Default::default()
                };
                assert_eq!(route(&switched(risk, false, None), &call), Route::Confirm);
            }
        }
    }

    #[test]
    fn a_switched_tool_with_the_switch_off_runs_even_when_outbound_or_destructive() {
        for risk in [Risk::Write, Risk::Outbound, Risk::Destructive] {
            let call = CallFacts {
                ask_first: Some(false),
                ..Default::default()
            };
            assert_eq!(route(&switched(risk, false, None), &call), Route::AutoRun);
        }
    }

    #[test]
    fn an_open_recipient_call_with_outside_content_gets_a_card_even_with_the_switch_off() {
        let call = |open_recipients, tainted| CallFacts {
            ask_first: Some(false),
            open_recipients,
            tainted,
            ..Default::default()
        };
        let t = switched(Risk::Outbound, true, None);
        assert_eq!(route(&t, &call(true, true)), Route::Confirm);
        assert_eq!(route(&t, &call(true, false)), Route::AutoRun);
        assert_eq!(route(&t, &call(false, true)), Route::AutoRun);
    }

    #[test]
    fn the_recipient_field_decides_per_call() {
        let facts = SwitchFacts {
            key: "add_event".into(),
            open_recipients: false,
            open_recipients_field: Some("guests".into()),
        };
        assert!(facts.open_for(&serde_json::json!({"guests":["a@example.com"]})));
        assert!(!facts.open_for(&serde_json::json!({"guests":[]})));
        assert!(!facts.open_for(&serde_json::json!({})));
    }

    #[test]
    fn a_tool_without_a_switch_ignores_the_switch_facts() {
        let call = CallFacts {
            ask_first: Some(false),
            ..Default::default()
        };
        assert_eq!(route(&tool(Risk::Destructive), &call), Route::Confirm);
        assert_eq!(route(&tool(Risk::Outbound), &call), Route::Confirm);
    }

    #[test]
    fn email_forward_and_send_new_with_switch_off_still_card_when_chat_holds_outside_content() {
        let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../modules/email/moss.module.json");
        let manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(manifest_path).unwrap()).unwrap();
        let build_facts = |name: &str| {
            let decl = &manifest["tools"][name];
            let sw = &decl["approvalSwitch"];
            ToolFacts {
                switch: Some(SwitchFacts {
                    key: sw["key"].as_str().unwrap().into(),
                    open_recipients: sw["openRecipients"].as_bool().unwrap_or(false),
                    open_recipients_field: sw["openRecipientsField"].as_str().map(str::to_owned),
                }),
                ..tool(Risk::Outbound)
            }
        };

        for open_tool in ["email.forward", "email.sendNew"] {
            let facts = build_facts(open_tool);
            let sw = facts.switch.as_ref().unwrap();
            assert!(
                sw.open_recipients,
                "{open_tool} must declare openRecipients: true in manifest"
            );
            let tainted_call = CallFacts {
                ask_first: Some(false),
                open_recipients: sw.open_for(&serde_json::json!({})),
                tainted: true,
                ..Default::default()
            };
            assert_eq!(
                route(&facts, &tainted_call),
                Route::Confirm,
                "{open_tool} must still card in a tainted chat even when its switch is off"
            );
            let clean_call = CallFacts {
                ask_first: Some(false),
                open_recipients: sw.open_for(&serde_json::json!({})),
                tainted: false,
                ..Default::default()
            };
            assert_eq!(route(&facts, &clean_call), Route::AutoRun, "{open_tool}");
        }

        // Reply-all has fixed recipients from the saved message, so switch off runs even when tainted.
        let reply_all = build_facts("email.replyAll");
        let reply_all_call = CallFacts {
            ask_first: Some(false),
            open_recipients: reply_all
                .switch
                .as_ref()
                .unwrap()
                .open_for(&serde_json::json!({})),
            tainted: true,
            ..Default::default()
        };
        assert_eq!(route(&reply_all, &reply_all_call), Route::AutoRun);
    }

    #[test]
    fn a_send_asks_however_it_is_classed() {
        let outside = |family: Option<Option<FamilyFacts>>| ToolFacts {
            is_external: true,
            family,
            ..tool(Risk::Outbound)
        };
        let auto_group = Some(Some(FamilyFacts {
            default_tier: Tier::TrustedAuto,
            allowed_tiers: vec![Tier::TrustedAuto],
            stored_tier: None,
        }));
        let yolo = CallFacts {
            yolo: true,
            ..Default::default()
        };
        // An outside tool with no approval group, then one whose group allows automatic running.
        assert_eq!(route(&outside(None), &yolo), Route::YoloConfirm);
        assert_eq!(
            route(&outside(auto_group.clone()), &yolo),
            Route::YoloConfirm
        );
        // A send already sorted as safe still asks with auto-approve off.
        let sorted = CallFacts {
            sorted_safe: true,
            ..Default::default()
        };
        assert_eq!(route(&outside(auto_group), &sorted), Route::Confirm);
    }

    #[test]
    fn each_switch_off_lifts_only_its_own_kind() {
        let ask = |risk, ask_delete, ask_send, yolo| {
            let call = CallFacts {
                ask_delete,
                ask_send,
                yolo,
                ..Default::default()
            };
            route(&tool(risk), &call)
        };
        for on in [None, Some(true)] {
            assert_eq!(
                ask(Risk::Destructive, on, Some(false), true),
                Route::YoloConfirm
            );
            assert_eq!(
                ask(Risk::Outbound, Some(false), on, true),
                Route::YoloConfirm
            );
        }
        assert_eq!(
            ask(Risk::Destructive, Some(false), None, true),
            Route::YoloRun
        );
        assert_eq!(ask(Risk::Outbound, None, Some(false), true), Route::YoloRun);
        // Auto-approve off: the rules for a change apply.
        assert_eq!(
            ask(Risk::Destructive, Some(false), None, false),
            Route::AutoRun
        );
        assert_eq!(
            ask(Risk::Outbound, None, Some(false), false),
            Route::AutoRun
        );
    }

    #[test]
    fn a_switch_off_keeps_every_other_reason_to_ask() {
        let off = CallFacts {
            ask_delete: Some(false),
            ask_send: Some(false),
            ..Default::default()
        };
        for risk in [Risk::Destructive, Risk::Outbound] {
            let tainted = CallFacts {
                tainted: true,
                ..off.clone()
            };
            assert_eq!(route(&tool(risk), &tainted), Route::Confirm);
            let asked = CallFacts {
                yolo: true,
                confirm_override: true,
                ..off.clone()
            };
            assert_eq!(route(&tool(risk), &asked), Route::YoloConfirm);
            let marked = ToolFacts {
                confirm_under_yolo: true,
                ..tool(risk)
            };
            let yolo = CallFacts {
                yolo: true,
                ..off.clone()
            };
            assert_eq!(route(&marked, &yolo), Route::YoloConfirm);
            assert_eq!(route(&marked, &off), Route::Confirm);
        }
    }
}
