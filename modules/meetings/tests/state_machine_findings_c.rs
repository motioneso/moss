//! Reproductions of the state machine findings in docs/architecture/state-machines.md, area 15.
//! Each ignored test asserts the correct behaviour, so it fails until the finding is fixed.
mod common;
use common::{Fake, A};
use moss_meetings_module::{capture_audio::base64_encode, capture_auth::hash};
use serde_json::{json, Value};

const K1: &str = "11111111-1111-4111-8111-111111111111";
const CONN: &str = "44444444-4444-4444-8444-444444444444";
const NEXT_CONN: &str = "77777777-7777-4777-8777-777777777777";
const DEVICE: &str = "55555555-5555-4555-8555-555555555555";
const SECRET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ";
const SECRET2: &str = "ZYXWVUTSRQPONMLKJIHGFEDCBAqponmlkjihgfedcba";
const FAR: &str = "2030-01-01T00:00:00Z";
const PAST: &str = "2020-01-01T00:00:00Z";
const GRANTS: &str = "app.meeting_capture_grants";

fn key(n: u32) -> String {
    format!("aaaaaaaa-aaaa-4aaa-8aaa-{n:012x}")
}

fn inventory() -> Value {
    json!({
        "defaultMicrophoneId": "mic-uid",
        "microphones": [{"deviceId": "mic-uid", "sourceId": "mic", "label": "Microphone"}],
        "applications": [],
        "computerAudio": {"available": true, "excludedProcessTreeIds": ["moss"]},
        "microphonePermission": "granted",
        "systemAudioPermission": "granted",
    })
}

fn connect(f: &Fake, connection: &str) {
    let (status, body) = f.route(
        "POST",
        "/capture/connection",
        &[],
        json!({"connectionId": connection, "verifierHash": hash(SECRET), "inventory": inventory()}),
    );
    assert_eq!(status, 200, "{body}");
}

fn state(f: &Fake) -> Value {
    serde_json::from_str(f.rows(GRANTS)[0]["state_json"].as_str().unwrap()).unwrap()
}

fn grant_status(f: &Fake) -> Value {
    f.rows(GRANTS)[0]["status"].clone()
}

fn report(f: &Fake, meeting: &str, grant: &str, phase: &str, finalized: bool) {
    let mut body = json!({"meetingId": meeting, "grantId": grant, "inventory": inventory(),
        "observed": {"generation": state(f)["generation"], "phase": phase}});
    if finalized {
        body["finalized"] = json!(true);
    }
    let (status, answer) = f.route("POST", "/capture/status", &[], body);
    assert_eq!(status, 200, "{answer}");
}

fn control(f: &Fake, meeting: &str, grant: &str, command: &str, generation: &Value) -> u16 {
    f.route(
        "POST",
        "/records/:id/capture/control",
        &[("id", meeting)],
        json!({"grantId": grant, "requestKey": key(50), "expectedGeneration": generation, "command": command}),
    )
    .0
}

/// A Mac that claimed a recording and reports that it records.
fn live() -> (Fake, String, String) {
    let f = Fake::new();
    {
        let mut c = f.capture.borrow_mut();
        c.browser = Some(("66666666-6666-4666-8666-666666666666".into(), FAR.into()));
        c.native = Some((DEVICE.into(), 1, FAR.into()));
        c.recording = Some(FAR.into());
        c.route = Some("route-1".into());
    }
    let (_, made) = f.route(
        "POST",
        "/records",
        &[],
        json!({"requestKey": K1, "title": "Weekly"}),
    );
    let meeting = made["meeting"]["id"].as_str().unwrap().to_owned();
    connect(&f, CONN);
    let (status, started) = f.route(
        "POST",
        "/records/:id/capture/start",
        &[("id", &meeting)],
        json!({"requestKey": key(1)}),
    );
    assert_eq!(status, 200, "{started}");
    let grant = f.rows(GRANTS)[0]["id"].as_str().unwrap().to_owned();
    let credential = format!("mm1_{A}.{grant}.{SECRET2}");
    let (status, claimed) = f.route(
        "POST",
        "/capture/claim",
        &[],
        json!({"connectionId": CONN, "verifier": SECRET, "grantId": grant, "credentialHash": hash(&credential)}),
    );
    assert_eq!(status, 200, "{claimed}");
    f.capture.borrow_mut().credential = Some(credential);
    f.tick_to(6000);
    report(&f, &meeting, &grant, "recording", false);
    (f, meeting, grant)
}

fn edit_row(f: &Fake, table: &str, column: &str, value: Value) {
    f.tables.borrow_mut().get_mut(table).unwrap()[0][column] = value;
}

#[test]
#[ignore = "JS-785: F-15-3 opening a finished recording after its two hours turns it from complete to revoked"]
fn a_complete_recording_stays_complete_after_its_grant_expires() {
    let (f, meeting, grant) = live();
    let generation = state(&f)["generation"].clone();
    assert_eq!(control(&f, &meeting, &grant, "stop", &generation), 200);
    report(&f, &meeting, &grant, "stopped", true);
    assert_eq!(grant_status(&f), "complete");

    edit_row(&f, GRANTS, "expires_at", json!(PAST));
    let (status, _) = f.route(
        "GET",
        "/records/:id/capture",
        &[("id", &meeting)],
        json!(null),
    );
    assert_eq!(status, 200);
    assert_eq!(grant_status(&f), "complete");
}

#[test]
#[ignore = "JS-785: F-15-4 a Mac that reconnects in the minute after Stop revokes the stopped recording"]
fn a_reconnecting_mac_does_not_revoke_a_recording_that_was_stopped() {
    let (f, meeting, grant) = live();
    let generation = state(&f)["generation"].clone();
    assert_eq!(control(&f, &meeting, &grant, "stop", &generation), 200);
    assert_eq!(grant_status(&f), "finalizing");

    connect(&f, NEXT_CONN);
    assert_ne!(grant_status(&f), "revoked");
}

#[test]
#[ignore = "JS-785: F-15-5 a refused request settles an expired clip without recording the lost audio"]
fn an_expired_clip_leaves_a_gap_even_when_the_request_that_finds_it_is_refused() {
    let (f, meeting, grant) = live();
    *f.speech.borrow_mut() =
        json!({"ok": false, "reason": "provider-timeout", "stage": "response", "retryable": true});
    let pcm: Vec<u8> = (0..8000)
        .flat_map(|n| (((n % 100) as i16 - 50) * 100).to_le_bytes())
        .collect();
    let (status, clip) = f.route(
        "POST",
        "/capture/audio",
        &[],
        json!({"meetingId": meeting, "grantId": grant, "requestKey": key(100), "generation": state(&f)["generation"],
            "epoch": 1, "sourceId": "mic", "sequence": 0, "startMs": 0, "endMs": 1000, "sampleRateHz": 8000,
            "pcmBase64": base64_encode(&pcm)}),
    );
    assert_eq!(status, 200, "{clip}");
    assert_eq!(clip["retryable"], true);
    assert_eq!(state(&f)["gaps"], json!([]));
    // A minute later the clip may no longer be retried.
    edit_row(
        &f,
        "app.meeting_capture_receipts",
        "created_at",
        json!(PAST),
    );

    assert_eq!(control(&f, &meeting, &grant, "pause", &json!(99)), 409);
    let receipt = f.rows("app.meeting_capture_receipts")[0]["result_json"].to_string();
    assert!(receipt.contains("audio-expired"), "{receipt}");
    // Any later report would record the loss if the clip were still open.
    report(&f, &meeting, &grant, "recording", false);
    assert_eq!(state(&f)["gaps"].as_array().unwrap().len(), 1);
}
