use leptos::prelude::*;
use moss_connectors_ui::{model, views::AccountList};
use serde_json::{json, Value};

fn account(id: &str, status: &str, sync: Value, scopes: Value) -> Value {
    json!({"id":id,"providerId":"google","providerDisplayName":"Google","status":status,"revokedAt":null,
           "lastSyncStatus":sync,"scopes":scopes})
}
fn render(accounts: Vec<(Value, Value)>) -> String {
    view! {<AccountList accounts busy=Signal::derive(|| false)
    on_switch=Callback::new(|_| {}) on_revoke=Callback::new(|_| {}) on_delete=Callback::new(|_| {})/>}
    .to_html()
}

#[test]
fn health_words_and_labels() {
    let a = |status: &str, sync: Value, revoked: Value| {
        let mut x = account("1", status, sync, json!([]));
        x["revokedAt"] = revoked;
        model::health_label(model::health(&x)).0
    };
    assert_eq!(a("active", Value::Null, Value::Null), "Not synced yet");
    assert_eq!(a("active", json!("success"), Value::Null), "Healthy");
    assert_eq!(a("active", json!("partial"), Value::Null), "Partly synced");
    assert_eq!(
        a("active", json!("failed"), Value::Null),
        "Last sync failed"
    );
    assert_eq!(a("error", json!("success"), Value::Null), "Needs attention");
    assert_eq!(
        a(
            "active",
            json!("success"),
            json!("2026-01-01T00:00:00.000Z")
        ),
        "Revoked"
    );
}

#[test]
fn empty_list_says_so() {
    assert!(render(vec![]).contains("No connections yet"));
}

#[test]
fn rows_show_switches_only_for_offered_features_and_default_on() {
    let calendar = account(
        "c",
        "active",
        json!("success"),
        json!(["https://www.googleapis.com/auth/calendar"]),
    );
    let html = render(vec![(calendar, json!(null))]);
    assert!(html.contains("Calendar for Google"));
    assert!(!html.contains("Email for Google"));
    assert!(html.contains("Delete<"));
    assert!(
        html.contains("Revoke<"),
        "an active row keeps Revoke: {html}"
    );
    let off = render(vec![(
        account("c", "active", json!(null), json!(["calendar.read"])),
        json!({"calendar":false}),
    )]);
    assert!(
        !off.contains("checked"),
        "a saved off choice must render unchecked: {off}"
    );
}

#[test]
fn revoked_rows_offer_delete_and_lock_their_switches() {
    let mut a = account("r", "revoked", json!(null), json!(["email.read"]));
    a["revokedAt"] = json!("2026-01-01T00:00:00.000Z");
    let html = render(vec![(a, json!(null))]);
    assert!(!html.contains("Revoke<"));
    assert!(
        html.contains("Delete<"),
        "a revoked row must offer Delete: {html}"
    );
    assert!(html.contains("disabled"));
    assert!(
        html.contains("connect Gmail with an app password"),
        "a revoked row must say what to do instead: {html}"
    );
}

#[test]
fn the_delete_confirmation_names_what_goes_with_counts() {
    use moss_connectors_ui::views::removal_sentence;
    assert_eq!(
        removal_sentence(1240, 85),
        "1,240 saved emails and 85 calendar events from this account will be removed, along with its saved sign-in. This cannot be undone."
    );
    assert!(removal_sentence(1, 1).starts_with("1 saved email and 1 calendar event from"));
    assert!(removal_sentence(0, 0).starts_with("0 saved emails and 0 calendar events"));
}

#[test]
fn a_revoked_non_gmail_row_does_not_talk_about_gmail() {
    let mut a = account("r", "revoked", json!(null), json!(["email.read"]));
    a["providerId"] = json!("imap-fastmail");
    let html = render(vec![(a, json!(null))]);
    assert!(!html.contains("Gmail"), "{html}");
    assert!(html.contains("connect it again"));
}

#[test]
fn live_rows_carry_no_revoked_note() {
    let a = account("a", "active", json!("success"), json!(["email.read"]));
    assert!(!render(vec![(a, json!(null))]).contains("app password"));
}

#[test]
fn audit_lines_map_to_connections() {
    assert_eq!(
        model::audit_category("connector.feature_grant.set"),
        "Connections"
    );
    assert_eq!(
        model::audit_phrase(
            "connector.feature_grant.set",
            &json!({"feature":"email","enabled":false})
        )
        .unwrap(),
        "turned Email off for a connection"
    );
    assert_eq!(model::audit_phrase("user.approve", &json!({})), None);
}

mod google_flow {
    use super::*;
    use moss_connectors_ui::google::{
        GoogleConnect, Phase, GOOGLE_CALENDAR_API_URL, GOOGLE_GMAIL_API_URL,
        GOOGLE_PERSONAL_APP_URL,
    };

    fn render_with(phase: Phase, has_gmail_imap: bool, error: Option<&str>) -> String {
        let error = error.map(String::from);
        view! {<GoogleConnect phase=Signal::derive(move || phase)
        has_gmail_imap=Signal::derive(move || has_gmail_imap)
        client_id=RwSignal::new(String::new()) client_secret=RwSignal::new(String::new())
        redirect=RwSignal::new(String::new()) error=Signal::derive(move || error.clone())
        consent_url=Signal::derive(|| Some("https://accounts.example/consent?state=s1".to_string()))
        busy=Signal::derive(|| false) on_open=Callback::new(|_| {}) on_finish=Callback::new(|_| {})
        on_cancel=Callback::new(|_| {}) on_file=Callback::new(|_| {})/>}
        .to_html()
    }

    fn render(phase: Phase, error: Option<&str>) -> String {
        render_with(phase, false, error)
    }

