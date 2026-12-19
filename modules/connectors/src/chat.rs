//! Adapt the shared chat envelope to the saved-message reply preview.
use crate::{email_writes, Error, Result};
use moss_module_sdk::Host;
use serde_json::{json, Value};

pub fn prepare(host: &impl Host, input: &Value) -> Result<Value> {
    let (action, title) = match input["tool"].as_str() {
        Some("email.sendReply") => ("Send reply", "Send this reply?"),
        Some("email.draftReply") => ("Save reply draft", "Save this draft?"),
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
