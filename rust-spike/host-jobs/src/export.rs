//! `export.build` and `export.cleanup`: the per-person data export. The build reads one owner's
//! rows through that owner's own database session and writes one archive file into the owner's
//! vault. The cleanup deletes archives past their expiry. Payloads carry ids only.

use std::path::PathBuf;

use access_context::AccessContext;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use moss_platform_contracts::Error;
use safety_core::db::{DataContext, Database};
use serde_json::{json, Map, Value};
use tokio_postgres::Client;
use uuid::Uuid;
use vault::{VaultContext, VaultError, Vaults};

use crate::export_sql::QUERIES;
use crate::export_vault::{collect_owned_markdown, OwnedNotes};
use crate::HostJobs;

pub const EXPORT_BUILD: &str = "export.build";
pub const EXPORT_CLEANUP: &str = "export.cleanup";
pub const EXPORT_CLEANUP_CRON: &str = "17 * * * *";
/// What a failed export shows. The real cause stays out of the database row and the screen.
pub const FAILED_MESSAGE: &str = "The export could not be built.";
const KEEP_HOURS: i64 = 24;

/// What the export jobs need beyond the worker database: the auth-role pool (sign-in records
/// live behind it) and the folder that holds every person's vault.
#[derive(Clone)]
pub struct ExportEnv {
    pub auth: Database,
    pub vaults_dir: PathBuf,
}

fn db(_: impl std::any::Any) -> Error {
    Error::Database
}

fn sql_of<'a>(queries: &[(&str, &'a str)], name: &str) -> &'a str {
    queries
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, q)| *q)
        .unwrap_or_else(|| panic!("no export query {name}"))
}

/// A timestamp the database printed in UTC. Turns it into the form the old server wrote
/// (milliseconds, trailing Z). Any other string is returned as it is.
fn tidy_timestamp(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let shaped = b.len() >= 25
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && s.ends_with("+00:00");
    if !shaped {
        return None;
    }
    let parsed = DateTime::parse_from_rfc3339(s).ok()?;
    Some(
        parsed
            .with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Millis, true),
    )
}

fn tidy(value: Value) -> Value {
    match value {
        Value::String(s) => Value::String(tidy_timestamp(&s).unwrap_or(s)),
        Value::Array(items) => Value::Array(items.into_iter().map(tidy).collect()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, tidy(v))).collect()),
        other => other,
    }
}

/// The text of a chat message with its visual reply replaced by the reply's plain fallback,
/// and the visual envelope dropped from its tool details.
fn chat_export_text(mut row: Value) -> Value {
    let Some(object) = row.as_object_mut() else {
        return row;
    };
    let Some(Value::Object(meta)) = object.get("toolMetadata") else {
        return row;
    };
    let Some(visual) = meta.get("visualReplyV1") else {
        return row;
    };
    let fallback = visual
        .get("fallbackText")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut rest = meta.clone();
    rest.remove("visualReplyV1");
    let body = object
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let body = match fallback {
        Some(f) => format!("{body}\n\n{f}"),
        None => body,
    };
    object.insert("body".into(), Value::String(body));
    object.insert("toolMetadata".into(), Value::Object(rest));
    row
}

async fn run_query(
    client: &Client,
    queries: &[(&str, &str)],
    name: &str,
    owner: Uuid,
) -> Result<Value, Error> {
    let sql = sql_of(queries, name);
    let wrapped = format!("SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]'::jsonb) FROM ({sql}\n) t");
    let row = if sql.contains("$1") {
        client.query_one(&wrapped, &[&owner]).await
    } else {
        client.query_one(&wrapped, &[]).await
    }
    .map_err(db)?;
    let value: Value = row.try_get(0).map_err(db)?;
    Ok(tidy(value))
}

