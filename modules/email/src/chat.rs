//! Chat reply tools (`email.draftReply` and `email.sendReply`).
//!
//! Email owns the tool declarations and the Ask me first switches. Every provider effect goes
//! through Connectors' public API, so a missing Connectors package fails closed.
use crate::{compose, mail_actions, Error, Result};
use moss_module_sdk::{Client, Host};
use serde_json::{json, Value};

pub fn prepare(host: &impl Host, input: &Value) -> Result<Value> {
    let tool = input["tool"].as_str().unwrap_or("");
    if mail_actions::is_mail_action(tool) {
        return mail_actions::prepare(host, input);
    }
    if compose::is_compose_tool(tool) {
        return compose::prepare(host, input);
    }
    match tool {
        "email.sendReply" | "email.draftReply" => {}
        _ => return Err(Error::new(400, "Unknown email action")),
    }
    Client(host)
        .api("connectors", "prepareChatAction", input.clone())
        .map_err(|e| Error::new(409, e.message))
}

pub fn run(host: &impl Host, tool: &str, input: &Value) -> Result<Value> {
    let parameters = &input["parameters"];
    if mail_actions::is_mail_action(tool) {
        return mail_actions::run(host, tool, parameters);
    }
    if compose::is_compose_tool(tool) {
        return compose::run(host, tool, input);
    }
    match tool {
        "email.draftReply" => {
            let result = Client(host)
                .api(
                    "connectors",
                    "draftEmailReply",
                    json!({"parameters": parameters}),
                )
                .map_err(|e| Error::new(500, e.message))?;
            Ok(completed_draft(parameters, result))
        }
        "email.sendReply" => {
            let result = Client(host)
                .api(
                    "connectors",
                    "sendEmailReply",
                    json!({
                        "parameters": parameters,
                        "approvalVersion": input["approvalVersion"],
                    }),
                )
                .map_err(|e| Error::new(500, e.message))?;
            Ok(completed_send(parameters, result))
        }
        _ => Err(Error::new(404, "Email tool is unavailable")),
    }
}

pub fn completed_draft(parameters: &Value, mut result: Value) -> Value {
    if result["data"]["ok"] == true {
        let body = parameters["body"].as_str().unwrap_or("");
        let after = if body.len() <= 8192 {
            body.to_string()
        } else {
            let mut end = 8100;
            while !body.is_char_boundary(end) {
                end -= 1;
            }
            format!("{} … (open your mailbox for the full draft)", &body[..end])
        };
        result["data"]["changed"] =
            json!([{"label":"Reply draft","before":"No new draft","after":after}]);
    }
    result
}

/// The done receipt for a sent reply: the whole text that went out.
pub fn completed_send(parameters: &Value, mut result: Value) -> Value {
    if result["data"]["ok"] == true {
        let body = parameters["body"].as_str().unwrap_or("");
        let after = if body.len() <= 8192 {
            body.to_string()
        } else {
            let mut end = 8100;
            while !body.is_char_boundary(end) {
                end -= 1;
            }
            format!("{} … (open your mailbox for the full reply)", &body[..end])
        };
        result["data"]["changed"] =
            json!([{"label":"Reply sent","before":"Not sent","after":after}]);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct FakeConnectors {
        calls: RefCell<Vec<(String, String, Value)>>,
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
            let args = params["parameters"].clone();
            self.calls.borrow_mut().push((resource.into(), name, args));
            Ok(self.reply.clone())
        }
    }

    #[test]
    fn email_send_reply_sends_through_connectors_public_api_with_done_receipt() {
        let host = FakeConnectors {
            calls: RefCell::new(Vec::new()),
            reply: json!({"data":{"ok":true,"mode":"sent","messageId":"m1"}}),
        };
        let payload = json!({
            "tool": "email.sendReply",
            "parameters": {"cacheMessageId": "c1", "body": "On my way."},
            "approvalVersion": "ver-123"
        });
        let raw = crate::handle(&host, "tool", &payload.to_string()).unwrap();
        let out: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(out["data"]["ok"], true);
        assert_eq!(out["data"]["changed"][0]["label"], "Reply sent");
        assert_eq!(out["data"]["changed"][0]["after"], "On my way.");
        let calls = host.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, "sendEmailReply");
        assert_eq!(calls[0].2["parameters"]["cacheMessageId"], "c1");
        assert_eq!(calls[0].2["approvalVersion"], "ver-123");
    }

    #[test]
    fn email_draft_reply_drafts_through_connectors_public_api_with_done_receipt() {
        let host = FakeConnectors {
            calls: RefCell::new(Vec::new()),
            reply: json!({"data":{"ok":true,"mode":"drafted","draftId":"d1"}}),
        };
        let payload = json!({
            "tool": "email.draftReply",
            "parameters": {"cacheMessageId": "c1", "body": "Draft text."}
        });
        let raw = crate::handle(&host, "tool", &payload.to_string()).unwrap();
        let out: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(out["data"]["ok"], true);
        assert_eq!(out["data"]["changed"][0]["label"], "Reply draft");
        assert_eq!(out["data"]["changed"][0]["after"], "Draft text.");
        let calls = host.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, "draftEmailReply");
        assert_eq!(calls[0].2["parameters"]["cacheMessageId"], "c1");
    }

    #[test]
    fn prepare_chat_action_delegates_to_connectors_and_rejects_unknown_tools() {
        let host = FakeConnectors {
            calls: RefCell::new(Vec::new()),
            reply: json!({"title":"Send this reply?","fields":[],"content":"Hi","version":"v1"}),
        };
        let raw = crate::handle(
            &host,
            "api",
            &json!({
                "name": "prepareChatAction",
                "parameters": {"tool":"email.sendReply","parameters":{"cacheMessageId":"c1","body":"Hi"}}
            })
            .to_string(),
        )
        .unwrap();
        let card: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(card["title"], "Send this reply?");
        assert_eq!(host.calls.borrow()[0].1, "prepareChatAction");

        assert!(prepare(&host, &json!({"tool":"email.bogus","parameters":{}})).is_err());
    }

    #[test]
    fn long_unicode_drafts_keep_their_done_receipt() {
        let data = completed_draft(
            &json!({"body":"🥦".repeat(4000)}),
            json!({"data":{"ok":true}}),
        );
        let after = data["data"]["changed"][0]["after"].as_str().unwrap();
        assert!(after.len() <= 8192);
        assert!(after.ends_with("(open your mailbox for the full draft)"));
    }

    #[test]
    fn failed_send_gets_no_done_receipt() {
        let failed = json!({"data":{"ok":false}});
        assert_eq!(
            completed_send(&json!({"body":"hi"}), failed.clone()),
            failed
        );
    }
}
