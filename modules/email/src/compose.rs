//! Gmail compose chat tools (`email.sendNew`, `email.replyAll`, `email.forward`, `email.draftNew`).
//!
//! Email owns the tool declarations, approval switches and card entrypoints. Every Gmail API
//! call goes through Connectors' public API (`prepareChatAction` and `runComposeEmail`), so a
//! missing Connectors package or missing Google connection fails closed before any card.
use crate::{Error, Result};
use moss_module_sdk::{Client, Host};
use serde_json::{json, Value};

pub fn is_compose_tool(tool: &str) -> bool {
    matches!(
        tool,
        "email.sendNew" | "email.replyAll" | "email.forward" | "email.draftNew"
    )
}

pub fn prepare(host: &impl Host, input: &Value) -> Result<Value> {
    let tool = input["tool"].as_str().unwrap_or("");
    if !is_compose_tool(tool) {
        return Err(Error::new(400, "Unknown email action"));
    }
    Client(host)
        .api("connectors", "prepareChatAction", input.clone())
        .map_err(|e| Error::new(409, e.message))
}

pub fn run(host: &impl Host, tool: &str, input: &Value) -> Result<Value> {
    if !is_compose_tool(tool) {
        return Err(Error::new(404, "Email tool is unavailable"));
    }
    let parameters = &input["parameters"];
    let result = Client(host)
        .api(
            "connectors",
            "runComposeEmail",
            json!({
                "tool": tool,
                "parameters": parameters,
                "approvalVersion": input["approvalVersion"],
            }),
        )
        .map_err(|e| Error::new(500, e.message))?;
    Ok(completed(tool, parameters, result))
}

fn truncate_receipt(text: &str, kind: &str) -> String {
    if text.len() <= 8192 {
        text.to_string()
    } else {
        let mut end = 8100;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{} … (open your mailbox for the full {kind})", &text[..end])
    }
}

fn completed(tool: &str, parameters: &Value, mut result: Value) -> Value {
    if result["data"]["ok"] != true {
        return result;
    }
    let (label, before, after) = match tool {
        "email.sendNew" => (
            "Email sent",
            "Not sent",
            truncate_receipt(parameters["body"].as_str().unwrap_or(""), "email"),
        ),
        "email.draftNew" => (
            "Email draft",
            "No new draft",
            truncate_receipt(parameters["body"].as_str().unwrap_or(""), "draft"),
        ),
        "email.replyAll" => (
            "Reply sent",
            "Not sent",
            truncate_receipt(parameters["body"].as_str().unwrap_or(""), "reply"),
        ),
        "email.forward" => {
            let note = parameters["note"].as_str().unwrap_or("");
            let after = if note.trim().is_empty() {
                "Forwarded original email".to_string()
            } else {
                truncate_receipt(note, "forwarded email")
            };
            ("Email forwarded", "Not sent", after)
        }
        _ => return result,
    };
    result["data"]["changed"] = json!([{"label": label, "before": before, "after": after}]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct FakeConnectors {
        calls: RefCell<Vec<(String, Value)>>,
        reply: Value,
    }

    impl Host for FakeConnectors {
        fn call(
            &self,
            port: &str,
            _op: &str,
            resource: &str,
            params: Value,
        ) -> moss_module_sdk::Result<Value> {
            assert_eq!(port, "api");
            assert_eq!(resource, "connectors");
            let name = params["name"].as_str().unwrap_or("").to_string();
            self.calls
                .borrow_mut()
                .push((name, params["parameters"].clone()));
            Ok(self.reply.clone())
        }
    }

    #[test]
    fn all_four_compose_tools_delegate_prepare_and_run_with_approval_version() {
        for (tool, params, expected_label) in [
            (
                "email.sendNew",
                json!({"to": ["ann@example.com"], "subject": "Hello", "body": "Hi Ann."}),
                "Email sent",
            ),
            (
                "email.draftNew",
                json!({"to": ["ann@example.com"], "subject": "Draft", "body": "Draft body."}),
                "Email draft",
            ),
            (
                "email.replyAll",
                json!({"cacheMessageId": "c1", "body": "Count me in."}),
                "Reply sent",
            ),
            (
                "email.forward",
                json!({"cacheMessageId": "c1", "to": ["cara@example.com"], "note": "FYI"}),
                "Email forwarded",
            ),
        ] {
            let prep_host = FakeConnectors {
                calls: RefCell::new(Vec::new()),
                reply: json!({"title": "Confirm?", "fields": [], "version": "ver-1"}),
            };
            let card_raw = crate::handle(
                &prep_host,
                "api",
                &json!({
                    "name": "prepareChatAction",
                    "parameters": {"tool": tool, "parameters": params}
                })
                .to_string(),
            )
            .unwrap();
            let card: Value = serde_json::from_str(&card_raw).unwrap();
            assert_eq!(card["version"], "ver-1");
            assert_eq!(prep_host.calls.borrow()[0].0, "prepareChatAction");

            let run_host = FakeConnectors {
                calls: RefCell::new(Vec::new()),
                reply: json!({"data": {"ok": true, "mode": "sent"}}),
            };
            let out_raw = crate::handle(
                &run_host,
                "tool",
                &json!({
                    "tool": tool,
                    "parameters": params,
                    "approvalVersion": "ver-1"
                })
                .to_string(),
            )
            .unwrap();
            let out: Value = serde_json::from_str(&out_raw).unwrap();
            assert_eq!(out["data"]["ok"], true);
            assert_eq!(out["data"]["changed"][0]["label"], expected_label);
            let calls = run_host.calls.borrow();
            assert_eq!(calls[0].0, "runComposeEmail");
            assert_eq!(calls[0].1["tool"], tool);
            assert_eq!(calls[0].1["approvalVersion"], "ver-1");
        }
    }

    #[test]
    fn failed_compose_gets_no_done_receipt() {
        let failed = json!({"data": {"ok": false, "code": "mail-send-failed"}});
        assert_eq!(
            completed("email.sendNew", &json!({"body": "hi"}), failed.clone()),
            failed
        );
    }

    #[test]
    fn unknown_compose_tool_is_rejected() {
        let host = FakeConnectors {
            calls: RefCell::new(Vec::new()),
            reply: json!({}),
        };
        assert!(prepare(&host, &json!({"tool": "email.bogus", "parameters": {}})).is_err());
        assert!(run(&host, "email.bogus", &json!({})).is_err());
    }
}
