//! Reproductions of the state machine findings in docs/architecture/state-machines.md, area 15.
//! Each test replays one finding.
mod common;
use common::{Fake, A};
use moss_meetings_module::{
    capture_audio::base64_encode, capture_auth::hash, capture_maintenance, stop_summary,
};
use moss_module_sdk::{Host, Result, RouteRequest};
use serde_json::{json, Value};
use std::cell::RefCell;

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

fn read_status(host: &impl Routes, meeting: &str) -> Value {
    let (status, body) = host.get("/records/:id/capture", meeting);
    assert_eq!(status, 200, "{body}");
    body["capture"].clone()
}

trait Routes {
    fn get(&self, path: &str, id: &str) -> (u16, Value);
}

impl Routes for Fake {
    fn get(&self, path: &str, id: &str) -> (u16, Value) {
        self.route("GET", path, &[("id", id)], json!(null))
    }
}

/// The upload of the clip at place `n`, one second long.
fn clip(f: &Fake, meeting: &str, grant: &str, n: u32) -> Value {
    let pcm: Vec<u8> = (0..8000)
        .flat_map(|n| (((n % 100) as i16 - 50) * 100).to_le_bytes())
        .collect();
    json!({"meetingId": meeting, "grantId": grant, "requestKey": key(100 + n), "generation": state(f)["generation"],
        "epoch": 1, "sourceId": "mic", "sequence": n, "startMs": n * 1000, "endMs": (n + 1) * 1000,
        "sampleRateHz": 8000, "pcmBase64": base64_encode(&pcm)})
}

/// One clip with words in it, so the meeting has a transcript.
fn speak(f: &Fake, meeting: &str, grant: &str) {
    let (status, saved) = f.route("POST", "/capture/audio", &[], clip(f, meeting, grant, 0));
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["status"], "saved", "{saved}");
}

/// Ends the two hour limit after the first clip, as a long recording would.
fn two_hours_pass(f: &Fake) {
    edit_row(f, GRANTS, "expires_at", json!("2026-11-11T10:00:05Z"));
}

fn transcript_cutoff(f: &Fake) -> Value {
    f.batches.borrow().last().unwrap().2["stopCutoffMs"].clone()
}

/// Moves the finalization deadline into the past.
fn minute_passes(f: &Fake) {
    let mut saved = state(f);
    saved["finalizationDeadline"] = json!(PAST);
    edit_row(f, GRANTS, "state_json", json!(saved.to_string()));
}

/// The fake host plus the one summary row the real host keeps per meeting.
struct Summaries<'a> {
    f: &'a Fake,
    row: RefCell<Option<Value>>,
}

impl<'a> Summaries<'a> {
    fn new(f: &'a Fake) -> Self {
        Self {
            f,
            row: RefCell::new(None),
        }
    }

    fn route(&self, method: &str, path: &str, id: &str, body: Value) -> (u16, Value) {
        let response = moss_meetings_module::route(
            self,
            RouteRequest {
                method: method.into(),
                path: path.into(),
                params: [("id".to_owned(), id.to_owned())].into_iter().collect(),
                query: Default::default(),
                body,
            },
        );
        (response.status, response.body)
    }

    fn control(&self, meeting: &str, grant: &str, command: &str, generation: &Value) -> u16 {
        self.route(
            "POST",
            "/records/:id/capture/control",
            meeting,
            json!({"grantId": grant, "requestKey": key(50), "expectedGeneration": generation, "command": command}),
        )
        .0
    }

    /// Runs the grant's next background check.
    fn check(&self, grant: &str) {
        let sequence = state(self.f)["maintenanceSequence"].clone();
        capture_maintenance::run(self, &json!({"grant-id": grant, "sequence": sequence})).unwrap();
    }

    /// The summary job finds a summary to write.
    fn assert_summary_runs(&self, meeting: &str) {
        let row = self.row.borrow().clone().expect("no summary was planned");
        let request = row["request_key"].as_str().unwrap().to_owned();
        let admitted = stop_summary::admit(self, meeting, &request).unwrap();
        let skipped = self.row.borrow().clone().unwrap()["code"].clone();
        assert!(admitted.is_some(), "summary skipped: {skipped}");
    }
}

impl Routes for Summaries<'_> {
    fn get(&self, path: &str, id: &str) -> (u16, Value) {
        self.route("GET", path, id, json!(null))
    }
}

