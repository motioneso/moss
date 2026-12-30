//! History import job (`agents.import`) for Moss harness stage 1 P4.
//!
//! Walks every space and task the backend overview lists (enqueuing `agents.keep-chat` for each
//! live chat), then reads each local space's `.moss/coordinator-export.jsonl` export file (when
//! present), storing redacted turns under source `export` with origin `unmarked` and optionally
//! writing notes to `Agents/<space>/<note_id>.md` through `VaultContext` without overwriting.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use access_context::AccessContext;
use chrono::Utc;
use moss_agent_backend::{AgentBackend, BackendError, OwnerId};
use moss_chat_store::agents::{
    self, AgentSender, ImportState, MessageSource, NewAgentMessage, NewAgentThread, ThreadKind,
};
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use safety_core::db::{DataContext, Database};
use safety_core::redact::redact_text;
use serde_json::{json, Value};
use uuid::Uuid;
use vault::{VaultContext, Vaults};

use crate::agents_export_file::{
    parse_export, read_export_file_capped, write_imported_note, NoteWriteOutcome,
};
use crate::agents_keep::{agents_env, enqueue_keep_chat, validate_payload, AgentMessageHook};
use crate::HostJobs;

pub const AGENTS_IMPORT: &str = "agents.import";

/// Fixed status string for spaces whose folder is not local to this server (spec 5.4 / plan P4).
pub const EXPORT_NOT_READABLE: &str = "export not readable from here";
pub const EXPORT_NOT_FOUND: &str = "no export file";
pub const EXPORT_IMPORTED: &str = "imported";
pub const EXPORT_INVALID: &str = "export invalid";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpaceImportCounts {
    pub name: String,
    pub export_status: String,
    pub chats_queued: u64,
    pub export_chats: u64,
    pub export_turns_imported: u64,
    pub export_turns_existing: u64,
    pub notes_imported: u64,
    pub notes_skipped_existing: u64,
    pub notes_failed: u64,
    pub skipped_unknown_type: u64,
    pub skipped_invalid_record: u64,
    pub skipped_duplicate_id: u64,
    pub skipped_oversize_record: u64,
}

impl SpaceImportCounts {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "export_status": self.export_status,
            "chats_queued": self.chats_queued,
            "export_chats": self.export_chats,
            "export_turns_imported": self.export_turns_imported,
            "export_turns_existing": self.export_turns_existing,
            "notes_imported": self.notes_imported,
            "notes_skipped_existing": self.notes_skipped_existing,
            "notes_failed": self.notes_failed,
            "skipped_unknown_type": self.skipped_unknown_type,
            "skipped_invalid_record": self.skipped_invalid_record,
            "skipped_duplicate_id": self.skipped_duplicate_id,
            "skipped_oversize_record": self.skipped_oversize_record,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportCounts {
    pub spaces_seen: u64,
    pub chats_queued: u64,
    pub export_chats: u64,
    pub export_turns_imported: u64,
    pub export_turns_existing: u64,
    pub notes_imported: u64,
    pub notes_skipped_existing: u64,
    pub notes_failed: u64,
    pub skipped_unknown_type: u64,
    pub skipped_invalid_record: u64,
    pub skipped_duplicate_id: u64,
    pub skipped_oversize_record: u64,
    pub export_errors: u64,
    pub spaces: BTreeMap<String, SpaceImportCounts>,
    pub error: Option<String>,
}

impl ImportCounts {
    pub fn to_json(&self) -> Value {
        let mut spaces = serde_json::Map::new();
        for (id, s) in &self.spaces {
            spaces.insert(id.clone(), s.to_json());
        }
        let mut map = serde_json::Map::new();
        map.insert("spaces_seen".into(), json!(self.spaces_seen));
        map.insert("chats_queued".into(), json!(self.chats_queued));
        map.insert("export_chats".into(), json!(self.export_chats));
        map.insert(
            "export_turns_imported".into(),
            json!(self.export_turns_imported),
        );
        map.insert(
            "export_turns_existing".into(),
            json!(self.export_turns_existing),
        );
        map.insert("notes_imported".into(), json!(self.notes_imported));
        map.insert(
            "notes_skipped_existing".into(),
            json!(self.notes_skipped_existing),
        );
        map.insert("notes_failed".into(), json!(self.notes_failed));
        map.insert(
            "skipped_unknown_type".into(),
            json!(self.skipped_unknown_type),
        );
        map.insert(
            "skipped_invalid_record".into(),
            json!(self.skipped_invalid_record),
        );
        map.insert(
            "skipped_duplicate_id".into(),
            json!(self.skipped_duplicate_id),
        );
        map.insert(
            "skipped_oversize_record".into(),
            json!(self.skipped_oversize_record),
        );
        map.insert("export_errors".into(), json!(self.export_errors));
        map.insert("spaces".into(), Value::Object(spaces));
        if let Some(err) = &self.error {
            map.insert("error".into(), json!(err));
        }
        Value::Object(map)
    }
}

fn backend_error_message(err: &BackendError) -> &'static str {
    match err {
        BackendError::Down => {
            "herdr is not reachable right now. Check that it is running and try again."
        }
        BackendError::Uncertain => "No reply from herdr. Check before you try again.",
        BackendError::WrongVersion(_) => "This version of herdr is not supported by Moss.",
        BackendError::WrongOwner => "Only the linked account can run an import.",
        BackendError::NotLinked => "herdr is not linked to Moss.",
        BackendError::NotFound | BackendError::Refused(_) => {
            "Could not read spaces and tasks from herdr."
        }
    }
}

