//! Tool preparation as a background job. The payload holds a connection id and an operation
//! name, never tool text or a credential. Each tool runs a claim transaction that marks the
//! call as started, then a call transaction that asks the model and saves the result.
use std::sync::Arc;

use access_context::AccessContext;
use async_trait::async_trait;
use chrono::{SecondsFormat, Utc};
use moss_integrations::{sort::CredentialMatcher, tool::Tool};
use moss_platform_contracts::{Actor, Error as QueueError, Metadata};
use moss_platform_jobs::{JobHandler, Queue};
use safety_core::{
    db::{DataContext, Database},
    secret::SecretCipher,
};
use uuid::Uuid;

use crate::{
    jobs::{open_credential, payload},
    manifest::PREPARE_QUEUE,
    ports::{parse_json_reply, ModelFailure, SortModel},
    prepare::{
        after_call, before_call, failure_has_room, has_room, parse_map, targets, Failure, Reason,
        TargetsInput, MAX_OUTPUT_TOKENS,
    },
    store::{self, SavedEntry},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareOp {
    Prepare,
    Retry,
    ModelReady,
}

impl PrepareOp {
    pub fn name(self) -> &'static str {
        match self {
            PrepareOp::Prepare => "prepare",
            PrepareOp::Retry => "retry",
            PrepareOp::ModelReady => "model_ready",
        }
    }

    fn parse(text: &str) -> Self {
        match text {
            "retry" => PrepareOp::Retry,
            "model_ready" => PrepareOp::ModelReady,
            _ => PrepareOp::Prepare,
        }
    }
}

/// Queues one preparation run for a connection. Fails only when the queue refuses.
pub async fn enqueue_prepare(
    queue: &Queue,
    actor: Uuid,
    connection_id: &str,
    op: PrepareOp,
) -> Result<(), QueueError> {
    queue
        .enqueue(
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            PREPARE_QUEUE,
            payload(PREPARE_QUEUE, actor, connection_id, op.name()),
            Uuid::new_v4(),
            Utc::now(),
        )
        .await
        .map(|_| ())
}

#[derive(Debug, PartialEq, Eq)]
pub enum PrepareOutcome {
    SwitchedOff,
    NothingToPrepare,
    NoModel,
    CredentialsPaused,
    Prepared { calls: usize, written: usize },
    Stopped { calls: usize, written: usize },
    FailureHistoryFull,
}

pub struct PrepareJobs {
    pub db: Database,
    pub cipher: Option<Arc<SecretCipher>>,
    pub model: Arc<dyn SortModel>,
}

