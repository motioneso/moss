//! Ignored proofs from docs/architecture/state-machines.md. Each one fails while its bug exists.
//! Run through scripts/run-gate.sh with `test:rust-state-machines`.
#[path = "support/registry.rs"]
mod registry;
mod support;
use moss_meetings_host::chat::{VoiceChat, VoiceRequest};
use moss_module_host::{
    ai::Intelligence,
    runtime::{CallScope, Request},
};
use safety_core::secret::Secret;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::Duration,
};
use support::install::install_ring;
use uuid::Uuid;

/// Speech-to-text is not set up, so every attempt ends as a failure that may be retried.
struct NoSpeechModel;
impl Intelligence for NoSpeechModel {
    fn generate(&self, _: &CallScope, _: &Request) -> anyhow::Result<Value> {
        anyhow::bail!("Unused")
    }
    fn embed(&self, _: &CallScope, _: &Request) -> anyhow::Result<Value> {
        anyhow::bail!("Unused")
    }
    fn transcribe(&self, _: &CallScope, _: &Request) -> anyhow::Result<Value> {
        Ok(json!({"available": false}))
    }
}

struct Anything;
impl moss_meetings_host::devices::RingDevices for Anything {
    fn allowed(&self, _: Uuid, _: &str) -> anyhow::Result<bool> {
        Ok(true)
    }
}
impl VoiceChat for Anything {
    fn hand_off(&self, _: Uuid, _: &VoiceRequest) -> anyhow::Result<String> {
        Ok(Uuid::new_v4().to_string())
    }
}

static SERIAL: Mutex<()> = Mutex::new(());

struct World {
    f: support::Fixture,
    app: support::install::Installed,
    recording: String,
    _files: tempfile::TempDir,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl World {
    /// Starts with one uploaded voice recording whose first transcription failed.
    fn new() -> Self {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let f = support::Fixture::new();
        let files = tempfile::tempdir().unwrap();
        let app = install_ring(
            &f,
            Arc::new(NoSpeechModel),
            None,
            Some((
                files.path().to_owned(),
                Arc::new(Anything),
                Arc::new(Anything),
            )),
        );
        let (id, enablement, device) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        f.rt.block_on(async {
            f.root
                .execute(
                    "INSERT INTO app.meeting_recording_voice_enablements(id,owner_user_id,source_device_id,request_key,inventory_json)
                     VALUES($1,$2,$3,$1,'[]')",
                    &[&enablement, &f.a, &device],
                )
                .await
                .unwrap();
            f.root
                .execute(
                    "INSERT INTO app.meeting_recording_imports(id,owner_user_id,source_device_id,recording_id,fingerprint,
                       metadata_json,ready,state,attempts,code,retryable,voice_enablement_id,voice_captured_at)
                     VALUES($1,$2,$3,'recording',repeat('a',64),'{\"durationMs\":1000}',true,'failed',1,
                       'transcription_unavailable',true,$4,now())",
                    &[&id, &f.a, &device, &enablement],
                )
                .await
                .unwrap();
        });
        Self {
            f,
            app,
            recording: id.to_string(),
            _files: files,
            _serial: serial,
        }
    }

    fn retry(&self) -> Value {
        let text = self
            .app
            .app
            .dispatch_extended(
                self.f.access(self.f.a),
                "POST",
                &format!("/api/m/meetings/voice-recordings/{}/retry", self.recording),
                "null",
            )
            .unwrap();
        serde_json::from_str(&text).unwrap()
    }

    /// Runs the queue until no transcription job is left, skipping the waits between retries.
    fn run_jobs(&self) {
        let worker = Secret::new(std::env::var("JS48_WORKER_URL").unwrap());
        for _ in 0..20 {
            self.f
                .rt
                .block_on(self.f.root.execute(
                    "UPDATE moss_queue.jobs SET run_at=now() WHERE state='pending' AND payload->'params'->>'import-id'=$1",
                    &[&self.recording],
                ))
                .unwrap();
            let _ = self.app.app.installer.run_job(&worker);
        }
    }

    fn state(&self) -> String {
        self.f
            .rt
            .block_on(self.f.root.query_one(
                "SELECT state FROM app.meeting_recording_imports WHERE id::text=$1",
                &[&self.recording],
            ))
            .unwrap()
            .get(0)
    }
}

#[test]
#[ignore = "JS-780: F-15-1 the fourth failed transcription breaks the attempts limit and strands the recording"]
fn a_voice_recording_can_always_be_retried_after_a_failure() {
    let w = World::new();
    for attempt in 2..=5 {
        let reply = w.retry();
        assert_eq!(
            reply["status"], 202,
            "retry before attempt {attempt}: {reply}"
        );
        w.run_jobs();
        assert_eq!(
            w.state(),
            "failed",
            "attempt {attempt} ended, so the recording must offer Retry again"
        );
    }
}

#[test]
#[ignore = "JS-780: F-01-1 a job can start before the call that queued it has saved its rows"]
fn a_retried_recording_is_transcribed_when_the_worker_starts_before_the_save_ends() {
    let w = World::new();
    // The save stays open long enough for a debug build of the worker to run the job.
    w.f.rt
        .block_on(w.f.root.batch_execute(
            "CREATE OR REPLACE FUNCTION app.js780_slow_commit() RETURNS trigger LANGUAGE plpgsql
               AS $$BEGIN PERFORM pg_sleep(12); RETURN NULL; END$$;
             CREATE CONSTRAINT TRIGGER js780_slow_commit AFTER UPDATE ON app.meeting_recording_imports
               DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION app.js780_slow_commit()",
        ))
        .unwrap();
    let worker = Secret::new(std::env::var("JS48_WORKER_URL").unwrap());
    let done = AtomicBool::new(false);
    let reply = std::thread::scope(|threads| {
        threads.spawn(|| {
            while !done.load(SeqCst) {
                let _ = w.app.app.installer.run_job(&worker);
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let reply = w.retry();
        done.store(true, SeqCst);
        reply
    });
    w.f.rt
        .block_on(
            w.f.root
                .batch_execute("DROP TRIGGER js780_slow_commit ON app.meeting_recording_imports"),
        )
        .unwrap();
    assert_eq!(reply["status"], 202, "{reply}");
    w.run_jobs();
    assert_eq!(
        w.state(),
        "failed",
        "No job is left, so the recording must have ended and offer Retry"
    );
}
