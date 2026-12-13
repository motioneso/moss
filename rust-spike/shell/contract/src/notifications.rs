//! The notification reader's wire shape and display rules, shared by the real browser.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: String,
    pub title: String,
    pub body: Option<String>,
    pub created_at: Option<String>,
    pub read_at: Option<String>,
    pub href: Option<String>,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

impl Notification {
    pub fn source_link(&self) -> Option<(&str, &str)> {
        if self.metadata.get("kind").and_then(|v| v.as_str()) == Some("upgrade_available") {
            return Some(("/settings/updates", "View changes"));
        }
        self.href
            .as_deref()
            .filter(|href| {
                href.starts_with('/')
                    && !href.starts_with("//")
                    && !href.contains('\\')
                    && !href.contains(':')
                    && !href.chars().any(char::is_control)
            })
            .map(|href| (href, "View"))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Notifications {
    pub notifications: Vec<Notification>,
    pub unread_count: u32,
    #[serde(default)]
    pub locale: NotificationLocale,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NotificationLocale {
    pub timezone: String,
    pub region: String,
    pub date_format: String,
}

impl Default for NotificationLocale {
    fn default() -> Self {
        Self {
            timezone: "America/Los_Angeles".into(),
            region: "en-US".into(),
            date_format: "24".into(),
        }
    }
}

impl Notifications {
    pub fn filtered(&self, unread: bool) -> Vec<Notification> {
        self.notifications
            .iter()
            .filter(|n| !unread || n.read_at.is_none())
            .cloned()
            .collect()
    }
}

/// Matches the old page's JavaScript \bMoss\b replacement (ASCII word boundaries).
pub fn personalize(text: &str, name: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut copied = 0;
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    for (start, _) in text.match_indices("Moss") {
        let end = start + 4;
        if text[..start].chars().next_back().is_some_and(word)
            || text[end..].chars().next().is_some_and(word)
        {
            continue;
        }
        result.push_str(&text[copied..start]);
        result.push_str(name);
        copied = end;
    }
    result.push_str(&text[copied..]);
    result
}
