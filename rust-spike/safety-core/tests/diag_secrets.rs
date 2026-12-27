//! The detailed log must never carry a credential, whichever shape the value arrives in.
//! One process-wide file sink is set once, so this file holds a single test.

use safety_core::diag;

const MARKER: &str = "SENTINEL-6f3a91c2";

/// Values as they show up in real sign-in flows: headers, query strings, JSON bodies,
/// cookies, URLs with credentials and upstream failure replies.
fn carriers() -> Vec<String> {
    vec![
        format!("Authorization: Bearer {MARKER}"),
        format!("https://u:{MARKER}@host.example/path"),
        format!("https://host.example/cb?access_token={MARKER}&x=1"),
        format!("https://host.example/cb?refresh_token={MARKER}"),
        format!(r#"{{"client_secret":"{MARKER}","ok":false}}"#),
        format!("token={MARKER}"),
        format!("password: {MARKER}"),
        format!("Cookie: session={MARKER}; theme=dark"),
        format!("Set-Cookie: sid={MARKER}; HttpOnly"),
        format!("upstream said: invalid api_key={MARKER}"),
    ]
}

#[test]
fn a_flow_carrying_a_token_never_puts_it_in_the_detailed_log() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("flow.log");
    diag::use_file(&log);
    assert!(diag::detailed());

    // A sign-in flow that reports every kind of step with hostile values.
    diag::step("agent-signin", "begin");
    for (i, carrier) in carriers().iter().enumerate() {
        diag::note("agent-signin", "token-received", &[("value", carrier)]);
        diag::fail_with(
            "agent-signin",
            "sign-in-failed",
            "the sign-in program refused the code",
            &[("detail", carrier), ("n", &i.to_string())],
        );
    }

    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.lines().count() >= 21, "the flow must have been logged");
    assert!(!text.contains(MARKER), "a secret reached the log:\n{text}");
    // The steps themselves still read well.
    assert!(text.contains("sign-in-failed"));
    assert!(text.contains("the sign-in program refused the code"));
}
