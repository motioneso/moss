//! The daily chat archive's way into the Notes module: its public `writeDailyChatArchive` call.
//! The Notes writer does all file work through the account's linked notes folder.

use async_trait::async_trait;
use moss_host_jobs::archive_job::{ArchiveFailure, ArchivePort};
use safety_core::access::AccessContext;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::modules::Slot;

/// What the Notes writer's refusal says when both of the day's file names belong to the person.
const OCCUPIED: &str = "are occupied by files not written by the chat archive";

pub struct NotesArchive {
    pub modules: Slot,
}

#[async_trait]
impl ArchivePort for NotesArchive {
    async fn write(
        &self,
        actor: Uuid,
        local_date: &str,
        folder: &str,
        sessions: Value,
    ) -> Result<Value, ArchiveFailure> {
        let application = self
            .modules
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|m| m.application.clone()))
            .ok_or(ArchiveFailure::Other)?;
        let access = AccessContext::new(actor, Uuid::new_v4());
        let request = json!({"name": "writeDailyChatArchive", "parameters": {
            "localDate": local_date, "folder": folder, "sessions": sessions}})
        .to_string();
        let reply = tokio::task::spawn_blocking(move || {
            application.installer.call("notes", access, "api", &request)
        })
        .await
        .map_err(|_| ArchiveFailure::Other)?
        .map_err(|e| {
            if format!("{e:#}").contains(OCCUPIED) {
                ArchiveFailure::Conflict
            } else {
                ArchiveFailure::Other
            }
        })?;
        serde_json::from_str(&reply).map_err(|_| ArchiveFailure::Other)
    }
}
