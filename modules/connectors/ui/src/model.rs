//! Account display rules shared by the screen and its tests.
use serde_json::Value;

/// The mail health word for one account, from its saved status and last sync.
pub fn health(account: &Value) -> &'static str {
    if !account["revokedAt"].is_null() || account["status"] == "revoked" {
        return "revoked";
    }
    if account["status"] == "error" {
        return "error";
    }
    match account["lastSyncStatus"].as_str() {
        None => "never-synced",
        Some("success") => "healthy",
        Some("partial") => "sync-partial",
        Some(_) => "sync-failed",
    }
}

/// Plain label and badge tone for a health word.
pub fn health_label(word: &str) -> (&'static str, &'static str) {
    match word {
        "healthy" => ("Healthy", "forest"),
        "sync-partial" => ("Partly synced", "amber"),
        "sync-failed" => ("Last sync failed", "red"),
        "error" => ("Needs attention", "red"),
        "revoked" => ("Revoked", "neutral"),
        _ => ("Not synced yet", "neutral"),
    }
}

pub const EMAIL_SCOPES: [&str; 6] = [
    "https://www.googleapis.com/auth/gmail.readonly",
    "https://www.googleapis.com/auth/gmail.modify",
    "https://www.googleapis.com/auth/gmail.send",
    "email.read",
    "email.modify",
    "email.send",
];
pub const CALENDAR_SCOPES: [&str; 4] = [
    "https://www.googleapis.com/auth/calendar",
    "https://www.googleapis.com/auth/calendar.readonly",
    "calendar.read",
    "calendar.write",
];

/// Whether the account holds any scope for the feature at all.
pub fn offers(account: &Value, feature: &str) -> bool {
    let wanted: &[&str] = if feature == "email" {
        &EMAIL_SCOPES
    } else {
        &CALENDAR_SCOPES
    };
    account["scopes"].as_array().is_some_and(|scopes| {
        scopes
            .iter()
            .any(|s| s.as_str().is_some_and(|s| wanted.contains(&s)))
    })
}

/// A missing choice means on.
pub fn granted(stored: &Value, feature: &str) -> bool {
    stored[feature].as_bool().unwrap_or(true)
}

/// The admin audit line for a Connections event, and its category.
pub fn audit_phrase(action: &str, metadata: &Value) -> Option<String> {
    match action {
        "connector.feature_grant.set" => {
            let feature = match metadata["feature"].as_str() {
                Some("email") => "Email",
                Some("calendar") => "Calendar",
                _ => "a feature",
            };
            let state = if metadata["enabled"].as_bool().unwrap_or(false) {
                "on"
            } else {
                "off"
            };
            Some(format!("turned {feature} {state} for a connection"))
        }
        _ => None,
    }
}

/// The audit category the action belongs to.
pub fn audit_category(action: &str) -> &'static str {
    match action.split('.').next() {
        Some("connector") | Some("connection") => "Connections",
        _ => "Other",
    }
}

/// Plain summary of the Personal-mode Google setup steps.
pub const GOOGLE_STEPS: [&str; 5] = [
    "Open Google's Personal app page while signed in as the Google account you are connecting.",
    "Pick Desktop app, accept the terms, and press Continue.",
    "Paste the Client ID and Client secret below (or load the client JSON file). Google shows the secret once.",
    "Turn on the Google Calendar API (and Gmail API if not using a Gmail app password) for this project.",
    "Press Open consent screen and approve. Copy the localhost address Google sends you to and paste it below.",
];

/// True when the loaded account list already has an active Gmail app-password IMAP connection.
pub fn has_active_gmail_imap(accounts: &[(Value, Value)]) -> bool {
    accounts.iter().any(|(account, _)| {
        account["providerId"] == "imap-gmail"
            && health(account) != "revoked"
            && account["status"] == "active"
    })
}

/// True when both pasted credentials are long enough to be real.
pub fn google_credentials_ok(client_id: &str, client_secret: &str) -> bool {
    client_id.trim().len() > 8 && client_secret.trim().len() > 6
}

/// True when the pasted address is the localhost page Google sent the browser to, with a code
/// or a refusal error so Moss can explain why Google refused.
pub fn google_redirect_ok(pasted: &str) -> bool {
    let pasted = pasted.trim();
    let rest = match pasted
        .strip_prefix("http://")
        .or_else(|| pasted.strip_prefix("https://"))
    {
        Some(rest) => rest,
        None => return false,
    };
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or("");
    host == "localhost" && (pasted.contains("code=") || pasted.contains("error="))
}

/// Client ID and secret from a downloaded client JSON file, when it has both.
pub fn google_client_from_json(text: &str) -> Option<(String, String)> {
    let value: Value = serde_json::from_str(text).ok()?;
    let inner = value
        .get("installed")
        .or_else(|| value.get("web"))
        .unwrap_or(&value);
    Some((
        inner["client_id"].as_str()?.to_string(),
        inner["client_secret"].as_str()?.to_string(),
    ))
}

/// Plain words for a failed Google step, from the server's status and message.
pub fn google_error_text(status: u16, message: &str) -> String {
    match status {
        429 => "Too many tries. Wait a minute and try again.".to_string(),
        500 => "Could not finish with Google. Check the Client ID, Client secret, and pasted address, then try again.".to_string(),
        _ if message.is_empty() => "That did not work. Start again from the consent screen.".to_string(),
        _ => message.to_string(),
    }
}

/// True when both the Gmail address and app password have non-empty values.
pub fn gmail_imap_credentials_ok(email: &str, password: &str) -> bool {
    let email = email.trim();
    let pass_len = password
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .count();
    email.contains('@') && email.len() >= 3 && pass_len >= 4
}

/// Plain words for a failed Gmail app-password connect attempt.
pub fn gmail_imap_error_text(status: u16, message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("imap is turned off") || lower.contains("imap_disabled") {
        return "IMAP is turned off for this account. Turn on IMAP in your Gmail settings and try again."
            .to_string();
    }
    if lower.contains("rejected the supplied username/password") || lower.contains("auth_failed") {
        return "Wrong email address or app password. Check both and try again.".to_string();
    }
    if lower.contains("secure connection") || lower.contains("tls_failed") {
        return "Could not establish a secure connection to Gmail. Try again later.".to_string();
    }
    if lower.contains("reach") || lower.contains("unreachable") {
        return "Could not reach Gmail right now. Check your connection and try again.".to_string();
    }
    if status == 429 {
        return "Too many tries. Wait a minute and try again.".to_string();
    }
    if message.is_empty() {
        return "Could not connect Gmail. Check your email address and app password, then try again."
            .to_string();
    }
    message.to_string()
}