fn db_err<E>(_: E) -> QueueError {
    QueueError::Database
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn targets_for(row: &store::Row, op: PrepareOp) -> Vec<Tool> {
    let prep = parse_map(&row.classifier_preparation);
    let pick = |retry_failed: bool| {
        targets(&TargetsInput {
            tools: &row.discovered_tools,
            prep: &prep,
            sort: &row.classifier_sort,
            kept_out: &row.classifier_kept_out_tools,
            groups: &row.enabled_groups,
            enabled: &row.enabled_tools,
            muted: &row.muted_tools,
            retry_failed,
            retry_no_model: op == PrepareOp::ModelReady,
            now_ms: Utc::now().timestamp_millis(),
        })
    };
    if op != PrepareOp::Prepare {
        return pick(op == PrepareOp::Retry);
    }
    // A plain preparation also takes up a tool whose earlier call never came back. `targets`
    // leaves out a call that may still be running. Other failed tools wait for Try again.
    let chosen: Vec<String> = pick(false).into_iter().map(|tool| tool.name).collect();
    pick(true)
        .into_iter()
        .filter(|tool| {
            chosen.contains(&tool.name)
                || prep
                    .failures
                    .get(&tool.name)
                    .is_some_and(|failure| failure.reason == Reason::Interrupted)
        })
        .collect()
}

fn failure(reason: Reason, tool: &Tool) -> Failure {
    Failure {
        reason,
        fingerprint: crate::prepare::definition_fingerprint(tool),
        failed_at: now_iso(),
    }
}

/// The classifier runs only while the connection is enabled, switched on and error free.
fn classifier_active(row: &store::Row) -> bool {
    row.enabled && row.classifier_enabled && row.last_error.is_none()
}

impl PrepareJobs {
    fn access(actor: Uuid) -> AccessContext {
        AccessContext::new(actor, Uuid::new_v4())
    }

    pub async fn run(
        &self,
        actor: Uuid,
        connection_id: &str,
        op: PrepareOp,
    ) -> Result<PrepareOutcome, QueueError> {
        let access = Self::access(actor);

        let cx = DataContext::open(&self.db, &access).await.map_err(db_err)?;
        let first = self.first_transaction(&cx, actor, connection_id, op).await;
        let (names, credential) = match first {
            Ok(Ok(planned)) => {
                cx.commit().await.map_err(db_err)?;
                planned
            }
            Ok(Err(outcome)) => {
                cx.commit().await.map_err(db_err)?;
                return Ok(outcome);
            }
            Err(error) => return Err(error),
        };
        let matcher = CredentialMatcher::new(credential.as_deref());

        let (mut calls, mut written) = (0usize, 0usize);
        let mut remaining = names.into_iter().collect::<std::collections::VecDeque<_>>();
        while let Some(name) = remaining.pop_front() {
            // Claim: lock the row, re-read the target, then record the started call.
            let cx = DataContext::open(&self.db, &access).await.map_err(db_err)?;
            let Some(row) = store::get(cx.db(), connection_id, true)
                .await
                .map_err(db_err)?
            else {
                cx.commit().await.map_err(db_err)?;
                continue;
            };
            if !classifier_active(&row) {
                cx.commit().await.map_err(db_err)?;
                return Ok(PrepareOutcome::SwitchedOff);
            }
            let Some(tool) = targets_for(&row, op).into_iter().find(|t| t.name == name) else {
                cx.commit().await.map_err(db_err)?;
                continue;
            };
            let map = parse_map(&row.classifier_preparation);
            if !failure_has_room(&map, &row.discovered_tools, &name) {
                cx.commit().await.map_err(db_err)?;
                return Ok(PrepareOutcome::FailureHistoryFull);
            }
            let reason = if !has_room(&map, &name) {
                Some(Reason::TooManyTools)
            } else {
                None
            };
            let mark = failure(reason.unwrap_or(Reason::Interrupted), &tool);
            store::save_preparation_failure(cx.db(), connection_id, &name, &mark)
                .await
                .map_err(db_err)?;
            cx.commit().await.map_err(db_err)?;
            if reason.is_some() {
                continue;
            }

            // Call: checks, the model, then the save.
            let cx = DataContext::open(&self.db, &access).await.map_err(db_err)?;
            let (prompt, arguments, fingerprint) = match before_call(&tool, &matcher) {
                Ok(parts) => parts,
                Err(reason) => {
                    store::save_preparation_failure(
                        cx.db(),
                        connection_id,
                        &name,
                        &failure(reason, &tool),
                    )
                    .await
                    .map_err(db_err)?;
                    cx.commit().await.map_err(db_err)?;
                    continue;
                }
            };
            calls += 1;
            let reply = match self.model.run(actor, &prompt, MAX_OUTPUT_TOKENS).await {
                Err(ModelFailure::NotReady) => {
                    cx.commit().await.map_err(db_err)?;
                    return Ok(PrepareOutcome::Stopped { calls, written });
                }
                Err(ModelFailure::Error) => {
                    store::save_preparation_failure(
                        cx.db(),
                        connection_id,
                        &name,
                        &failure(Reason::ProviderError, &tool),
                    )
                    .await
                    .map_err(db_err)?;
                    for rest in remaining.drain(..) {
                        if let Some(t) = row.discovered_tools.iter().find(|t| t.name == rest) {
                            store::save_preparation_failure(
                                cx.db(),
                                connection_id,
                                &rest,
                                &failure(Reason::ProviderError, t),
                            )
                            .await
                            .map_err(db_err)?;
                        }
                    }
                    cx.commit().await.map_err(db_err)?;
                    return Ok(PrepareOutcome::Stopped { calls, written });
                }
                Ok(text) => parse_json_reply(&text).unwrap_or(serde_json::Value::Null),
            };
            match after_call(&reply, fingerprint, arguments) {
                Ok(p) => {
                    let saved =
                        store::save_prepared_entry(cx.db(), connection_id, &name, &p, &now_iso())
                            .await
                            .map_err(db_err)?;
                    match saved {
                        SavedEntry::Saved => written += 1,
                        SavedEntry::TooMany => {
                            store::save_preparation_failure(
                                cx.db(),
                                connection_id,
                                &name,
                                &failure(Reason::TooManyTools, &tool),
                            )
                            .await
                            .map_err(db_err)?;
                        }
                        SavedEntry::NotFound | SavedEntry::Conflict => {}
                    }
                }
                Err(reason) => {
                    store::save_preparation_failure(
                        cx.db(),
                        connection_id,
                        &name,
                        &failure(reason, &tool),
                    )
                    .await
                    .map_err(db_err)?;
                }
            }
            cx.commit().await.map_err(db_err)?;
        }
        Ok(PrepareOutcome::Prepared { calls, written })
    }

    /// Reads the connection, picks the tools to prepare and opens the credential.
    async fn first_transaction(
        &self,
        cx: &DataContext,
        actor: Uuid,
        id: &str,
        op: PrepareOp,
    ) -> Result<Result<(Vec<String>, Option<String>), PrepareOutcome>, QueueError> {
        let Some(row) = store::get(cx.db(), id, false).await.map_err(db_err)? else {
            return Ok(Err(PrepareOutcome::NothingToPrepare));
        };
        if !classifier_active(&row) {
            return Ok(Err(PrepareOutcome::SwitchedOff));
        }
        let targets = targets_for(&row, op);
        if targets.is_empty() {
            return Ok(Err(PrepareOutcome::NothingToPrepare));
        }
        if self.model.select(actor).await.is_none() {
            if op != PrepareOp::ModelReady {
                for tool in &targets {
                    store::save_preparation_failure(
                        cx.db(),
                        id,
                        &tool.name,
                        &failure(Reason::NoModel, tool),
                    )
                    .await
                    .map_err(db_err)?;
                }
            }
            return Ok(Err(PrepareOutcome::NoModel));
        }
        let credential = match open_credential(&self.cipher, cx.db(), id).await {
            Ok(value) => value,
            Err(()) => return Ok(Err(PrepareOutcome::CredentialsPaused)),
        };
        Ok(Ok((
            targets.into_iter().map(|t| t.name).collect(),
            credential,
        )))
    }
}

#[async_trait]
impl JobHandler for PrepareJobs {
    async fn execute_in_data_context(
        &self,
        actor: Actor,
        metadata: &Metadata,
    ) -> Result<(), QueueError> {
        let params = metadata.params().ok_or(QueueError::InvalidPayload)?;
        let id = params["connectionId"]
            .as_str()
            .ok_or(QueueError::InvalidPayload)?;
        let op = PrepareOp::parse(params["op"].as_str().unwrap_or("prepare"));
        self.run(actor.user_id(), id, op).await.map(|_| ())
    }
}