    #[test]
    fn first_step_shows_personal_mode_guide_links_fields_and_hint_without_testing_mode() {
        let html = render(Phase::Credentials, None);
        assert!(html.contains(GOOGLE_PERSONAL_APP_URL));
        assert!(html.contains(GOOGLE_CALENDAR_API_URL));
        assert!(html.contains(GOOGLE_GMAIL_API_URL));
        assert!(html.contains("Personal app page"));
        assert!(html.contains("Desktop app"));
        assert!(html.contains("Use client JSON file"));
        assert!(html.contains("Open consent screen"));
        assert!(html.contains("do not expire every 7 days"));
        assert!(html.contains("Stored encrypted on this server."));
        assert!(
            !html.contains("test user"),
            "Personal-mode guide must not instruct External Testing mode: {html}"
        );
        assert!(!html.contains("Finish connection"));
    }

    #[test]
    fn when_gmail_imap_is_connected_guide_focuses_on_calendar_without_duplicating_mail() {
        let html = render_with(Phase::Credentials, true, None);
        assert!(html.contains(GOOGLE_PERSONAL_APP_URL));
        assert!(html.contains(GOOGLE_CALENDAR_API_URL));
        assert!(
            !html.contains(GOOGLE_GMAIL_API_URL),
            "Calendar-only guide should not ask user to enable Gmail API: {html}"
        );
        assert!(html.contains("will connect Google Calendar only"));
        assert!(html.contains("will not duplicate your mail"));
    }

    #[test]
    fn second_step_adds_the_paste_field_and_errors_show_as_alerts() {
        let html = render(Phase::Redirect, Some("Too many tries."));
        assert!(html.contains("Finish connection") && html.contains("Cancel"));
        assert!(
            html.contains("consent?state=s1"),
            "the consent address must be copyable: {html}"
        );
        assert!(html.contains("role=\"alert\"") && html.contains("Too many tries."));
    }

    #[test]
    fn local_checks_match_the_old_screen_and_accept_google_refusal_redirects() {
        assert!(!model::google_credentials_ok("short", "secret-long"));
        assert!(model::google_credentials_ok("abcdefghi", "1234567"));
        assert!(model::google_redirect_ok(
            "http://localhost:1/?state=x&code=4%2Fabc"
        ));
        assert!(
            model::google_redirect_ok("http://localhost:1/?error=client_user_mismatch&state=x"),
            "localhost refusal URLs must be submittable so Moss can explain why Google refused"
        );
        assert!(!model::google_redirect_ok("http://example.com/?code=abc"));
        assert!(!model::google_redirect_ok(
            "http://example.com/?error=access_denied"
        ));
        assert!(!model::google_redirect_ok("http://localhost:1/?state=x"));
        assert!(!model::google_redirect_ok(
            "http://localhost.evil.com/?code=a"
        ));
        let json = r#"{"installed":{"client_id":"id.apps","client_secret":"sec"}}"#;
        assert_eq!(
            model::google_client_from_json(json),
            Some(("id.apps".into(), "sec".into()))
        );
        assert_eq!(model::google_client_from_json("{}"), None);
        assert!(model::google_error_text(429, "x").contains("Too many"));
        let gmail_active = json!({"id":"g1","providerId":"imap-gmail","status":"active","revokedAt":null,"lastSyncStatus":"success","scopes":["email.read"]});
        let gmail_revoked = json!({"id":"g2","providerId":"imap-gmail","status":"revoked","revokedAt":"2026-01-01T00:00:00Z","lastSyncStatus":null,"scopes":["email.read"]});
        assert!(model::has_active_gmail_imap(&[(gmail_active, json!(null))]));
        assert!(!model::has_active_gmail_imap(&[(
            gmail_revoked,
            json!(null)
        )]));
    }
}

mod gmail_imap_flow {
    use super::*;
    use moss_connectors_ui::gmail_imap::{
        GmailImapConnect, GOOGLE_APP_PASSWORDS_URL, GOOGLE_SECURITY_URL,
    };

    fn render(error: Option<&str>) -> String {
        let error = error.map(String::from);
        view! {<GmailImapConnect email=RwSignal::new(String::new())
        password=RwSignal::new(String::new())
        error=Signal::derive(move || error.clone())
        busy=Signal::derive(|| false)
        on_connect=Callback::new(|_| {})
        on_cancel=Callback::new(|_| {})/>}
        .to_html()
    }

    #[test]
    fn renders_steps_links_fields_and_errors() {
        let html = render(None);
        assert!(html.contains("2-Step Verification"));
        assert!(html.contains(GOOGLE_SECURITY_URL));
        assert!(html.contains(GOOGLE_APP_PASSWORDS_URL));
        assert!(html.contains("Gmail address"));
        assert!(html.contains("App password"));
        assert!(html.contains("Connect Gmail"));
        let err = render(Some("Wrong email address or app password."));
        assert!(err.contains("role=\"alert\"") && err.contains("Wrong email address"));
    }

    #[test]
    fn validates_credentials_and_maps_plain_errors() {
        assert!(!model::gmail_imap_credentials_ok("", "abcd efgh ijkl mnop"));
        assert!(!model::gmail_imap_credentials_ok(
            "not-an-email",
            "abcd efgh"
        ));
        assert!(!model::gmail_imap_credentials_ok("a@gmail.com", "  "));
        assert!(model::gmail_imap_credentials_ok(
            "a@gmail.com",
            "abcd efgh ijkl mnop"
        ));
        assert!(model::gmail_imap_error_text(
            400,
            "The mail server rejected the supplied username/password"
        )
        .contains("Wrong email address or app password"));
        assert!(model::gmail_imap_error_text(
            400,
            "IMAP is turned off for this account. Turn on IMAP in your mail settings and try again."
        )
        .contains("IMAP is turned off"));
    }
}
