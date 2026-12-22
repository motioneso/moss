//! Fixed after-the-fact acceptance for plain writes, from the host-sanitized result.
use moss_shell_contract::{ChangedField, CompletedWrite};
use serde_json::Value;

pub fn from_reply(id: &str, reply: &str) -> Option<CompletedWrite> {
    let value: Value = serde_json::from_str(reply).ok()?;
    let fields = value
        .get("data")
        .and_then(|data| data.get("changed"))
        .or_else(|| value.get("changed"))?
        .as_array()?;
    if fields.is_empty() || fields.len() > 32 {
        return None;
    }
    let text = |v: &Value| -> Option<String> {
        let s = v.as_str()?;
        (s.len() <= 8192).then(|| s.to_owned())
    };
    let changed = fields
        .iter()
        .map(|f| {
            Some(ChangedField {
                label: text(&f["label"])?,
                before: text(&f["before"])?,
                after: text(&f["after"])?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    if changed.iter().any(|f| f.label.trim().is_empty()) {
        return None;
    }
    Some(CompletedWrite {
        id: id.into(),
        changed,
    })
}

/// Module tools can report a failure, or that nothing was there, inside a successful reply.
fn did_nothing(reply: &str) -> bool {
    let value: Value = serde_json::from_str(reply).unwrap_or_default();
    let nothing = |v: &Value| {
        let none = |key| v[key] == false || v[key] == 0;
        !v["error"].is_null()
            || v["status"] == "error"
            || v["ok"] == false
            || none("deleted")
            || none("removed")
    };
    nothing(&value) || nothing(&value["data"])
}

/// The record of a module delete or send that ran with no card. A tool that returns no changed
/// rows is named by the first sentence of its description.
pub fn unasked(id: &str, reply: &str, description: &str) -> Option<CompletedWrite> {
    if let Some(done) = from_reply(id, reply) {
        return Some(done);
    }
    (!did_nothing(reply)).then(|| CompletedWrite {
        id: id.into(),
        changed: vec![ChangedField {
            label: description
                .split(". ")
                .next()
                .unwrap_or(description)
                .trim_end_matches('.')
                .to_owned(),
            before: String::new(),
            after: "Done".to_owned(),
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_unasked_delete_is_recorded_even_with_no_changed_rows() {
        let done = unasked(
            "t:1",
            r#"{"deleted":true}"#,
            "Delete one saved memory. More.",
        )
        .unwrap();
        assert_eq!(done.changed[0].label, "Delete one saved memory");
        assert_eq!(done.changed[0].after, "Done");
    }

    #[test]
    fn a_delete_that_did_nothing_is_not_recorded() {
        for reply in [
            r#"{"data":{"error":"Task not found","code":"x"}}"#,
            r#"{"status":"error","code":"x","message":"no"}"#,
            r#"{"error":"Sports tool unavailable"}"#,
            r#"{"removed":false}"#,
            r#"{"data":{"removed":false}}"#,
            r#"{"data":{"deleted":false}}"#,
            r#"{"ok":false}"#,
            r#"{"removed":0}"#,
        ] {
            assert!(
                unasked("t:1", reply, "Delete a thing.").is_none(),
                "{reply}"
            );
        }
    }

    #[test]
    fn done_uses_only_complete_labelled_changes() {
        let done = from_reply(
            "t:1",
            r#"{"changed":[{"label":"Note","before":"Old","after":"New"}]}"#,
        )
        .unwrap();
        assert_eq!(done.changed[0].after, "New");
        assert_eq!(
            from_reply(
                "t:2",
                r#"{"data":{"changed":[{"label":"Note","before":"Old","after":"New"}]}}"#
            )
            .unwrap()
            .changed,
            done.changed
        );
        assert!(from_reply("t:3", r#"{"changed":[{"label":"Note","after":"New"}]}"#).is_none());
    }
}