/// An ordered JSON tree, so the archive keeps the old section order.
enum Node {
    Obj(Vec<(&'static str, Node)>),
    List(Vec<Node>),
    Json(Value),
}

fn obj<const N: usize>(entries: [(&'static str, Node); N]) -> Node {
    Node::Obj(entries.into_iter().collect())
}

fn write_node(node: &Node, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    match node {
        Node::Obj(entries) if entries.is_empty() => out.push_str("{}"),
        Node::Obj(entries) => {
            out.push_str("{\n");
            for (i, (key, child)) in entries.iter().enumerate() {
                out.push_str(&pad);
                out.push_str("  ");
                out.push_str(&serde_json::to_string(key).expect("key"));
                out.push_str(": ");
                write_node(child, depth + 1, out);
                out.push_str(if i + 1 == entries.len() { "\n" } else { ",\n" });
            }
            out.push_str(&pad);
            out.push('}');
        }
        Node::List(items) if items.is_empty() => out.push_str("[]"),
        Node::List(items) => {
            out.push_str("[\n");
            for (i, child) in items.iter().enumerate() {
                out.push_str(&pad);
                out.push_str("  ");
                write_node(child, depth + 1, out);
                out.push_str(if i + 1 == items.len() { "\n" } else { ",\n" });
            }
            out.push_str(&pad);
            out.push(']');
        }
        Node::Json(value) => {
            let text = serde_json::to_string_pretty(value).expect("json");
            out.push_str(&text.replace('\n', &format!("\n{pad}")));
        }
    }
}

fn text(s: &str) -> Node {
    Node::Json(json!(s))
}

fn notes_manifest(notes: &OwnedNotes) -> Node {
    obj([
        ("scope", text("owned-markdown")),
        ("root", text("private-vault")),
        ("extension", text(".md")),
        ("status", text(notes.status)),
        ("complete", Node::Json(json!(notes.complete))),
        ("eligibleFileCount", Node::Json(json!(notes.eligible))),
        ("includedCount", Node::Json(json!(notes.files.len()))),
        (
            "excludedFiles",
            Node::List(
                notes
                    .excluded
                    .iter()
                    .map(|e| obj([("path", text(&e.path)), ("reason", text(e.reason))]))
                    .collect(),
            ),
        ),
        (
            "limitations",
            Node::List(notes.limitations().into_iter().map(text).collect()),
        ),
        ("sizePolicy", text(OwnedNotes::size_policy())),
    ])
}

fn notes_files(notes: &OwnedNotes) -> Node {
    Node::List(
        notes
            .files
            .iter()
            .map(|f| {
                obj([
                    ("path", text(&f.path)),
                    ("encoding", text("base64")),
                    ("content", text(&f.content_base64)),
                    ("byteLength", Node::Json(json!(f.byte_length))),
                    ("sha256", text(&f.sha256)),
                ])
            })
            .collect(),
    )
}

/// Reads every row set for one owner and lays out the archive text. `app` is the client whose
/// row security limits the read to the owner; `auth` reads the sign-in tables. The caller opens
/// the transaction on `app`.
pub async fn build_archive(
    app: &Client,
    auth: &Client,
    owner: Uuid,
    now: DateTime<Utc>,
    notes: &OwnedNotes,
) -> Result<String, Error> {
    build_archive_with(QUERIES, app, auth, owner, now, notes).await
}

/// The same, over a given query list. Tests use it to break a query on purpose.
pub async fn build_archive_with(
    queries: &[(&str, &str)],
    app: &Client,
    auth: &Client,
    owner: Uuid,
    now: DateTime<Utc>,
    notes: &OwnedNotes,
) -> Result<String, Error> {
    app.batch_execute("SET LOCAL TIME ZONE 'UTC'")
        .await
        .map_err(db)?;
    let mut rows: Map<String, Value> = Map::new();
    for (name, _) in queries {
        let value = match *name {
            "authAccounts" | "betterAuthSessions" => continue,
            // The key-value rows open only while the export flag is on.
            "moduleKv" => {
                app.batch_execute("SELECT set_config('app.data_export', 'on', true)")
                    .await
                    .map_err(db)?;
                let value = run_query(app, queries, name, owner).await;
                app.batch_execute("SELECT set_config('app.data_export', '', true)")
                    .await
                    .map_err(db)?;
                value?
            }
            _ => run_query(app, queries, name, owner).await?,
        };
        rows.insert((*name).to_owned(), value);
    }
    auth.batch_execute("BEGIN READ ONLY; SET LOCAL TIME ZONE 'UTC'")
        .await
        .map_err(db)?;
    let auth_rows = async {
        Ok::<_, Error>((
            run_query(auth, queries, "authAccounts", owner).await?,
            run_query(auth, queries, "betterAuthSessions", owner).await?,
        ))
    }
    .await;
    auth.batch_execute("COMMIT").await.map_err(db)?;
    let (accounts, sessions) = auth_rows?;
    rows.insert("authAccounts".into(), accounts);
    rows.insert("betterAuthSessions".into(), sessions);

    let mut take = |name: &str| -> Node {
        Node::Json(
            rows.remove(name)
                .unwrap_or_else(|| panic!("no rows for {name}")),
        )
    };
    let user = match take("user") {
        Node::Json(Value::Array(mut a)) if !a.is_empty() => a.remove(0),
        _ => Value::Null,
    };
    let messages = match take("chatMessages") {
        Node::Json(Value::Array(a)) => Value::Array(a.into_iter().map(chat_export_text).collect()),
        _ => unreachable!(),
    };
    let sections = obj([
        (
            "profile",
            obj([
                ("user", Node::Json(user)),
                ("authAccounts", take("authAccounts")),
                ("authSessions", take("betterAuthSessions")),
            ]),
        ),
        ("preferences", take("preferences")),
        ("tasks", take("tasks")),
        (
            "memory",
            obj([
                (
                    "recordingHistory",
                    obj([
                        ("factVersions", take("recordingFactVersions")),
                        ("receipts", take("recordingReceipts")),
                        ("proposals", take("recordingProposals")),
                    ]),
                ),
                ("chunks", take("memoryChunks")),
                ("facts", take("chatMemoryFacts")),
                ("entities", take("memoryEntities")),
                ("graphFacts", take("memoryFacts")),
                ("episodes", take("memoryEpisodes")),
                ("factSources", take("memoryFactSources")),
                ("aliases", take("memoryAliases")),
                ("candidates", take("memoryCandidates")),
                ("conflictGroups", take("memoryConflictGroups")),
            ]),
        ),
        (
            "goals",
            obj([
                ("goals", take("jarvisGoals")),
                ("evidence", take("jarvisGoalEvidence")),
            ]),
        ),
        ("task_activity", take("taskActivity")),
        (
            "notifications",
            obj([
                ("notifications", take("notifications")),
                ("reads", take("notificationReads")),
            ]),
        ),
        ("module_kv", take("moduleKv")),
        (
            "usefulness_feedback",
            obj([
                ("signals", take("usefulnessFeedbackSignals")),
                ("targets", take("usefulnessFeedbackTargets")),
            ]),
        ),
        ("action_audit_log", take("jarvisActionAuditLog")),
        (
            "structured_state",
            obj([
                ("commitments", take("commitments")),
                ("entities", take("entities")),
                ("medications", take("medications")),
                ("medication_logs", take("medicationLogs")),
            ]),
        ),
        (
            "wellness",
            obj([
                ("checkins", take("wellnessCheckins")),
                ("therapy_notes", take("wellnessTherapyNotes")),
            ]),
        ),
        (
            "newsPersonalization",
            obj([
                ("custom_sources", take("newsCustomSources")),
                ("custom_topics", take("newsCustomTopics")),
                ("source_exclusions", take("newsSourceExclusions")),
            ]),
        ),
        (
            "sportsSources",
            obj([
                ("assignments", take("sportsAssignments")),
                ("espnAssignments", take("sportsEspnAssignments")),
                ("follows", take("sportsFollows")),
                ("headlinePreferences", take("sportsHeadlinePreferences")),
                ("sources", take("sportsSources")),
            ]),
        ),
        (
            "meetings",
            obj([
                ("recording_types", take("meetingsRecordingTypes")),
                ("recording_metadata", take("meetingsRecordingMetadata")),
                ("manual_entries", take("meetingsManualEntries")),
                ("voice_enablements", take("meetingsVoiceEnablements")),
                ("recording_imports", take("meetingsRecordingImports")),
                ("records", take("meetingsRecords")),
                ("note_writes", take("meetingsNoteWrites")),
                ("transcript_batches", take("meetingsTranscriptBatches")),
                ("output_requests", take("meetingsOutputRequests")),
                ("output_artifacts", take("meetingsOutputArtifacts")),
                ("action_candidates", take("meetingsActionCandidates")),
                ("export_receipts", take("meetingsExportReceipts")),
                ("export_requests", take("meetingsExportRequests")),
                ("capture_connections", take("meetingsCaptureConnections")),
                (
                    "capture_start_cancellations",
                    take("meetingsCaptureStartCancellations"),
                ),
                ("capture_start_limits", take("meetingsCaptureStartLimits")),
                ("stop_summaries", take("meetingsStopSummaries")),
                ("capture_grants", take("meetingsCaptureGrants")),
            ]),
        ),
        (
            "notes",
            obj([
                ("actors", take("notesActors")),
                ("sources", take("notesSources")),
                ("bindings", take("notesBindings")),
                ("contributions", take("notesContributions")),
                ("proposals", take("notesProposals")),
                ("operations", take("notesOperations")),
            ]),
        ),
        ("approved_devices", take("approvedDevices")),
        ("connector_metadata", take("connectorAccounts")),
        ("calendar_cache", take("calendarEvents")),
        ("email_cache", take("emailMessages")),
        (
            "ai_metadata",
            obj([
                ("providers", take("aiProviderConfigs")),
                ("models", take("aiConfiguredModels")),
                ("assistantActionRequests", take("aiAssistantActionRequests")),
                ("routingPolicies", take("aiRoutingPolicies")),
                ("decisionReceipts", take("aiDecisionReceipts")),
                ("spendLedger", take("aiSpendLedger")),
                ("taskOutcomes", take("aiTaskOutcomes")),
                ("taskRoutes", take("aiTaskRoutes")),
            ]),
        ),
        (
            "chat",
            obj([
                ("threads", take("chatThreads")),
                ("messages", Node::Json(messages)),
                ("voiceRequests", take("chatVoiceRequests")),
            ]),
        ),
        (
            "agents",
            obj([
                ("links", take("agentLinks")),
                ("spaces", take("agentSpaces")),
                ("threads", take("agentThreads")),
                ("messageSources", take("agentMessageSources")),
                ("importRuns", take("agentImportRuns")),
                ("importedNotes", take("agentImportedNotes")),
                ("actions", take("agentActions")),
                ("coordinatorDispatches", take("coordinatorDispatches")),
                ("coordinatorTaskState", take("coordinatorTaskState")),
                ("coordinatorSpaceState", take("coordinatorSpaceState")),
            ]),
        ),
        (
            "briefings",
            obj([
                ("definitions", take("briefingDefinitions")),
                ("runs", take("briefingRuns")),
            ]),
        ),
        ("focus_judgments", take("focusJudgments")),
        ("backtrack_segments", take("backtrackSegments")),
        ("vault_files", notes_files(notes)),
    ]);
    let archive = obj([
        ("format", Node::Json(json!("jarvis-archive/v1"))),
        (
            "exportedAt",
            Node::Json(json!(now.to_rfc3339_opts(SecondsFormat::Millis, true))),
        ),
        ("userId", Node::Json(json!(owner))),
        ("manifest", obj([("vaultFiles", notes_manifest(notes))])),
        ("sections", sections),
    ]);
    let mut out = String::new();
    write_node(&archive, 0, &mut out);
    Ok(out)
}

fn is_missing(error: &VaultError) -> bool {
    match error {
        VaultError::NotFound(_) => true,
        VaultError::Io(e) => e.kind() == std::io::ErrorKind::NotFound,
        _ => false,
    }
}

/// Where an archive lives inside its owner's vault.
pub fn archive_path(job: Uuid, format: &str) -> String {
    format!("exports/{job}.{format}")
}

impl HostJobs {
    async fn export_mark(
        &self,
        actor: Uuid,
        sql: &str,
        args: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    ) -> Result<(), Error> {
        let cx = DataContext::open(&self.db, &AccessContext::new(actor, Uuid::new_v4()))
            .await
            .map_err(db)?;
        cx.db().execute(sql, args).await.map_err(db)?;
        cx.commit().await.map_err(db)
    }

    async fn export_write(
        &self,
        env: &ExportEnv,
        actor: Uuid,
        job: Uuid,
        text: &str,
    ) -> Result<(), Error> {
        let vaults = Vaults::create(&env.vaults_dir).map_err(db)?;
        let vault = VaultContext::for_access(&vaults, &AccessContext::new(actor, Uuid::new_v4()))
            .map_err(db)?;
        vault.create_dir("exports").map_err(db)?;
        vault
            .write(&archive_path(job, "json"), text.as_bytes())
            .map_err(db)
    }

    fn export_collect_notes(&self, env: &ExportEnv, actor: Uuid) -> Result<OwnedNotes, Error> {
        let vaults = Vaults::create(&env.vaults_dir).map_err(db)?;
        let vault = VaultContext::for_access(&vaults, &AccessContext::new(actor, Uuid::new_v4()))
            .map_err(db)?;
        Ok(collect_owned_markdown(&vault))
    }

    async fn export_read_and_store(
        &self,
        env: &ExportEnv,
        actor: Uuid,
        job: Uuid,
    ) -> Result<(), Error> {
        let auth = env.auth.auth_client().await.map_err(db)?;
        let cx = DataContext::open(&self.db, &AccessContext::new(actor, Uuid::new_v4()))
            .await
            .map_err(db)?;
        let now = Utc::now();
        let notes = self.export_collect_notes(env, actor)?;
        let text = build_archive(cx.db(), &auth, actor, now, &notes).await?;
        cx.commit().await.map_err(db)?;
        self.export_write(env, actor, job, &text).await?;
        let expires = now + Duration::hours(KEEP_HOURS);
        self.export_mark(
            actor,
            "SELECT app.worker_complete_data_export_job($1, $2, $3)",
            &[&job, &Utc::now(), &expires],
        )
        .await
    }

    pub(crate) async fn export_build(&self, actor: Uuid, params: &Value) -> Result<(), Error> {
        let env = self.export.as_ref().ok_or(Error::InvalidPayload)?;
        let job: Uuid = params
            .get("jobId")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok())
            .ok_or(Error::InvalidPayload)?;
        // Only the owner's own pending or building job is built. Any other id does nothing.
        let status: Option<String> = {
            let cx = DataContext::open(&self.db, &AccessContext::new(actor, Uuid::new_v4()))
                .await
                .map_err(db)?;
            let row = cx
                .db()
                .query_opt(
                    "SELECT status FROM app.worker_get_data_export_job($1)",
                    &[&job],
                )
                .await
                .map_err(db)?;
            cx.commit().await.map_err(db)?;
            row.map(|r| r.get(0))
        };
        match status.as_deref() {
            Some("pending" | "building") => {}
            _ => return Err(Error::InvalidPayload),
        }
        self.export_mark(
            actor,
            "SELECT app.worker_update_data_export_job_status($1, 'building')",
            &[&job],
        )
        .await?;
        match self.export_read_and_store(env, actor, job).await {
            Ok(()) => Ok(()),
            Err(_) => {
                self.export_mark(
                    actor,
                    "SELECT app.worker_fail_data_export_job($1, $2)",
                    &[&job, &FAILED_MESSAGE],
                )
                .await
            }
        }
    }

    pub(crate) async fn export_cleanup(&self, actor: Uuid) -> Result<(), Error> {
        let env = self.export.as_ref().ok_or(Error::InvalidPayload)?;
        let expired: Vec<(Uuid, String)> = {
            let cx = DataContext::open(&self.db, &AccessContext::new(actor, Uuid::new_v4()))
                .await
                .map_err(db)?;
            let rows = cx
                .db()
                .query(
                    "SELECT id, format FROM app.list_expired_data_export_jobs($1) WHERE \"ownerUserId\" = $2",
                    &[&Utc::now(), &actor],
                )
                .await
                .map_err(db)?;
            cx.commit().await.map_err(db)?;
            rows.iter().map(|r| (r.get(0), r.get(1))).collect()
        };
        let vaults = Vaults::create(&env.vaults_dir).map_err(db)?;
        let vault = VaultContext::for_access(&vaults, &AccessContext::new(actor, Uuid::new_v4()))
            .map_err(db)?;
        let mut failed = false;
        for (job, format) in expired {
            if !matches!(format.as_str(), "json" | "html") {
                failed = true;
                continue;
            }
            match vault.remove(&archive_path(job, &format)) {
                Ok(()) => {}
                Err(e) if is_missing(&e) => {}
                Err(_) => {
                    failed = true;
                    continue;
                }
            }
            if self
                .export_mark(
                    actor,
                    "SELECT app.worker_update_data_export_job_status($1, 'expired')",
                    &[&job],
                )
                .await
                .is_err()
            {
                failed = true;
            }
        }
        if failed {
            Err(Error::Database)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_take_the_old_form() {
        assert_eq!(
            tidy_timestamp("2026-01-02T03:04:05.123456+00:00").as_deref(),
            Some("2026-01-02T03:04:05.123Z")
        );
        assert_eq!(
            tidy_timestamp("2026-01-02T03:04:05+00:00").as_deref(),
            Some("2026-01-02T03:04:05.000Z")
        );
        assert_eq!(tidy_timestamp("2026-01-02"), None);
        assert_eq!(tidy_timestamp("hello"), None);
    }

    #[test]
    fn visual_replies_become_their_fallback_text() {
        let row = json!({"body": "Hi", "toolMetadata": {"a": 1, "visualReplyV1": {"fallbackText": "plain"}}});
        let out = chat_export_text(row);
        assert_eq!(out["body"], "Hi\n\nplain");
        assert_eq!(out["toolMetadata"], json!({"a": 1}));
        let same = json!({"body": "Hi", "toolMetadata": {"a": 1}});
        assert_eq!(chat_export_text(same.clone()), same);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_note_is_left_out_and_marks_the_archive_partial() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("js508-unreadable-{}", uuid::Uuid::new_v4()));
        let me = uuid::Uuid::new_v4();
        let folder = base.join(me.to_string());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("good.md"), b"GOOD-NOTE").unwrap();
        let locked = folder.join("locked.md");
        std::fs::write(&locked, b"LOCKED-SECRET").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&locked).is_ok() {
            // Running as a user who ignores file modes; the read cannot be made to fail here.
            std::fs::remove_dir_all(&base).unwrap();
            return;
        }
        let vaults = vault::Vaults::create(&base).unwrap();
        let ctx = vault::VaultContext::for_access(
            &vaults,
            &access_context::AccessContext::new(me, uuid::Uuid::new_v4()),
        )
        .unwrap();
        let notes = collect_owned_markdown(&ctx);
        let (mut manifest, mut files) = (String::new(), String::new());
        write_node(&notes_manifest(&notes), 0, &mut manifest);
        write_node(&notes_files(&notes), 0, &mut files);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_dir_all(&base).unwrap();

        assert_eq!(
            (notes.status, notes.complete, notes.eligible),
            ("partial", false, Some(2))
        );
        assert_eq!(notes.files.len(), 1);
        assert_eq!(notes.files[0].path, "good.md");
        assert!(
            manifest.contains("\"status\": \"partial\"")
                && manifest.contains("\"complete\": false")
        );
        assert!(manifest.contains("\"reason\": \"read-failed\""));
        let archive = format!("{manifest}{files}");
        for leak in [
            "LOCKED-SECRET",
            "Permission denied",
            "os error",
            base.to_str().unwrap(),
        ] {
            assert!(!archive.contains(leak), "archive must not carry {leak}");
        }
    }

    #[test]
    fn sections_keep_the_old_order() {
        let node = obj([
            ("z", Node::Json(json!([]))),
            ("a", obj([("k", Node::Json(json!({"b": 1})))])),
        ]);
        let mut out = String::new();
        write_node(&node, 0, &mut out);
        assert_eq!(
            out,
            "{\n  \"z\": [],\n  \"a\": {\n    \"k\": {\n      \"b\": 1\n    }\n  }\n}"
        );
    }
}