fn job_error_message(err: Error) -> &'static str {
    match err {
        Error::Database => "Database error while saving imported history. Try again.",
        Error::Unavailable => "Background job service became unavailable during import. Try again.",
        Error::InvalidPayload => "Import job payload was invalid. Start a new import.",
        Error::StaleLease => "Import timed out before finishing. Start a new import.",
        Error::InvalidDeclaration | Error::Transport => {
            "Import stopped unexpectedly. Start a new import."
        }
    }
}

fn log_import_event(event: &str, counts: &ImportCounts) {
    eprintln!(
        "{}",
        json!({
            "level": "info",
            "component": "agents.import",
            "event": event,
            "spaces_seen": counts.spaces_seen,
            "chats_queued": counts.chats_queued,
            "export_chats": counts.export_chats,
            "export_turns_imported": counts.export_turns_imported,
            "notes_imported": counts.notes_imported,
            "has_error": counts.error.is_some(),
        })
    );
}

/// Builds and validates a strictly UUID-only payload for `agents.import`.
pub fn build_import_payload(actor: Uuid, run_id: Uuid) -> Result<Value, Error> {
    let payload = crate::payload_with(actor, AGENTS_IMPORT, json!({ "runId": run_id }));
    validate_payload(AGENTS_IMPORT, &payload)?;
    Ok(payload)
}

/// Enqueues one `agents.import` job for `run_id` under `actor`.
pub async fn enqueue_import(queue: &Queue, actor: Uuid, run_id: Uuid) -> Result<(), Error> {
    let payload = build_import_payload(actor, run_id)?;
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            AGENTS_IMPORT,
            payload,
            Uuid::new_v4(),
            Utc::now(),
        )
        .await
        .map(|_| ())
}

async fn is_run_paused(db: &Database, owner: Uuid, run_id: Uuid) -> Result<bool, Error> {
    let access = AccessContext::new(owner, Uuid::new_v4());
    let cx = DataContext::open(db, &access)
        .await
        .map_err(|_| Error::Database)?;
    let run = agents::get_import_run(cx.db(), run_id)
        .await
        .map_err(|_| Error::Database)?;
    cx.commit().await.map_err(|_| Error::Database)?;
    Ok(!matches!(run.map(|r| r.state), Some(ImportState::Running)))
}

async fn save_counts(
    db: &Database,
    owner: Uuid,
    run_id: Uuid,
    counts: &ImportCounts,
) -> Result<(), Error> {
    let value = counts.to_json();
    let access = AccessContext::new(owner, Uuid::new_v4());
    let cx = DataContext::open(db, &access)
        .await
        .map_err(|_| Error::Database)?;
    agents::update_import_run_counts(cx.db(), run_id, &value)
        .await
        .map_err(|_| Error::Database)?;
    cx.commit().await.map_err(|_| Error::Database)
}

async fn finish_run(
    db: &Database,
    owner: Uuid,
    run_id: Uuid,
    state: ImportState,
    counts: &ImportCounts,
) -> Result<(), Error> {
    let value = counts.to_json();
    let access = AccessContext::new(owner, Uuid::new_v4());
    let cx = DataContext::open(db, &access)
        .await
        .map_err(|_| Error::Database)?;
    agents::finish_import_run(cx.db(), run_id, state, &value)
        .await
        .map_err(|_| Error::Database)?;
    cx.commit().await.map_err(|_| Error::Database)
}

