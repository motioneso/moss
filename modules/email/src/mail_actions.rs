//! Gmail mail action chat tools (`email.markRead`, `email.archive`, `email.label`, `email.trash`).
//!
//! Email owns the tool declarations, approval switches and card entrypoints. Every Gmail API
//! call goes through Connectors' public API (`prepareChatAction` and `runMailAction`), so a
//! missing Connectors package or missing Google connection fails closed before any card.
use crate::{Error, Result};
use moss_module_sdk::{Client, Host};
use serde_json::{json, Value};

pub fn is_mail_action(tool: &str) -> bool {
    matches!(
        tool,
        "email.markRead" | "email.archive" | "email.label" | "email.trash"
    )
}

pub fn prepare(host: &impl Host, input: &Value) -> Result<Value> {
    let tool = input["tool"].as_str().unwrap_or("");
    if !is_mail_action(tool) {
        return Err(Error::new(400, "Unknown email action"));
    }
    Client(host)
        .api("connectors", "prepareChatAction", input.clone())
        .map_err(|e| Error::new(409, e.message))
}

pub fn run(host: &impl Host, tool: &str, parameters: &Value) -> Result<Value> {
    if !is_mail_action(tool) {
        return Err(Error::new(404, "Email tool is unavailable"));
    }
    Client(host)
        .api(
            "connectors",
            "runMailAction",
            json!({
                "tool": tool,
                "parameters": parameters,
            }),
        )
        .map_err(|e| Error::new(500, e.message))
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
    fn all_four_mail_action_tools_delegate_prepare_and_run_to_connectors() {
        for (tool, params) in [
            (
                "email.markRead",
                json!({"messageIds": ["c1"], "read": true}),
            ),
            ("email.archive", json!({"messageIds": ["c1"]})),
            (
                "email.label",
                json!({"messageIds": ["c1"], "label": "Receipts"}),
            ),
            ("email.trash", json!({"messageIds": ["c1"]})),
        ] {
            let prep_host = FakeConnectors {
                calls: RefCell::new(Vec::new()),
                reply: json!({"title": "Confirm?", "fields": [{"label": "From", "value": "Ann"}]}),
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
            assert_eq!(card["title"], "Confirm?");
            assert_eq!(prep_host.calls.borrow()[0].0, "prepareChatAction");

            let run_host = FakeConnectors {
                calls: RefCell::new(Vec::new()),
                reply: json!({
                    "data": {
                        "ok": true,
                        "count": 1,
                        "changed": [{"label": "Weekly notes", "before": "In Inbox", "after": "Done"}]
                    }
                }),
            };
            let out_raw = crate::handle(
                &run_host,
                "tool",
                &json!({"tool": tool, "parameters": params}).to_string(),
            )
            .unwrap();
            let out: Value = serde_json::from_str(&out_raw).unwrap();
            assert_eq!(out["data"]["ok"], true);
            assert_eq!(out["data"]["changed"][0]["after"], "Done");
            assert_eq!(run_host.calls.borrow()[0].0, "runMailAction");
            assert_eq!(run_host.calls.borrow()[0].1["tool"], tool);
        }
    }

    #[test]
    fn unknown_mail_action_is_rejected() {
        let host = FakeConnectors {
            calls: RefCell::new(Vec::new()),
            reply: json!({}),
        };
        assert!(prepare(
            &host,
            &json!({"tool": "email.deleteForever", "parameters": {}})
        )
        .is_err());
        assert!(run(&host, "email.deleteForever", &json!({})).is_err());
    }
}
