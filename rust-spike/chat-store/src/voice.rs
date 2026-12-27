//! Voice requests (`app.chat_voice_requests`): a finished recording waiting to become one reply
//! in the owner's Main thread. Written the way the old app writes them.
//!
//! Every function takes the client of an open data context, so the signed-in owner's
//! row-level security applies and each call joins the caller's transaction.
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use tokio_postgres::{Client, Error};
use uuid::Uuid;

/// A request whose recording is older than this waits for the person, unless it auto-sends.
pub const AUTOMATIC_MAX_AGE_MS: i64 = 15 * 60_000;

/// What Meetings hands over for one finished recording.
pub struct Input<'a> {
    pub source_device_id: &'a str,
    pub recording_id: &'a str,
    /// Fingerprint of the source recording, 64 lowercase hex characters.
    pub source_fingerprint: &'a str,
    pub transcript_revision: i32,
    pub transcript: &'a str,
    pub captured_at: Option<DateTime<Utc>>,
    pub automatic: bool,
}

/// Why a request was refused before any row was written.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Invalid,
    /// The same recording came again with a different source or transcript.
    Conflict,
}

/// A stored request.
#[derive(Clone, Debug)]
pub struct Request {
    pub id: Uuid,
    pub thread: Uuid,
    pub transcript: String,
    pub captured_at: Option<DateTime<Utc>>,
    pub automatic: bool,
    pub auto_send: bool,
    pub confirmed_at: Option<DateTime<Utc>>,
    pub turn_id: Uuid,
    pub user_message: Uuid,
    pub assistant_message: Uuid,
    pub state: String,
    pub dispatch_boot: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub dispatched_at: Option<DateTime<Utc>>,
    fingerprint: String,
}

const COLUMNS: &str = "id, thread_id, transcript, captured_at, automatic, auto_send, confirmed_at, turn_id, user_message_id, assistant_message_id, state, dispatch_boot_id, created_at, dispatched_at, fingerprint";

fn request(r: &tokio_postgres::Row) -> Request {
    Request {
        id: r.get(0),
        thread: r.get(1),
        transcript: r.get(2),
        captured_at: r.get(3),
        automatic: r.get(4),
        auto_send: r.get(5),
        confirmed_at: r.get(6),
        turn_id: r.get(7),
        user_message: r.get(8),
        assistant_message: r.get(9),
        state: r.get(10),
        dispatch_boot: r.get(11),
        created_at: r.get(12),
        dispatched_at: r.get(13),
        fingerprint: r.get(14),
    }
}

