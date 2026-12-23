use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub display_name: String,
    pub status: String,
    pub relationship_summary: Option<String>,
    pub context_summary: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: String,
    pub candidate_kind: String,
    pub suggested_display_name: Option<String>,
    pub reason_summary: Option<String>,
    #[serde(deserialize_with = "confidence")]
    pub confidence: f64,
    pub status: String,
}
impl Candidate {
    pub fn destructive(&self) -> bool {
        matches!(
            self.candidate_kind.as_str(),
            "merge_people" | "split_identity"
        )
    }
    pub fn label(&self) -> &'static str {
        match self.candidate_kind.as_str() {
            "create_person" => "New person",
            "link_identity" => "Link to a person",
            "merge_people" => "Merge people",
            "split_identity" => "Split a person",
            _ => "Match",
        }
    }
    /// What the match would do, why, and how sure Moss is.
    pub fn detail(&self) -> String {
        let reason = self.reason_summary.as_deref().unwrap_or_default();
        let sure = format!("{:.0}% sure", self.confidence * 100.0);
        [self.label(), reason, &sure]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}
#[derive(Clone, Debug, Deserialize)]
pub struct Directory {
    pub name: String,
    pub path: String,
}
#[derive(Clone, Default)]
pub struct ReadState<T> {
    pub value: Option<T>,
    pub error: bool,
    pub loading: bool,
}
impl<T> ReadState<T> {
    pub fn loading() -> Self {
        Self {
            value: None,
            error: false,
            loading: true,
        }
    }
    pub fn result(value: Result<T, ()>) -> Self {
        Self {
            error: value.is_err(),
            value: value.ok(),
            loading: false,
        }
    }
}

fn confidence<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .ok_or_else(|| serde::de::Error::custom("Invalid confidence"))
}

/// A folder path as shown on screen. An account's own notes folder is stored under its id, so that
/// part reads "Moss notes".
pub fn folder_label(path: &str) -> String {
    path.split('/')
        .map(|part| {
            if is_account_id(part) {
                "Moss notes"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn is_account_id(part: &str) -> bool {
    part.len() == 36
        && part.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_numeric_strings_keep_match_confidence_and_destructive_review() {
        let c: Candidate = serde_json::from_value(serde_json::json!({"id":"id","candidateKind":"merge_people","suggestedDisplayName":null,"reasonSummary":null,"confidence":"0.75","status":"pending"})).unwrap();
        assert_eq!(c.confidence, 0.75);
        assert!(c.destructive());
        assert_eq!(c.detail(), "Merge people · 75% sure");
    }

    #[test]
    fn hides_the_account_id_and_keeps_other_names() {
        let id = "3dcafd6b-17b4-4bf6-9d2e-2c3541c252d4";
        assert_eq!(folder_label(id), "Moss notes");
        assert_eq!(folder_label(&format!("{id}/People")), "Moss notes/People");
        assert_eq!(folder_label("Work/People-2026"), "Work/People-2026");
    }
}