impl Host for Summaries<'_> {
    fn call(&self, port: &str, operation: &str, resource: &str, p: Value) -> Result<Value> {
        if port != "kv" || resource != "meetings.outputs" {
            return self.f.call(port, operation, resource, p);
        }
        Ok(match operation {
            "summary" => json!({"row": *self.row.borrow()}),
            "summary-insert-capture" => {
                assert!(self.row.borrow().is_none(), "one summary per meeting");
                *self.row.borrow_mut() = Some(
                    json!({"request_key": p["requestKey"], "template_id": p["templateId"],
                    "grant_id": p["grantId"], "due_at": p["dueAt"], "status": "waiting", "manual_entry": false}),
                );
                json!({})
            }
            "summary-set" => {
                let mut row = self.row.borrow_mut();
                let row = row.as_mut().unwrap();
                if !p["code"].is_null() {
                    row["status"] = json!("skipped");
                    row["code"] = p["code"].clone();
                }
                json!({})
            }
            "get" | "lock" => json!({"found": true, "personalNotes": "", "notesRevision": 1}),
            _ => json!({}),
        })
    }
}

fn edit_row(f: &Fake, table: &str, column: &str, value: Value) {
    f.tables.borrow_mut().get_mut(table).unwrap()[0][column] = value;
}

#[test]
fn a_complete_recording_stays_complete_after_its_grant_expires() {
    let (f, meeting, grant) = live();
    let generation = state(&f)["generation"].clone();
    assert_eq!(control(&f, &meeting, &grant, "stop", &generation), 200);
    report(&f, &meeting, &grant, "stopped", true);
    assert_eq!(grant_status(&f), "complete");

    edit_row(&f, GRANTS, "expires_at", json!(PAST));
    let seen = read_status(&f, &meeting);
    assert_eq!(grant_status(&f), "complete");
    assert_eq!(seen["desired"], "stopped", "{seen}");
    assert!(seen["revocationReason"].is_null(), "{seen}");
}

#[test]
fn a_stopped_recording_still_finishes_when_its_two_hours_end_first() {
    let (f, meeting, grant) = live();
    let generation = state(&f)["generation"].clone();
    assert_eq!(control(&f, &meeting, &grant, "stop", &generation), 200);
    edit_row(&f, GRANTS, "expires_at", json!(PAST));

    let seen = read_status(&f, &meeting);
    assert_eq!(grant_status(&f), "finalizing");
    assert!(seen["revocationReason"].is_null(), "{seen}");
}

#[test]
fn a_reconnecting_mac_does_not_revoke_a_recording_that_was_stopped() {
    let (f, meeting, grant) = live();
    let generation = state(&f)["generation"].clone();
    assert_eq!(control(&f, &meeting, &grant, "stop", &generation), 200);
    assert_eq!(grant_status(&f), "finalizing");

    connect(&f, NEXT_CONN);
    assert_ne!(grant_status(&f), "revoked");
}

#[test]
fn a_recording_stopped_before_a_reconnect_still_gets_its_summary() {
    let (f, meeting, grant) = live();
    let host = Summaries::new(&f);
    speak(&f, &meeting, &grant);
    let generation = state(&f)["generation"].clone();
    assert_eq!(host.control(&meeting, &grant, "stop", &generation), 200);

    connect(&f, NEXT_CONN);
    minute_passes(&f);
    assert_eq!(read_status(&host, &meeting)["finalization"], "complete");
    assert_eq!(grant_status(&f), "complete");
    host.assert_summary_runs(&meeting);
}

#[test]
fn a_recording_that_reaches_the_two_hour_limit_gets_its_summary_from_the_check_job() {
    let (f, meeting, grant) = live();
    let host = Summaries::new(&f);
    speak(&f, &meeting, &grant);
    two_hours_pass(&f);

    host.check(&grant);
    assert_eq!(grant_status(&f), "revoked");
    assert_eq!(state(&f)["revocationReason"], "expired");
    minute_passes(&f);
    host.assert_summary_runs(&meeting);
    assert!(
        transcript_cutoff(&f).is_i64(),
        "the transcript was not closed"
    );
}

#[test]
fn a_recording_that_reaches_the_two_hour_limit_gets_its_summary_when_a_screen_sees_it_first() {
    let (f, meeting, grant) = live();
    let host = Summaries::new(&f);
    speak(&f, &meeting, &grant);
    two_hours_pass(&f);

    assert_eq!(read_status(&host, &meeting)["revocationReason"], "expired");
    host.check(&grant);
    minute_passes(&f);
    host.assert_summary_runs(&meeting);
    assert!(
        transcript_cutoff(&f).is_i64(),
        "the transcript was not closed"
    );
}