/// True when the text has a letter or digit, as the old app's `hasSpokenText` counts speech.
pub fn has_spoken_text(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// Whether the request must wait for the person before it dispatches.
pub fn needs_confirmation(request: &Request, now: DateTime<Utc>) -> bool {
    if request.auto_send || request.confirmed_at.is_some() {
        return false;
    }
    let age = request
        .captured_at
        .map_or(-1, |at| (now - at).num_milliseconds());
    !request.automatic || !(0..=AUTOMATIC_MAX_AGE_MS).contains(&age)
}

fn iso(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// The canonical text the fingerprint covers, in the old app's key order.
fn canonical(input: &Input<'_>, transcript: &str) -> String {
    format!(
        "{{\"version\":2,\"intent\":\"voice-request\",\"sourceDeviceId\":{},\"recordingId\":{},\"sourceFingerprint\":{},\"transcriptRevision\":{},\"transcript\":{},\"capturedAt\":{},\"automatic\":{}}}",
        quoted(input.source_device_id),
        quoted(input.recording_id),
        quoted(input.source_fingerprint),
        input.transcript_revision,
        quoted(transcript),
        input.captured_at.map_or("null".to_owned(), |at| quoted(&iso(at))),
        input.automatic,
    )
}

fn fingerprint(input: &Input<'_>, transcript: &str) -> String {
    Sha256::digest(canonical(input, transcript).as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn valid(input: &Input<'_>) -> bool {
    let id_ok = |s: &str| !s.is_empty() && s.chars().count() <= 200;
    id_ok(input.source_device_id)
        && id_ok(input.recording_id)
        && input.source_fingerprint.len() == 64
        && input
            .source_fingerprint
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && input.transcript_revision > 0
        && input.transcript.chars().count() <= 32_768
}

/// Writes the request for a recording in the owner's Main thread. A repeat of the same recording
/// returns the stored row and `false`. A new row starts `queued`, or `no-speech` when the
/// transcript holds no words. Every new row auto-sends, as the old app admits them.
pub async fn admit(
    db: &Client,
    thread: Uuid,
    input: &Input<'_>,
    now: DateTime<Utc>,
) -> Result<Result<(Request, bool), Refused>, Error> {
    if !valid(input) {
        return Ok(Err(Refused::Invalid));
    }
    let transcript = input.transcript.trim();
    let fingerprint = fingerprint(input, transcript);
    let state = if has_spoken_text(transcript) {
        "queued"
    } else {
        "no-speech"
    };
    // The table needs an empty transcript on a no-speech row, and the fingerprint keeps the source.
    let stored = if state == "no-speech" { "" } else { transcript };
    let sql = format!(
        "INSERT INTO app.chat_voice_requests (id, owner_user_id, thread_id, source_device_id, recording_id, fingerprint,
                transcript_revision, transcript, captured_at, automatic, auto_send, turn_id, user_message_id, assistant_message_id,
                state, created_at, updated_at)
         VALUES ($1, app.current_actor_user_id(), $2, $3, $4, $5, $6, $7, $8, $9, true, $10, $11, $12, $13, $14, $14)
         ON CONFLICT (owner_user_id, source_device_id, recording_id) DO NOTHING
         RETURNING {COLUMNS}"
    );
    let inserted = db
        .query_opt(
            &sql,
            &[
                &Uuid::new_v4(),
                &thread,
                &input.source_device_id,
                &input.recording_id,
                &fingerprint,
                &input.transcript_revision,
                &stored,
                &input.captured_at,
                &input.automatic,
                &Uuid::new_v4(),
                &Uuid::new_v4(),
                &Uuid::new_v4(),
                &state,
                &now,
            ],
        )
        .await?;
    let created = inserted.is_some();
    let row = match inserted {
        Some(r) => request(&r),
        None => {
            let sql = format!(
                "SELECT {COLUMNS} FROM app.chat_voice_requests
                  WHERE owner_user_id = app.current_actor_user_id() AND source_device_id = $1 AND recording_id = $2"
            );
            request(
                &db.query_one(&sql, &[&input.source_device_id, &input.recording_id])
                    .await?,
            )
        }
    };
    if row.fingerprint != fingerprint {
        return Ok(Err(Refused::Conflict));
    }
    Ok(Ok((row, created)))
}

/// Reads one request, locking it when `lock` is set. `None` when it is not the owner's.
pub async fn get(db: &Client, id: Uuid, lock: bool) -> Result<Option<Request>, Error> {
    let sql = format!(
        "SELECT {COLUMNS} FROM app.chat_voice_requests WHERE id = $1{}",
        if lock { " FOR UPDATE" } else { "" }
    );
    Ok(db.query_opt(&sql, &[&id]).await?.map(|r| request(&r)))
}

/// The request that reserved this turn in this thread, locked. Every saved turn checks this, so
/// a voice turn lands on its reserved messages whichever writer saves it.
pub async fn by_turn(db: &Client, thread: Uuid, turn: Uuid) -> Result<Option<Request>, Error> {
    let sql = format!("SELECT {COLUMNS} FROM app.chat_voice_requests WHERE thread_id = $1 AND turn_id = $2 FOR UPDATE");
    Ok(db
        .query_opt(&sql, &[&thread, &turn])
        .await?
        .map(|r| request(&r)))
}

/// Moves a queued request that now needs the person's word to `ready-to-send`.
pub async fn hold_for_confirmation(db: &Client, id: Uuid, now: DateTime<Utc>) -> Result<(), Error> {
    db.execute(
        "UPDATE app.chat_voice_requests SET state = 'ready-to-send', updated_at = $2 WHERE id = $1",
        &[&id, &now],
    )
    .await?;
    Ok(())
}

/// Commits the dispatch before any effect. `None` when the request is no longer queued, or when
/// it was moved to `ready-to-send` because it needs confirmation.
pub async fn claim(
    db: &Client,
    id: Uuid,
    boot: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<Request>, Error> {
    let Some(row) = get(db, id, true).await? else {
        return Ok(None);
    };
    if row.state != "queued" {
        return Ok(None);
    }
    if needs_confirmation(&row, now) {
        hold_for_confirmation(db, id, now).await?;
        return Ok(None);
    }
    let sql = format!(
        "UPDATE app.chat_voice_requests SET state = 'dispatching', dispatch_boot_id = $2, dispatched_at = $3, updated_at = $3
          WHERE id = $1 RETURNING {COLUMNS}"
    );
    Ok(Some(request(
        &db.query_one(&sql, &[&id, &boot, &now]).await?,
    )))
}

/// Marks work of uncertain outcome interrupted. Never replayed automatically.
pub async fn interrupt(db: &Client, id: Uuid, now: DateTime<Utc>) -> Result<(), Error> {
    db.execute("UPDATE app.chat_voice_requests SET state = 'interrupted', updated_at = $2 WHERE id = $1 AND state = 'dispatching'", &[&id, &now]).await?;
    Ok(())
}

/// Records the saved reply, in the same transaction that wrote it.
pub async fn replied(db: &Client, id: Uuid, now: DateTime<Utc>) -> Result<(), Error> {
    db.execute(
        "UPDATE app.chat_voice_requests SET state = 'replied', updated_at = $2 WHERE id = $1",
        &[&id, &now],
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn input(text: &str) -> Input<'_> {
        Input {
            source_device_id: "ring-1",
            recording_id: "rec-1",
            source_fingerprint: FP,
            transcript_revision: 1,
            transcript: text,
            captured_at: None,
            automatic: true,
        }
    }

    fn row(
        auto_send: bool,
        automatic: bool,
        captured: Option<DateTime<Utc>>,
        confirmed: Option<DateTime<Utc>>,
    ) -> Request {
        Request {
            id: Uuid::nil(),
            thread: Uuid::nil(),
            transcript: "hi".into(),
            captured_at: captured,
            automatic,
            auto_send,
            confirmed_at: confirmed,
            turn_id: Uuid::nil(),
            user_message: Uuid::nil(),
            assistant_message: Uuid::nil(),
            state: "queued".into(),
            dispatch_boot: None,
            created_at: Utc::now(),
            dispatched_at: None,
            fingerprint: String::new(),
        }
    }

    #[test]
    fn only_words_count_as_speech() {
        assert!(has_spoken_text("  hello "));
        assert!(has_spoken_text("42"));
        assert!(!has_spoken_text(" ... \n"));
        assert!(!has_spoken_text(""));
    }

    #[test]
    fn the_fingerprint_changes_with_the_transcript_and_not_with_surrounding_space() {
        let a = fingerprint(&input("hello"), "hello");
        assert_eq!(a.len(), 64);
        assert_ne!(a, fingerprint(&input("hello there"), "hello there"));
        assert_eq!(a, fingerprint(&input("  hello "), "hello"));
    }

    #[test]
    fn a_request_with_a_bad_source_fingerprint_is_invalid() {
        let mut bad = input("hi");
        bad.source_fingerprint = "xyz";
        assert!(!valid(&bad));
        assert!(valid(&input("hi")));
    }

    #[test]
    fn auto_send_and_confirmation_skip_the_wait_and_a_stale_recording_waits() {
        let now = Utc::now();
        let fresh = Some(now - chrono::Duration::minutes(1));
        let stale = Some(now - chrono::Duration::minutes(30));
        assert!(!needs_confirmation(&row(true, false, stale, None), now));
        assert!(!needs_confirmation(
            &row(false, false, stale, Some(now)),
            now
        ));
        assert!(!needs_confirmation(&row(false, true, fresh, None), now));
        assert!(needs_confirmation(&row(false, true, stale, None), now));
        assert!(needs_confirmation(&row(false, true, None, None), now));
        assert!(needs_confirmation(&row(false, false, fresh, None), now));
    }
}
