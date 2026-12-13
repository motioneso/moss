//! The Meetings voice hand-off through the real port, over the real database. Run only through
//! scripts/run-gate.sh.
#[path = "support/registry.rs"]
mod registry;
mod support;
use moss_chat_store as chat;
use safety_core::db::DataContext;
use support::Fixture;
use uuid::Uuid;

struct Scheduled(std::sync::Mutex<Vec<(Uuid, Uuid)>>);
impl moss_meetings_host::chat::VoiceQueue for Scheduled {
    fn schedule(&self, owner: Uuid, request: Uuid) -> anyhow::Result<()> {
        self.0.lock().unwrap().push((owner, request));
        Ok(())
    }
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_recording_through_the_real_voice_port_writes_the_owners_row_and_queues_one_job() {
    use moss_meetings_host::chat::{PgVoiceChat, VoiceChat, VoiceRequest};
    let f = Fixture::new();
    let queue = std::sync::Arc::new(Scheduled(Default::default()));
    let port = PgVoiceChat::new(f.db.clone(), queue.clone()).unwrap();
    let ask = |recording: &'static str| VoiceRequest {
        source_device_id: "ring-1",
        recording_id: recording,
        fingerprint: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        transcript: "what is on today",
        captured_at: None,
        automatic: true,
        state: "queued",
    };
    let id: Uuid = port.hand_off(f.a, &ask("rec-a")).unwrap().parse().unwrap();
    assert_eq!(
        *queue.0.lock().unwrap(),
        vec![(f.a, id)],
        "exactly one job, carrying only ids"
    );

    let mine = |actor: Uuid, id: Uuid| {
        f.rt.block_on(async {
            let cx = DataContext::open(&f.db, &f.access(actor)).await.unwrap();
            let row = chat::voice::get(cx.db(), id, false).await.unwrap();
            cx.commit().await.unwrap();
            row
        })
    };
    let row = mine(f.a, id).expect("the owner reads the row");
    assert_eq!(
        (row.state.as_str(), row.transcript.as_str()),
        ("queued", "what is on today")
    );
    let owner: Uuid =
        f.rt.block_on(f.root.query_one(
            "SELECT owner_user_id FROM app.chat_voice_requests WHERE id = $1",
            &[&id],
        ))
        .unwrap()
        .get(0);
    assert_eq!(owner, f.a);

    // Control: a second account cannot see the first account's row, and its own request lands
    // under its own id, owner and job.
    assert!(
        mine(f.b, id).is_none(),
        "another account cannot read the row"
    );
    let other: Uuid = port.hand_off(f.b, &ask("rec-b")).unwrap().parse().unwrap();
    assert_ne!(other, id);
    assert_eq!(queue.0.lock().unwrap().len(), 2);
    assert_eq!(queue.0.lock().unwrap()[1], (f.b, other));
    assert!(
        mine(f.a, other).is_none(),
        "the first account cannot read the second's row"
    );
}