/// Runs one `agents.import` pass for `run_id`. Respects pause between spaces and batches.
pub async fn run_import_with(
    db: &Database,
    queue: Option<&Queue>,
    backend: &dyn AgentBackend,
    vaults_dir: Option<&Path>,
    on_stored: Option<&dyn AgentMessageHook>,
    owner: Uuid,
    run_id: Uuid,
) -> Result<ImportCounts, Error> {
    let mut counts = ImportCounts::default();
    run_import_into(
        db,
        queue,
        backend,
        vaults_dir,
        on_stored,
        owner,
        run_id,
        &mut counts,
    )
    .await?;
    Ok(counts)
}

#[allow(clippy::too_many_arguments)]
async fn run_import_into(
    db: &Database,
    queue: Option<&Queue>,
    backend: &dyn AgentBackend,
    vaults_dir: Option<&Path>,
    on_stored: Option<&dyn AgentMessageHook>,
    owner: Uuid,
    run_id: Uuid,
    counts: &mut ImportCounts,
) -> Result<(), Error> {
    let run = {
        let access = AccessContext::new(owner, Uuid::new_v4());
        let cx = DataContext::open(db, &access)
            .await
            .map_err(|_| Error::Database)?;
        let found = agents::get_import_run(cx.db(), run_id)
            .await
            .map_err(|_| Error::Database)?;
        cx.commit().await.map_err(|_| Error::Database)?;
        found
    };
    let Some(run) = run else {
        return Ok(());
    };
    if run.state != ImportState::Running {
        return Ok(());
    }

    log_import_event("started", counts);

    let overview = match backend.overview(&OwnerId(owner)).await {
        Ok(ov) => ov,
        Err(err) => {
            counts.error = Some(backend_error_message(&err).to_owned());
            log_import_event("failed_overview", counts);
            finish_run(db, owner, run_id, ImportState::Failed, counts).await?;
            return Ok(());
        }
    };

    for space in &overview.spaces {
        if is_run_paused(db, owner, run_id).await? {
            save_counts(db, owner, run_id, counts).await?;
            log_import_event("paused", counts);
            return Ok(());
        }

        counts.spaces_seen += 1;
        let mut space_counts = SpaceImportCounts {
            name: space.name.clone(),
            export_status: String::new(),
            ..Default::default()
        };

        // 1. Persist space and ensure threads for its coordinator and all listed tasks,
        //    then enqueue `agents.keep-chat` for each unique thread.
        let mut threads_to_keep: Vec<Uuid> = Vec::new();
        let mut seen_threads: HashSet<Uuid> = HashSet::new();
        {
            let access = AccessContext::new(owner, Uuid::new_v4());
            let cx = DataContext::open(db, &access)
                .await
                .map_err(|_| Error::Database)?;
            agents::upsert_space(cx.db(), &space.id.0, &space.name)
                .await
                .map_err(|_| Error::Database)?;

            if let Some(coord_key) = &space.coordinator {
                let title = format!("{} coordinator", space.name);
                let tid = agents::ensure_thread(
                    cx.db(),
                    &NewAgentThread {
                        chat_key: &coord_key.0,
                        space_id: &space.id.0,
                        task_ref: None,
                        kind: ThreadKind::Coordinator,
                        title: &title,
                    },
                )
                .await
                .map_err(|_| Error::Database)?;
                if seen_threads.insert(tid) {
                    threads_to_keep.push(tid);
                }
            }

            for task in overview.tasks.iter().filter(|t| t.space == space.id) {
                if let Some(task_key) = &task.chat {
                    let title = format!("{} {}", task.reference, task.title);
                    let tid = agents::ensure_thread(
                        cx.db(),
                        &NewAgentThread {
                            chat_key: &task_key.0,
                            space_id: &space.id.0,
                            task_ref: Some(&task.reference),
                            kind: ThreadKind::Task,
                            title: &title,
                        },
                    )
                    .await
                    .map_err(|_| Error::Database)?;
                    if seen_threads.insert(tid) {
                        threads_to_keep.push(tid);
                    }
                }
            }
            cx.commit().await.map_err(|_| Error::Database)?;
        }

        if let Some(q) = queue {
            for tid in &threads_to_keep {
                enqueue_keep_chat(q, owner, *tid).await?;
                space_counts.chats_queued += 1;
                counts.chats_queued += 1;
            }
        }

        // Persist incremental progress before reading potentially large export files so the
        // UI reflects active work immediately rather than appearing stuck at zeros.
        counts
            .spaces
            .insert(space.id.0.clone(), space_counts.clone());
        save_counts(db, owner, run_id, counts).await?;

        // 2. Read this space's export file if its folder is local to this machine.
        match &space.folder {
            None => {
                space_counts.export_status = EXPORT_NOT_READABLE.to_owned();
            }
            Some(folder) => {
                let folder = folder.clone();
                let space_id = space.id.0.clone();
                let loaded =
                    tokio::task::spawn_blocking(move || match read_export_file_capped(&folder) {
                        Ok(None) => Ok(None),
                        Err(_) => Err(()),
                        Ok(Some(bytes)) => match parse_export(&bytes, &space_id) {
                            Ok(export) => Ok(Some(export)),
                            Err(_) => Err(()),
                        },
                    })
                    .await
                    .map_err(|_| Error::Unavailable)?;
                match loaded {
                    Ok(None) => {
                        space_counts.export_status = EXPORT_NOT_FOUND.to_owned();
                    }
                    Err(()) => {
                        space_counts.export_status = EXPORT_INVALID.to_owned();
                        counts.export_errors += 1;
                    }
                    Ok(Some(export)) => {
                        space_counts.export_status = EXPORT_IMPORTED.to_owned();
                        space_counts.export_chats = export.chats.len() as u64;
                        counts.export_chats += space_counts.export_chats;

                        space_counts.skipped_unknown_type = export.skipped.unknown_type;
                        space_counts.skipped_invalid_record = export.skipped.invalid_record;
                        space_counts.skipped_duplicate_id = export.skipped.duplicate_id;
                        space_counts.skipped_oversize_record = export.skipped.oversize_record;
                        counts.skipped_unknown_type += export.skipped.unknown_type;
                        counts.skipped_invalid_record += export.skipped.invalid_record;
                        counts.skipped_duplicate_id += export.skipped.duplicate_id;
                        counts.skipped_oversize_record += export.skipped.oversize_record;

                        // Ensure/resolve threads for each export chat, then store turns.
                        let mut chat_threads: HashMap<String, Uuid> = HashMap::new();
                        let mut newly_inserted: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
                        {
                            let access = AccessContext::new(owner, Uuid::new_v4());
                            let cx = DataContext::open(db, &access)
                                .await
                                .map_err(|_| Error::Database)?;

                            for chat in &export.chats {
                                let existing_task_thread = if let Some(task_ref) = &chat.task {
                                    agents::find_task_thread(cx.db(), &space.id.0, task_ref)
                                        .await
                                        .map_err(|_| Error::Database)?
                                } else {
                                    None
                                };
                                let tid = if let Some(found) = existing_task_thread {
                                    found.thread_id
                                } else {
                                    let export_key = format!("export/{}/{}", space.id.0, chat.id);
                                    let safe_title = redact_text(&chat.title);
                                    agents::ensure_thread(
                                        cx.db(),
                                        &NewAgentThread {
                                            chat_key: &export_key,
                                            space_id: &space.id.0,
                                            task_ref: chat.task.as_deref(),
                                            kind: ThreadKind::Export,
                                            title: &safe_title,
                                        },
                                    )
                                    .await
                                    .map_err(|_| Error::Database)?
                                };
                                chat_threads.insert(chat.id.clone(), tid);
                            }

                            for turn in &export.turns {
                                let Some(&tid) = chat_threads.get(&turn.chat) else {
                                    continue;
                                };
                                let source_id = format!("{}/{}", turn.chat, turn.id);
                                let redacted = redact_text(&turn.text);
                                if redacted.trim().is_empty() {
                                    continue;
                                }
                                let stored = agents::store_message(
                                    cx.db(),
                                    &NewAgentMessage {
                                        thread_id: tid,
                                        source: MessageSource::Export,
                                        source_id: &source_id,
                                        sender: AgentSender::Unmarked,
                                        body: &redacted,
                                        created_at: Some(turn.at),
                                    },
                                )
                                .await
                                .map_err(|_| Error::Database)?;
                                if stored.inserted {
                                    space_counts.export_turns_imported += 1;
                                    counts.export_turns_imported += 1;
                                    newly_inserted
                                        .entry(tid)
                                        .or_default()
                                        .push(stored.message_id);
                                } else {
                                    space_counts.export_turns_existing += 1;
                                    counts.export_turns_existing += 1;
                                }
                            }
                            cx.commit().await.map_err(|_| Error::Database)?;
                        }

                        if let Some(hook) = on_stored {
                            for (tid, ids) in &newly_inserted {
                                hook.on_messages_stored(owner, *tid, &space.id.0, ids).await;
                            }
                        }

                        // Import notes through VaultContext when ticked.
                        if run.import_notes && !export.notes.is_empty() {
                            if let Some(vdir) = vaults_dir {
                                let vault_access = AccessContext::new(owner, Uuid::new_v4());
                                let opened = Vaults::create(vdir)
                                    .and_then(|vs| VaultContext::for_access(&vs, &vault_access));
                                match opened {
                                    Ok(vault) => {
                                        let access = AccessContext::new(owner, Uuid::new_v4());
                                        let cx = DataContext::open(db, &access)
                                            .await
                                            .map_err(|_| Error::Database)?;
                                        for note in &export.notes {
                                            match write_imported_note(&vault, &space.id.0, note) {
                                                Ok(NoteWriteOutcome::Written(vpath)) => {
                                                    let _ = agents::record_imported_note(
                                                        cx.db(),
                                                        &space.id.0,
                                                        &note.id,
                                                        &vpath,
                                                    )
                                                    .await
                                                    .map_err(|_| Error::Database)?;
                                                    space_counts.notes_imported += 1;
                                                    counts.notes_imported += 1;
                                                }
                                                Ok(NoteWriteOutcome::AlreadyExists(_)) => {
                                                    space_counts.notes_skipped_existing += 1;
                                                    counts.notes_skipped_existing += 1;
                                                }
                                                Err(_) => {
                                                    space_counts.notes_failed += 1;
                                                    counts.notes_failed += 1;
                                                }
                                            }
                                        }
                                        cx.commit().await.map_err(|_| Error::Database)?;
                                    }
                                    Err(_) => {
                                        let n = export.notes.len() as u64;
                                        space_counts.notes_failed += n;
                                        counts.notes_failed += n;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        counts.spaces.insert(space.id.0.clone(), space_counts);
        save_counts(db, owner, run_id, counts).await?;
    }

    if is_run_paused(db, owner, run_id).await? {
        save_counts(db, owner, run_id, counts).await?;
        log_import_event("paused", counts);
        return Ok(());
    }

    finish_run(db, owner, run_id, ImportState::Done, counts).await?;
    log_import_event("done", counts);
    Ok(())
}

impl HostJobs {
    pub(crate) async fn agents_import(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let run_id = params
            .get("runId")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or(Error::InvalidPayload)?;
        let Some(env) = agents_env() else {
            let counts = ImportCounts {
                error: Some("Agent import service is not configured.".to_owned()),
                ..Default::default()
            };
            log_import_event("failed_no_env", &counts);
            finish_run(&self.db, actor, run_id, ImportState::Failed, &counts).await?;
            return Ok(());
        };
        let Some(backend) = env.backend.backend().await else {
            let counts = ImportCounts {
                error: Some(
                    "Could not connect to herdr. Check that herdr is running and try again."
                        .to_owned(),
                ),
                ..Default::default()
            };
            log_import_event("failed_no_backend", &counts);
            finish_run(&self.db, actor, run_id, ImportState::Failed, &counts).await?;
            return Ok(());
        };
        let vaults_dir = env
            .vaults_dir
            .as_deref()
            .or_else(|| self.export.as_ref().map(|e| e.vaults_dir.as_path()));
        let mut counts = ImportCounts::default();
        match run_import_into(
            &self.db,
            self.queue.as_deref(),
            backend.as_ref(),
            vaults_dir,
            env.on_stored.as_deref(),
            actor,
            run_id,
            &mut counts,
        )
        .await
        {
            Ok(()) => Ok(()),
            Err(err) => {
                // With retry_limit=0, mark the run failed with partial progress and a visible
                // reason so a mid-run error never strands it in `running`.
                counts.error = Some(job_error_message(err).to_owned());
                log_import_event("failed_mid_run", &counts);
                let _ = finish_run(&self.db, actor, run_id, ImportState::Failed, &counts).await;
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn import_payload_carries_ids_only() {
        let actor = Uuid::new_v4();
        let run_id = Uuid::new_v4();
        let payload = build_import_payload(actor, run_id).unwrap();
        let obj = payload.as_object().unwrap();
        let top_keys: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
        assert_eq!(
            top_keys,
            BTreeSet::from([
                "actorUserId",
                "jobKind",
                "manifestHash",
                "moduleId",
                "params"
            ])
        );
        let param_obj = obj["params"].as_object().unwrap();
        let param_keys: BTreeSet<&str> = param_obj.keys().map(String::as_str).collect();
        assert_eq!(param_keys, BTreeSet::from(["runId"]));
        assert_eq!(
            param_obj["runId"].as_str(),
            Some(run_id.to_string().as_str())
        );
    }

    #[test]
    fn import_payload_rejects_extra_or_text_keys() {
        let actor = Uuid::new_v4();
        let bad = crate::payload_with(
            actor,
            AGENTS_IMPORT,
            json!({ "runId": Uuid::new_v4(), "folder": "/tmp/secret" }),
        );
        assert_eq!(
            validate_payload(AGENTS_IMPORT, &bad),
            Err(Error::InvalidPayload)
        );
    }
}
