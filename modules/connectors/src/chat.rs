//! Adapt the shared chat envelope to the saved-message reply preview and Gmail mail actions.
use crate::{email_writes, mail_actions, Error, Result};
use moss_module_sdk::Host;
use serde_json::{json, Value};

pub fn prepare(host: &impl Host, input: &Value) -> Result<Value> {
    let tool = input["tool"].as_str().unwrap_or("");
    if matches!(
        tool,
        "email.markRead" | "email.archive" | "email.label" | "email.trash"
    ) {
        return mail_actions::prepare(host, tool, &input["parameters"]);
    }
    if matches!(
        tool,
        "email.sendNew" | "email.replyAll" | "email.forward" | "email.draftNew"
    ) {
        return email_writes::prepare_compose(host, tool, &input["parameters"]);
    }
    let (action, title) = match tool {
        "email.sendReply" => ("Send reply", "Send this reply?"),
        "email.draftReply" => ("Save reply draft", "Save this draft?"),
        _ => return Err(Error::new(400, "Unknown email action")),
    };
    let mut card = email_writes::prepare(host, &input["parameters"])?;
    let object = card.as_object_mut().unwrap();
    // The common host sets the target from module metadata. Keep the recipient under To only.
    object.remove("target");
    // The shared prepare step titles both tools "Send this reply?". Each tool says its own.
    object.insert("title".into(), json!(title));
    // The legacy preview classifies content; chat renders this field as the whole message text,
    // so the card carries the reply once, in full, and the row list drops its copy.
    let fields = card["fields"].as_array_mut().unwrap();
    let body = fields
        .iter()
        .position(|f| f["label"] == "Reply")
        .map(|at| fields.remove(at)["value"].clone());
    fields.insert(0, json!({"label":"Action","value":action}));
    card["content"] = body.unwrap_or(Value::Null);
    if card["content"].is_null() {
        card.as_object_mut().unwrap().remove("content");
    }
    Ok(card)
}