#[test]
fn a_recording_whose_mac_lost_access_gets_its_summary() {
    let (f, meeting, grant) = live();
    let host = Summaries::new(&f);
    speak(&f, &meeting, &grant);
    f.capture.borrow_mut().recording = None;

    host.check(&grant);
    assert_eq!(grant_status(&f), "revoked");
    minute_passes(&f);
    host.assert_summary_runs(&meeting);
}

#[test]
fn a_recording_the_owner_revokes_gets_no_summary() {
    let (f, meeting, grant) = live();
    let host = Summaries::new(&f);
    speak(&f, &meeting, &grant);
    let generation = state(&f)["generation"].clone();
    assert_eq!(host.control(&meeting, &grant, "revoke", &generation), 200);
    host.check(&grant);
    assert!(host.row.borrow().is_none());
}

#[test]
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

/// Stops a recording, then takes the Mac's permission away before its last minute is over.
fn stopped_then_permission_lost<'a>(f: &'a Fake, meeting: &str, grant: &str) -> Summaries<'a> {
    let host = Summaries::new(f);
    speak(f, meeting, grant);
    let generation = state(f)["generation"].clone();
    assert_eq!(host.control(meeting, grant, "stop", &generation), 200);
    f.capture.borrow_mut().recording = None;
    host
}

#[test]
fn a_stopped_recording_keeps_its_summary_when_a_screen_sees_the_mac_lost_access() {
    let (f, meeting, grant) = live();
    let host = stopped_then_permission_lost(&f, &meeting, &grant);

    read_status(&host, &meeting);
    assert_eq!(grant_status(&f), "revoked");
    minute_passes(&f);
    host.assert_summary_runs(&meeting);
}

#[test]
fn a_stopped_recording_keeps_its_summary_when_the_mac_without_access_reports() {
    let (f, meeting, grant) = live();
    let host = stopped_then_permission_lost(&f, &meeting, &grant);

    let (status, answer) = f.route(
        "POST",
        "/capture/status",
        &[],
        json!({"meetingId": meeting, "grantId": grant, "inventory": inventory(),
            "observed": {"generation": state(&f)["generation"], "phase": "stopped"}}),
    );
    assert_ne!(status, 200, "{answer}");
    assert_eq!(grant_status(&f), "revoked");
    minute_passes(&f);
    host.assert_summary_runs(&meeting);
}

/// While the speech service works on a third clip, the second one runs out of time and the
/// transcript stops accepting text past the first.
struct LateRefusal<'a>(&'a Fake);

impl Host for LateRefusal<'_> {
    fn call(&self, port: &str, operation: &str, resource: &str, p: Value) -> Result<Value> {
        if port == "transcribe" && operation == "create" {
            self.0
                .tables
                .borrow_mut()
                .get_mut("app.meeting_capture_receipts")
                .unwrap()
                .iter_mut()
                .find(|r| r["request_key"] == json!(key(101)))
                .unwrap()["created_at"] = json!(PAST);
            self.0.batches.borrow_mut().last_mut().unwrap().2["stopCutoffMs"] = json!(1000);
        }
        self.0.call(port, operation, resource, p)
    }
}

#[test]
fn a_refused_clip_does_not_erase_a_gap_recorded_while_it_was_processed() {
    let (f, meeting, grant) = live();
    speak(&f, &meeting, &grant);
    let words = f.speech.borrow().clone();
    *f.speech.borrow_mut() =
        json!({"ok": false, "reason": "provider-timeout", "stage": "response", "retryable": true});
    let (_, failed) = f.route("POST", "/capture/audio", &[], clip(&f, &meeting, &grant, 1));
    assert_eq!(failed["retryable"], true, "{failed}");
    *f.speech.borrow_mut() = words;

    let response = moss_meetings_module::route(
        &LateRefusal(&f),
        RouteRequest {
            method: "POST".into(),
            path: "/capture/audio".into(),
            params: Default::default(),
            query: Default::default(),
            body: clip(&f, &meeting, &grant, 2),
        },
    );
    assert_eq!(
        response.body["reason"], "transcript-conflict",
        "{}",
        response.body
    );
    assert_eq!(
        state(&f)["gaps"][0]["id"],
        key(101),
        "{}",
        state(&f)["gaps"]
    );
}
