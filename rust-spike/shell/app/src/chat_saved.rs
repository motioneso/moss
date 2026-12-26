//! The drawer's conversations, saved in Postgres.
//!
//! Every call opens its own short data context for the signed-in owner and commits before it
//! returns, so no transaction (or the thread-selection lock) is held across a turn.
//! `ChatStore` is the seam: `Pg` saves, `Memory` keeps the list for the process only and backs
//! the tests that run without a database.

#[cfg(test)]
use std::sync::Mutex;
use std::sync::{Arc, OnceLock};

use moss_chat_store as store;
use moss_host_jobs::extract_facts;
use moss_host_jobs::model_jobs::{self, SummaryDue};

use crate::chat_replay;
use moss_shell_contract::{ChatMessage, ChatRole, ChatThreadSummary};
use safety_core::access::AccessContext;
use safety_core::db::DataContext;
use safety_core::http::Platform;
use uuid::Uuid;

/// The old app lists every conversation, so imported chats all show.
const LIST_LIMIT: i64 = i64::MAX;

/// What a fresh agent session is handed back from a saved conversation.
pub enum Replay {
    /// Nothing saved to hand over.
    Nothing,
    /// The summary and saved turns to put ahead of the next message.
    Block(String),
    /// Too long to hand over. The text says why, in the old app's words.
    Refused(&'static str),
}

/// The job queue and the summary model, which the server starts after the chat store exists.
#[derive(Clone, Copy)]
pub struct Summaries {
    pub queue: &'static OnceLock<Arc<moss_platform_jobs::Queue>>,
    pub model: &'static OnceLock<Arc<dyn moss_host_jobs::model_jobs::ModelPort>>,
}

/// What the drawer shows: one conversation and its messages.
pub struct View {
    pub messages: Vec<ChatMessage>,
    /// The `turnId` of the newest saved assistant message, so `thread()` never renders live
    /// progress beside an already-committed reply.
    pub last_assistant_turn_id: Option<String>,
    /// Pending follow-up messages queued to run after the active job finishes.
    pub queued: Vec<moss_shell_contract::QueuedMessage>,
}

/// How a voice turn's start went.
pub enum VoiceBegin {
    /// The request is claimed and the question saved with its reserved id.
    Started(Uuid),
    /// The request was no longer waiting.
    Unclaimed,
    /// Main is not the conversation the drawer shows, so the request stays queued.
    Deferred,
}

pub enum Outcome<'a> {
    Reply(&'a str),
    Failed(&'a str),
}

pub trait ChatStore: Send + Sync {
    /// The current conversation, creating Main when the owner has none.
    fn view(&self) -> Result<View, String>;
    /// The conversation the next message goes to, creating Main when the owner has none.
    fn current(&self) -> Result<Uuid, String>;
    /// Saves the person's message in the current conversation and returns that conversation.
    fn begin_turn(&self, text: &str, turn: &str) -> Result<Uuid, String>;
    fn begin_attached(
        &self,
        text: &str,
        turn: &str,
        attachments: &[moss_shell_contract::ChatAttachment],
    ) -> Result<Uuid, String> {
        if !attachments.is_empty() {
            return Err("Attachment persistence unavailable".into());
        }
        self.begin_turn(text, turn)
    }
    /// Saves the end of a turn. A failed turn is saved as the old app's interrupted-reply note;
    /// the runner's own error text stays out of the database.
    fn finish_turn(&self, thread: Uuid, turn: &str, outcome: Outcome<'_>) -> Result<(), String>;
    /// Saves the end of a turn along with its completed plain-word steps.
    fn finish_turn_with_steps(
        &self,
        thread: Uuid,
        turn: &str,
        outcome: Outcome<'_>,
        _steps: &[moss_shell_contract::ChatStep],
    ) -> Result<(), String> {
        self.finish_turn(thread, turn, outcome)
    }
    /// Saves the end of a turn along with its completed steps and settled background job card.
    fn finish_turn_with_job(
        &self,
        thread: Uuid,
        turn: &str,
        outcome: Outcome<'_>,
        steps: &[moss_shell_contract::ChatStep],
        _job: Option<&moss_shell_contract::ChatJob>,
    ) -> Result<(), String> {
        self.finish_turn_with_steps(thread, turn, outcome, steps)
    }
    /// Persists a running background job marker on the turn's user message so a server restart
    /// settles it cleanly as `Stopped: Moss restarted`.
    fn record_running_job(
        &self,
        _thread: Uuid,
        _turn: &str,
        _boot_id: &str,
        _title: &str,
        _started_at_unix: i64,
        _steps: &[moss_shell_contract::ChatStep],
    ) -> Result<(), String> {
        Ok(())
    }
    /// Settles any background job left running by an earlier server boot as `Stopped: Moss restarted`.
    fn reconcile_restarted_jobs(&self, _current_boot_id: &str) -> Result<usize, String> {
        Ok(0)
    }
    /// Enqueues a metadata-only notification job (`chat.job-notify`, IDs + enum only).
    fn notify_job_event(&self, _thread: Uuid, _turn_id: &str, _notice_kind: &str) {}
    /// Stores a queued follow-up message in the current thread and enqueues its IDs-only job.
    fn enqueue_queued_message(&self, _text: &str) -> Result<(Uuid, Uuid), String> {
        Err("queued messages unavailable".into())
    }
    /// Lists queued follow-up messages for the current thread, oldest first.
    fn list_queued_messages(&self) -> Result<Vec<moss_shell_contract::QueuedMessage>, String> {
        Ok(Vec::new())
    }
    /// Loads one pending queued message without promoting it, returning `(thread_id, text)`.
    fn load_queued_message(&self, _message_id: Uuid) -> Result<Option<(Uuid, String)>, String> {
        Ok(None)
    }
    /// Atomically promotes a pending queued message to a sent turn and returns `(thread_id, text)`.
    fn promote_queued_message(
        &self,
        _message_id: Uuid,
        _turn_id: &str,
    ) -> Result<Option<(Uuid, String)>, String> {
        Ok(None)
    }
    /// Dismisses a pending queued message owned by this account.
    fn dismiss_queued_message(&self, _message_id: Uuid) -> Result<bool, String> {
        Ok(false)
    }
    /// Saves the result of a mute request in the turn's conversation, so the pill or the choices
    /// stay there after a reload.
    fn record_mute(
        &self,
        thread: Uuid,
        result: &moss_shell_contract::MuteResult,
    ) -> Result<(), String>;
    /// Claims a voice request and saves its transcript as the question, on the message ids the
    /// request reserved, in one step. Never leaves a claim without a saved question.
    fn begin_voice_turn(
        &self,
        _: &moss_chat_store::voice::Request,
        _: Uuid,
    ) -> Result<VoiceBegin, String> {
        Err("voice turns need the saved store".into())
    }
    /// The owner's voice request, for the job that offers it.
    fn voice_load(&self, _: Uuid) -> Result<Option<moss_chat_store::voice::Request>, String> {
        Err("voice requests need the saved store".into())
    }
    fn voice_settle(
        &self,
        _: Uuid,
        _: moss_host_jobs::voice_request::Settle,
    ) -> Result<(), String> {
        Err("voice requests need the saved store".into())
    }
    /// The memory to put ahead of one message, found with the person's own words. Never marks
    /// the conversation as holding outside content.
    fn recall_for_turn(&self, _question: &str) -> Result<moss_chat_store::Recall, String> {
        Ok(Default::default())
    }
    /// What to put ahead of the next message when the agent starts a conversation it has not
    /// seen. Call it before `begin_turn`, so the new question is never part of it. A replay that
    /// does not fit is refused and a summary run is requested.
    fn replay(&self, thread: Uuid) -> Result<Replay, String>;
    /// For a long-running agent session. The replay to start a fresh session from, when a summary
    /// is accepted and the replay fits. Otherwise a summary run is requested and `None` is
    /// returned, so the healthy session keeps serving.
    fn rollover(&self, thread: Uuid) -> Result<Option<String>, String>;

    fn threads(&self) -> Result<Vec<ChatThreadSummary>, String>;
    fn open_side_chat(&self) -> Result<View, String>;
    /// `None` when the conversation is not the owner's.
    fn select(&self, thread: Uuid) -> Result<Option<View>, String>;
}

fn role(r: store::Role) -> ChatRole {
    match r {
        store::Role::User => ChatRole::User,
        store::Role::Assistant => ChatRole::Assistant,
    }
}

async fn view_of(db: &tokio_postgres::Client, thread: Uuid) -> Result<View, tokio_postgres::Error> {
    let stored = store::messages(db, thread).await?;
    let last_assistant_turn_id = stored
        .iter()
        .rev()
        .find(|m| matches!(m.role, store::Role::Assistant) && m.turn_id.is_some())
        .and_then(|m| m.turn_id.clone());
    let messages = stored
        .into_iter()
        .map(|m| ChatMessage {
            id: m.id.to_string(),
            role: role(m.role),
            text: m.body,
            failed: m.failed,
            attachments: m
                .attachments
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default(),
            mute: m
                .mute
                .as_ref()
                .and_then(moss_shell_contract::MuteResult::read),
            steps: m
                .steps
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default(),
            job: m.job.and_then(|v| serde_json::from_value(v).ok()),
        })
        .collect();
    let queued = store::list_queued_messages(db, thread)
        .await?
        .into_iter()
        .map(|(id, text)| moss_shell_contract::QueuedMessage {
            id: id.to_string(),
            text,
        })
        .collect();
    Ok(View {
        messages,
        last_assistant_turn_id,
        queued,
    })
}

pub struct Pg {
    platform: Arc<Platform>,
    access: AccessContext,
    runtime: tokio::runtime::Handle,
    summaries: Option<Summaries>,
}

/// The summary run due for a thread's counted turns, if their uncovered part outgrew the replay.
fn due_of(thread: Uuid, state: &store::SummaryState) -> Option<SummaryDue> {
    let (_, uncovered) = state.split();
    let sizes: Vec<(Uuid, usize)> = uncovered
        .iter()
        .map(|t| {
            (
                t.id,
                chat_replay::saved_turn_tokens(t.user, &t.body, t.attachments.as_ref()),
            )
        })
        .collect();
    let through = model_jobs::due_through(&sizes)?;
    Some(SummaryDue {
        thread,
        revision: state.revision,
        covered: state.frontier,
        through,
    })
}

/// The user message a reply answers: the nearest user message before it.
fn user_before(messages: &[store::StoredMessage], reply: Uuid) -> Option<Uuid> {
    let at = messages.iter().position(|m| m.id == reply)?;
    messages[..at]
        .iter()
        .rev()
        .find(|m| matches!(m.role, store::Role::User))
        .map(|m| m.id)
}

impl Pg {
    /// Call from inside the server's runtime.
    pub fn new(platform: Arc<Platform>, access: AccessContext) -> Self {
        Self {
            platform,
            access,
            runtime: tokio::runtime::Handle::current(),
            summaries: None,
        }
    }

    pub fn attachment_is_saved(&self, id: &str) -> Result<bool, String> {
        let id = id.to_owned();
        self.run(move |db| Box::pin(async move {
            let row = db.query_one(
                "SELECT EXISTS(SELECT 1 FROM app.chat_messages WHERE role='user' AND tool_metadata->'attachments' @> jsonb_build_array(jsonb_build_object('id', $1::text)))",
                &[&id],
            ).await?;
            Ok(row.get(0))
        }))
    }

    /// Lets this store queue summary runs once the server's job queue and model exist.
    pub fn with_summaries(mut self, summaries: Summaries) -> Self {
        self.summaries = Some(summaries);
        self
    }

    /// Runs a future to its end from a plain thread or from a runtime worker.
    fn block<T>(&self, work: impl std::future::Future<Output = T>) -> T {
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::task::block_in_place(|| self.runtime.block_on(work))
        } else {
            self.runtime.block_on(work)
        }
    }

    /// Queues a summary run. Only ids and counters go into the job.
    fn queue_summary(&self, due: &SummaryDue) -> bool {
        let Some(queue) = self.summaries.and_then(|s| s.queue.get()) else {
            return false;
        };
        self.block(model_jobs::enqueue_summary(
            queue,
            self.access.actor_user_id(),
            due,
        ))
        .is_ok()
    }

    /// Queues the jobs that follow a saved reply, as the old app did right after the commit.
    /// Each job is keyed so one reply queues it at most once, and carries ids only.
    ///
    /// Old order and conditions (`packages/chat/src/live/persistence.ts`), all skipped for a
    /// private thread, which `finish_turn` never reaches:
    ///  1. `chat.embed-turn`, always.
    ///  2. `chat.extract-facts`, always. Payload: actor, thread, `userMessageId`,
    ///     `assistantMessageId`.
    ///  3. `chat.summarize-conversation`, when the uncovered turns outgrew the replay.
    ///  4. `chat.archive-day`, only when the owner's archive setting is on. Payload: actor and
    ///     `localDate`, the owner's local day of the turn (days since 1970-01-01, because job parameters hold no text).
    fn queue_follow_ups(
        &self,
        thread: Uuid,
        user: Option<Uuid>,
        reply: Uuid,
        due: Option<SummaryDue>,
    ) {
        let actor = self.access.actor_user_id();
        if let Some(queue) = self.summaries.and_then(|s| s.queue.get()) {
            if self
                .block(model_jobs::enqueue_embed_turn(queue, actor, thread, reply))
                .is_err()
            {
                eprintln!("moss-server: could not queue a chat embedding");
            }
        }
        if let (Some(queue), Some(user)) = (self.summaries.and_then(|s| s.queue.get()), user) {
            if self
                .block(extract_facts::enqueue_extract_facts(
                    queue, actor, thread, user, reply,
                ))
                .is_err()
            {
                eprintln!("moss-server: could not queue a fact extraction");
            }
        }
        let can = match self.summaries.and_then(|s| s.model.get()) {
            Some(model) => self.block(model.can_summarize(actor)),
            None => false,
        };
        if let Some(due) = due.filter(|_| can) {
            if !self.queue_summary(&due) {
                eprintln!("moss-server: could not queue a chat summary");
            }
        }
        self.queue_archive_day(reply);
    }

    /// Queues the day's archive run when the owner's setting is on.
    fn queue_archive_day(&self, reply: Uuid) {
        let Some(queue) = self.summaries.and_then(|s| s.queue.get()) else {
            return;
        };
        let actor = self.access.actor_user_id();
        let now = chrono::Utc::now();
        let day = match self.run(move |db| {
            Box::pin(moss_host_jobs::archive_job::local_day_if_enabled(
                db, actor, now,
            ))
        }) {
            Ok(Some(day)) => day,
            Ok(None) => return,
            Err(_) => {
                eprintln!("moss-server: could not read the chat archive setting");
                return;
            }
        };
        if self
            .block(moss_host_jobs::archive_job::enqueue_archive_day(
                queue, actor, &day, reply,
            ))
            .is_err()
        {
            eprintln!("moss-server: could not queue the chat archive");
        }
    }

    /// The text for a replay that cannot fit, after requesting the summary run that would let
    /// the next resume fit.
    fn refuse(&self, due: Option<SummaryDue>) -> &'static str {
        let Some(due) = due else {
            return chat_replay::COULD_NOT_CONDENSE;
        };
        let Some(summaries) = self.summaries else {
            return chat_replay::COULD_NOT_CONDENSE;
        };
        let Some(model) = summaries.model.get() else {
            return chat_replay::NEEDS_SUMMARY_MODEL;
        };
        if !self.block(model.can_summarize(self.access.actor_user_id())) {
            return chat_replay::NEEDS_SUMMARY_MODEL;
        }
        if self.queue_summary(&due) {
            chat_replay::TOO_LONG_TO_RESUME
        } else {
            chat_replay::COULD_NOT_CONDENSE
        }
    }

    /// The memory block for one message: saved facts and passages recalled from past
    /// conversations by the person's own words, when the owner allows them. Empty when there is
    /// nothing to recall. A question vector that cannot be made, or a search that fails, leaves
    /// out the passages only. Every line is cleaned of secrets first.
    fn memory_block(&self, question: &str) -> Result<moss_chat_store::Recall, String> {
        let (recall, facts_on) = self.run(|db| Box::pin(store::memory_settings(db)))?;
        if !recall {
            return Ok(Default::default());
        }
        let facts: Vec<String> = if facts_on {
            self.run(|db| Box::pin(store::active_facts(db)))?
        } else {
            Vec::new()
        };
        let actor = self.access.actor_user_id();
        let words: String = question.chars().take(2_000).collect();
        let vector = if words.trim().is_empty() {
            None
        } else {
            self.summaries
                .and_then(|s| s.model.get())
                .map(|model| self.block(model.embed_query(actor, &words)))
        };
        let (passages, unknown): (Vec<(String, String)>, bool) = match vector {
            Some(Ok(done)) => {
                let literal = format!(
                    "[{}]",
                    done.vector
                        .iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                );
                match self.run(move |db| {
                    Box::pin(async move { store::recall_candidates(db, &literal).await })
                }) {
                    Ok(found) => store::rank_flagged(found),
                    Err(_) => {
                        eprintln!("moss-server: could not search past conversations for recall");
                        (Vec::new(), false)
                    }
                }
            }
            _ => (Vec::new(), false),
        };
        let mut recall = assemble_recall(&passages, &facts);
        recall.unknown_history = unknown && recall.count > 0;
        Ok(recall)
    }

    /// Runs one short transaction. Safe from a plain thread and from a runtime worker.
    fn run<T: Send>(
        &self,
        f: impl for<'a> FnOnce(
                &'a tokio_postgres::Client,
            ) -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<T, tokio_postgres::Error>> + Send + 'a>,
            > + Send,
    ) -> Result<T, String> {
        let work = async {
            let cx = DataContext::open(&self.platform.app, &self.access)
                .await
                .map_err(|e| format!("{e:?}"))?;
            let out = f(cx.db()).await.map_err(|e| e.to_string())?;
            cx.commit().await.map_err(|e| format!("{e:?}"))?;
            Ok::<T, String>(out)
        };
        self.block(work)
    }
}

impl ChatStore for Pg {
    fn recall_for_turn(&self, question: &str) -> Result<moss_chat_store::Recall, String> {
        self.memory_block(question)
    }
    fn view(&self) -> Result<View, String> {
        self.run(|db| {
            Box::pin(async move {
                let thread = store::ensure_current(db).await?;
                view_of(db, thread).await
            })
        })
    }

    fn current(&self) -> Result<Uuid, String> {
        self.run(|db| Box::pin(async move { store::ensure_current(db).await }))
    }

    fn begin_turn(&self, text: &str, turn: &str) -> Result<Uuid, String> {
        self.begin_attached(text, turn, &[])
    }
    fn begin_attached(
        &self,
        text: &str,
        turn: &str,
        attachments: &[moss_shell_contract::ChatAttachment],
    ) -> Result<Uuid, String> {
        let attachments = attachments.to_vec();
        // The shared chat table requires a nonempty body. Keep attachment-only turns
        // readable without changing that constraint or putting file content in the row.
        let text = if text.trim().is_empty() && !attachments.is_empty() {
            "Attached files"
        } else {
            text
        };
        let (text, turn) = (text.to_owned(), turn.to_owned());
        self.run(move |db| Box::pin(async move {
            let thread = store::ensure_current(db).await?;
            let tools = serde_json::json!({"selectedTools": [], "turnId": turn, "attachments": attachments});
            store::insert_message(db, &store::NewMessage {
                id: Uuid::new_v4(), thread, role: store::Role::User, status: store::Status::Stored,
                body: &text, origin: None, tool_metadata: Some(&tools), created_at: None,
            }).await?;
            store::name_from_first_question(db, thread, &text).await?;
            Ok(thread)
        }))
    }

    fn voice_load(&self, id: Uuid) -> Result<Option<moss_chat_store::voice::Request>, String> {
        self.run(move |db| {
            Box::pin(async move { moss_chat_store::voice::get(db, id, false).await })
        })
    }

    fn voice_settle(
        &self,
        id: Uuid,
        how: moss_host_jobs::voice_request::Settle,
    ) -> Result<(), String> {
        use moss_host_jobs::voice_request::Settle;
        self.run(move |db| {
            Box::pin(async move {
                let now = chrono::Utc::now();
                match how {
                    Settle::Interrupt => moss_chat_store::voice::interrupt(db, id, now).await,
                    Settle::Hold => {
                        moss_chat_store::voice::hold_for_confirmation(db, id, now).await
                    }
                }
            })
        })
    }

    fn begin_voice_turn(
        &self,
        request: &moss_chat_store::voice::Request,
        boot: Uuid,
    ) -> Result<VoiceBegin, String> {
        let (id, thread, turn) = (request.id, request.thread, request.turn_id);
        self.run(move |db| {
            Box::pin(async move {
                store::lock_thread_selection(db).await?;
                // Only Main as the drawer shows it takes a voice turn. Anything else waits, unchanged.
                if store::find_current(db).await? != Some(thread) {
                    return Ok(VoiceBegin::Deferred);
                }
                let Some(claimed) =
                    moss_chat_store::voice::claim(db, id, boot, chrono::Utc::now()).await?
                else {
                    return Ok(VoiceBegin::Unclaimed);
                };
                let tools = serde_json::json!({"selectedTools": [], "turnId": turn.to_string()});
                store::insert_message(
                    db,
                    &store::NewMessage {
                        id: claimed.user_message,
                        thread,
                        role: store::Role::User,
                        status: store::Status::Stored,
                        body: &claimed.transcript,
                        origin: None,
                        tool_metadata: Some(&tools),
                        created_at: None,
                    },
                )
                .await?;
                Ok(VoiceBegin::Started(thread))
            })
        })
    }

    fn record_mute(
        &self,
        thread: Uuid,
        result: &moss_shell_contract::MuteResult,
    ) -> Result<(), String> {
        let (body, value) = (
            result.text(),
            serde_json::to_value(result).map_err(|e| e.to_string())?,
        );
        self.run(move |db| {
            Box::pin(async move {
                if !store::owns_thread(db, thread).await? {
                    return Ok(());
                }
                store::insert_mute_result(db, thread, &body, &value).await?;
                Ok(())
            })
        })
    }

    fn finish_turn(&self, thread: Uuid, turn: &str, outcome: Outcome<'_>) -> Result<(), String> {
        self.finish_turn_with_job(thread, turn, outcome, &[], None)
    }

    fn finish_turn_with_steps(
        &self,
        thread: Uuid,
        turn: &str,
        outcome: Outcome<'_>,
        steps: &[moss_shell_contract::ChatStep],
    ) -> Result<(), String> {
        self.finish_turn_with_job(thread, turn, outcome, steps, None)
    }

    fn finish_turn_with_job(
        &self,
        thread: Uuid,
        turn: &str,
        outcome: Outcome<'_>,
        steps: &[moss_shell_contract::ChatStep],
        job: Option<&moss_shell_contract::ChatJob>,
    ) -> Result<(), String> {
        let turn = turn.to_owned();
        let steps = steps.to_vec();
        let job = job.cloned();
        let reply = match outcome {
            Outcome::Reply(r) => Some(r.to_owned()),
            Outcome::Failed(why) => {
                eprintln!("moss-server: chat turn failed: {why}");
                None
            }
        };
        let replied = reply.as_deref().is_some_and(|r| !r.trim().is_empty());
        let saved = self.run(move |db| Box::pin(async move {
            if !store::owns_thread(db, thread).await? {
                return Ok(None);
            }
            // A voice turn lands on the messages its request reserved, and settles the request in
            // the same transaction. A turn that did not reply leaves the request interrupted.
            let voice = match Uuid::parse_str(&turn) {
                Ok(t) => moss_chat_store::voice::by_turn(db, thread, t).await?,
                Err(_) => None,
            };
            if let Some(v) = voice.as_ref().filter(|_| !replied) {
                moss_chat_store::voice::interrupt(db, v.id, chrono::Utc::now()).await?;
            }
            let reserved = voice.filter(|v| replied && matches!(v.state.as_str(), "dispatching" | "interrupted"));
            let (body, status, mut tools) = match reply.as_deref().filter(|r| !r.trim().is_empty()) {
                Some(r) => (r, store::Status::Stored, serde_json::json!({"selectedTools": [], "turnId": turn})),
                None => {
                    let fallback = job
                        .as_ref()
                        .and_then(|j| j.summary.as_deref())
                        .unwrap_or(store::INTERRUPTED_REPLY_TEXT);
                    (
                        fallback,
                        store::Status::Error,
                        serde_json::json!({"selectedTools": [], "turnId": turn, "interruptedTurn": true}),
                    )
                }
            };
            if !steps.is_empty() {
                if let Some(obj) = tools.as_object_mut() {
                    obj.insert("steps".into(), serde_json::json!(steps));
                }
            }
            if let Some(ref card) = job {
                if let Some(obj) = tools.as_object_mut() {
                    obj.insert("job".into(), serde_json::json!(card));
                }
            }
            let _ = store::clear_running_job_marker(db, thread, &turn).await;
            let reply_id = store::insert_message(db, &store::NewMessage {
                id: reserved.as_ref().map_or_else(Uuid::new_v4, |v| v.assistant_message), thread, role: store::Role::Assistant, status,
                body, origin: None, tool_metadata: Some(&tools), created_at: None,
            }).await?;
            if let Some(v) = &reserved {
                moss_chat_store::voice::replied(db, v.id, chrono::Utc::now()).await?;
            }
            store::touch_if_current(db, thread).await?;
            if !replied {
                return Ok(None);
            }
            let due = store::summary_state(db, thread).await?.and_then(|state| due_of(thread, &state));
            let user = user_before(&store::messages(db, thread).await?, reply_id);
            Ok(Some((reply_id, user, due)))
        }))?;
        let Some((reply_id, user, due)) = saved else {
            return Ok(());
        };
        // Queued after the reply is committed, so each run reads the finished turn.
        self.queue_follow_ups(thread, user, reply_id, due);
        Ok(())
    }

    fn record_running_job(
        &self,
        thread: Uuid,
        turn: &str,
        boot_id: &str,
        title: &str,
        started_at_unix: i64,
        steps: &[moss_shell_contract::ChatStep],
    ) -> Result<(), String> {
        let turn = turn.to_owned();
        let meta = serde_json::json!({
            "id": turn,
            "title": title,
            "state": "running",
            "bootId": boot_id,
            "startedAtUnix": started_at_unix,
            "steps": steps,
        });
        self.run(move |db| {
            Box::pin(async move {
                if !store::owns_thread(db, thread).await? {
                    return Ok(());
                }
                store::record_running_job(db, thread, &turn, &meta).await
            })
        })
    }

    fn reconcile_restarted_jobs(&self, current_boot_id: &str) -> Result<usize, String> {
        let boot = current_boot_id.to_owned();
        self.run(move |db| {
            Box::pin(async move {
                let Some(thread) = store::find_current(db).await? else {
                    return Ok(0);
                };
                store::reconcile_restarted_jobs(db, thread, &boot).await
            })
        })
    }

    fn notify_job_event(&self, thread: Uuid, turn_id: &str, notice_kind: &str) {
        let Some(queue) = self.summaries.and_then(|s| s.queue.get()).cloned() else {
            return;
        };
        let Ok(turn_uuid) = Uuid::parse_str(turn_id) else {
            return;
        };
        let actor = self.access.actor_user_id();
        let notice = notice_kind.to_owned();
        self.runtime.spawn(async move {
            if let Err(e) = moss_host_jobs::chat_background_jobs::enqueue_job_notify(
                &queue, actor, thread, turn_uuid, &notice,
            )
            .await
            {
                eprintln!("moss-server: could not enqueue chat job notification: {e:?}");
            }
        });
    }

    fn enqueue_queued_message(&self, text: &str) -> Result<(Uuid, Uuid), String> {
        let body = text.to_owned();
        let (thread, msg_id) = self.run(move |db| {
            Box::pin(async move {
                let thread = store::ensure_current(db).await?;
                let id = store::insert_queued_message(db, thread, &body).await?;
                Ok((thread, id))
            })
        })?;
        if let Some(queue) = self.summaries.and_then(|s| s.queue.get()).cloned() {
            let actor = self.access.actor_user_id();
            self.runtime.spawn(async move {
                if let Err(e) = moss_host_jobs::chat_background_jobs::enqueue_queued_turn(
                    &queue, actor, thread, msg_id,
                )
                .await
                {
                    eprintln!("moss-server: could not enqueue queued chat turn: {e:?}");
                }
            });
        }
        Ok((thread, msg_id))
    }

    fn list_queued_messages(&self) -> Result<Vec<moss_shell_contract::QueuedMessage>, String> {
        self.run(|db| {
            Box::pin(async move {
                let Some(thread) = store::find_current(db).await? else {
                    return Ok(Vec::new());
                };
                Ok(store::list_queued_messages(db, thread)
                    .await?
                    .into_iter()
                    .map(|(id, text)| moss_shell_contract::QueuedMessage {
                        id: id.to_string(),
                        text,
                    })
                    .collect())
            })
        })
    }

    fn load_queued_message(&self, message_id: Uuid) -> Result<Option<(Uuid, String)>, String> {
        self.run(move |db| {
            Box::pin(async move { store::load_queued_message(db, message_id).await })
        })
    }

    fn promote_queued_message(
        &self,
        message_id: Uuid,
        turn_id: &str,
    ) -> Result<Option<(Uuid, String)>, String> {
        let turn = turn_id.to_owned();
        self.run(move |db| {
            Box::pin(async move { store::promote_queued_message(db, message_id, &turn).await })
        })
    }

    fn dismiss_queued_message(&self, message_id: Uuid) -> Result<bool, String> {
        self.run(move |db| {
            Box::pin(async move { store::dismiss_queued_message(db, message_id).await })
        })
    }

    fn rollover(&self, thread: Uuid) -> Result<Option<String>, String> {
        let measured = self.run(move |db| {
            Box::pin(async move {
                let Some(state) = store::summary_state(db, thread).await? else {
                    return Ok(None);
                };
                let (summary, uncovered) = state.split();
                let accepted = summary.is_some();
                let summary_tokens = summary.map_or(0, chat_replay::estimate_tokens);
                let replay_tokens: usize = uncovered
                    .iter()
                    .map(|t| {
                        chat_replay::saved_turn_tokens(t.user, &t.body, t.attachments.as_ref())
                    })
                    .sum();
                // A fresh launch's memory seed may use its whole budget, so check the worst case.
                let fits = accepted
                    && chat_replay::fits(
                        chat_replay::SEED_BUDGET_TOKENS,
                        summary_tokens,
                        replay_tokens,
                    );
                Ok(Some((fits, due_of(thread, &state))))
            })
        })?;
        let Some((fits, due)) = measured else {
            return Ok(None);
        };
        if !fits {
            if let Some(due) = due {
                let can = match self.summaries.and_then(|s| s.model.get()) {
                    Some(model) => self.block(model.can_summarize(self.access.actor_user_id())),
                    None => false,
                };
                if can && !self.queue_summary(&due) {
                    eprintln!("moss-server: could not queue a chat summary");
                }
            }
            return Ok(None);
        }
        Ok(match self.replay(thread)? {
            Replay::Block(block) => Some(block),
            _ => None,
        })
    }

    fn replay(&self, thread: Uuid) -> Result<Replay, String> {
        enum Read {
            Block(Option<String>),
            TooLong(Option<SummaryDue>),
        }
        // Memory is recalled for every message, so a fresh session carries none of its own.
        let seed = String::new();
        let seed_tokens = 0;
        let read = self.run(move |db| {
            Box::pin(async move {
                // No turn of this conversation is running, so a question without a reply is a turn
                // an earlier run left unfinished. It replays as the question plus the interrupted note.
                if store::repair_interrupted(db, thread).await? > 0 {
                    eprintln!("moss-server: stored interrupted-reply notes for unfinished turns");
                }
                let Some(state) = store::summary_state(db, thread).await? else {
                    return Ok(Read::Block(None));
                };
                let (summary, uncovered) = state.split();
                let summary_tokens = summary.map_or(0, chat_replay::estimate_tokens);
                let replay_tokens: usize = uncovered
                    .iter()
                    .map(|t| {
                        chat_replay::saved_turn_tokens(t.user, &t.body, t.attachments.as_ref())
                    })
                    .sum();
                if !chat_replay::fits(seed_tokens, summary_tokens, replay_tokens) {
                    return Ok(Read::TooLong(due_of(thread, &state)));
                }
                Ok(Read::Block(chat_replay::handover_saved(
                    &seed,
                    summary,
                    uncovered
                        .iter()
                        .map(|t| (t.user, t.body.clone(), t.attachments.clone())),
                )))
            })
        })?;
        Ok(match read {
            Read::Block(Some(block)) => Replay::Block(block),
            Read::Block(None) => Replay::Nothing,
            Read::TooLong(due) => Replay::Refused(self.refuse(due)),
        })
    }

    fn threads(&self) -> Result<Vec<ChatThreadSummary>, String> {
        self.run(|db| {
            Box::pin(async move {
                let current = store::find_current(db).await?;
                Ok(store::list_threads(db, LIST_LIMIT)
                    .await?
                    .into_iter()
                    .map(|t| ChatThreadSummary {
                        id: t.id.to_string(),
                        title: t.title,
                        is_main: t.is_main,
                        current: Some(t.id) == current,
                    })
                    .collect())
            })
        })
    }

    fn open_side_chat(&self) -> Result<View, String> {
        self.run(|db| {
            Box::pin(async move {
                let thread = store::open_side_chat(db).await?;
                view_of(db, thread).await
            })
        })
    }

    fn select(&self, thread: Uuid) -> Result<Option<View>, String> {
        self.run(move |db| {
            Box::pin(async move {
                if !store::select_thread(db, thread).await? {
                    return Ok(None);
                }
                Ok(Some(view_of(db, thread).await?))
            })
        })
    }
}

/// Keeps one conversation in memory. Nothing survives the process. Tests only.
#[cfg(test)]
#[derive(Default)]
pub struct Memory {
    messages: Mutex<Vec<ChatMessage>>,
    last_assistant_turn_id: Mutex<Option<String>>,
    running_job: Mutex<Option<MemoryRunningJob>>,
    queued: Mutex<Vec<(Uuid, String)>>,
    notices: Mutex<Vec<(Uuid, String, String)>>,
}

#[cfg(test)]
#[derive(Clone)]
struct MemoryRunningJob {
    turn_id: String,
    boot_id: String,
    title: String,
    started_at_unix: i64,
    steps: Vec<moss_shell_contract::ChatStep>,
}

#[cfg(test)]
impl Memory {
    pub fn notices(&self) -> Vec<(Uuid, String, String)> {
        self.notices.lock().expect("memory notices").clone()
    }
}

#[cfg(test)]
impl ChatStore for Memory {
    fn view(&self) -> Result<View, String> {
        Ok(View {
            messages: self.messages.lock().expect("memory chat").clone(),
            last_assistant_turn_id: self
                .last_assistant_turn_id
                .lock()
                .expect("memory turn")
                .clone(),
            queued: self
                .queued
                .lock()
                .expect("memory queued")
                .iter()
                .map(|(id, text)| moss_shell_contract::QueuedMessage {
                    id: id.to_string(),
                    text: text.clone(),
                })
                .collect(),
        })
    }
    fn current(&self) -> Result<Uuid, String> {
        Ok(Uuid::nil())
    }
    fn begin_turn(&self, text: &str, _: &str) -> Result<Uuid, String> {
        let mut m = self.messages.lock().expect("memory chat");
        let n = m.len();
        m.push(ChatMessage {
            id: format!("m{}", n + 1),
            role: ChatRole::User,
            text: text.to_owned(),
            failed: false,
            attachments: Vec::new(),
            mute: None,
            steps: Vec::new(),
            job: None,
        });
        Ok(Uuid::nil())
    }
    fn begin_attached(
        &self,
        text: &str,
        _: &str,
        attachments: &[moss_shell_contract::ChatAttachment],
    ) -> Result<Uuid, String> {
        let mut m = self.messages.lock().expect("memory chat");
        let n = m.len();
        m.push(ChatMessage {
            id: format!("m{}", n + 1),
            role: ChatRole::User,
            text: text.to_owned(),
            failed: false,
            attachments: attachments.to_vec(),
            mute: None,
            steps: Vec::new(),
            job: None,
        });
        Ok(Uuid::nil())
    }
    fn record_mute(&self, _: Uuid, result: &moss_shell_contract::MuteResult) -> Result<(), String> {
        let mut m = self.messages.lock().expect("memory chat");
        let n = m.len();
        m.push(ChatMessage {
            id: format!("m{}", n + 1),
            role: ChatRole::Assistant,
            attachments: Vec::new(),
            text: result.text(),
            failed: false,
            mute: Some(result.clone()),
            steps: Vec::new(),
            job: None,
        });
        Ok(())
    }
    fn finish_turn(&self, thread: Uuid, turn: &str, outcome: Outcome<'_>) -> Result<(), String> {
        self.finish_turn_with_job(thread, turn, outcome, &[], None)
    }
    fn finish_turn_with_steps(
        &self,
        thread: Uuid,
        turn: &str,
        outcome: Outcome<'_>,
        steps: &[moss_shell_contract::ChatStep],
    ) -> Result<(), String> {
        self.finish_turn_with_job(thread, turn, outcome, steps, None)
    }
    fn finish_turn_with_job(
        &self,
        _: Uuid,
        turn: &str,
        outcome: Outcome<'_>,
        steps: &[moss_shell_contract::ChatStep],
        job: Option<&moss_shell_contract::ChatJob>,
    ) -> Result<(), String> {
        let mut m = self.messages.lock().expect("memory chat");
        let n = m.len();
        let failed = matches!(outcome, Outcome::Failed(_));
        let text = match outcome {
            Outcome::Reply(r) => r.to_owned(),
            Outcome::Failed(why) => job
                .and_then(|j| j.summary.clone())
                .unwrap_or_else(|| format!("Moss could not reach your agent: {why}")),
        };
        m.push(ChatMessage {
            id: format!("m{}", n + 1),
            role: ChatRole::Assistant,
            attachments: Vec::new(),
            text,
            failed,
            mute: None,
            steps: steps.to_vec(),
            job: job.cloned(),
        });
        *self.last_assistant_turn_id.lock().expect("memory turn") = Some(turn.to_owned());
        let mut running = self.running_job.lock().expect("memory running");
        if running.as_ref().is_some_and(|r| r.turn_id == turn) {
            *running = None;
        }
        Ok(())
    }
    fn record_running_job(
        &self,
        _: Uuid,
        turn: &str,
        boot_id: &str,
        title: &str,
        started_at_unix: i64,
        steps: &[moss_shell_contract::ChatStep],
    ) -> Result<(), String> {
        *self.running_job.lock().expect("memory running") = Some(MemoryRunningJob {
            turn_id: turn.to_owned(),
            boot_id: boot_id.to_owned(),
            title: title.to_owned(),
            started_at_unix,
            steps: steps.to_vec(),
        });
        Ok(())
    }
    fn reconcile_restarted_jobs(&self, current_boot_id: &str) -> Result<usize, String> {
        let stale = {
            let mut running = self.running_job.lock().expect("memory running");
            match running.as_ref() {
                Some(r) if r.boot_id != current_boot_id => running.take(),
                _ => None,
            }
        };
        let Some(job) = stale else {
            return Ok(0);
        };
        let elapsed_secs = (chrono::Utc::now().timestamp() - job.started_at_unix).max(0) as u64;
        let steps_done = job
            .steps
            .iter()
            .filter(|s| s.status == moss_shell_contract::StepStatus::Done)
            .count();
        let card = moss_shell_contract::ChatJob {
            id: job.turn_id.clone(),
            title: job.title,
            state: moss_shell_contract::JobState::Stopped,
            status_text: Some("Stopped: Moss restarted".into()),
            elapsed_secs,
            steps_done,
            current_step: None,
            summary: Some("Stopped: Moss restarted.".into()),
            warning: None,
            steps: job.steps.clone(),
        };
        let mut m = self.messages.lock().expect("memory chat");
        let n = m.len();
        m.push(ChatMessage {
            id: format!("m{}", n + 1),
            role: ChatRole::Assistant,
            attachments: Vec::new(),
            text: "Stopped: Moss restarted.".into(),
            failed: true,
            mute: None,
            steps: job.steps,
            job: Some(card),
        });
        *self.last_assistant_turn_id.lock().expect("memory turn") = Some(job.turn_id);
        Ok(1)
    }
    fn notify_job_event(&self, thread: Uuid, turn_id: &str, notice_kind: &str) {
        self.notices.lock().expect("memory notices").push((
            thread,
            turn_id.to_owned(),
            notice_kind.to_owned(),
        ));
    }
    fn enqueue_queued_message(&self, text: &str) -> Result<(Uuid, Uuid), String> {
        let id = Uuid::new_v4();
        self.queued
            .lock()
            .expect("memory queued")
            .push((id, text.to_owned()));
        Ok((Uuid::nil(), id))
    }
    fn list_queued_messages(&self) -> Result<Vec<moss_shell_contract::QueuedMessage>, String> {
        Ok(self
            .queued
            .lock()
            .expect("memory queued")
            .iter()
            .map(|(id, text)| moss_shell_contract::QueuedMessage {
                id: id.to_string(),
                text: text.clone(),
            })
            .collect())
    }
    fn load_queued_message(&self, message_id: Uuid) -> Result<Option<(Uuid, String)>, String> {
        let q = self.queued.lock().expect("memory queued");
        Ok(q.iter()
            .find(|(id, _)| *id == message_id)
            .map(|(_, text)| (Uuid::nil(), text.clone())))
    }
    fn promote_queued_message(
        &self,
        message_id: Uuid,
        _: &str,
    ) -> Result<Option<(Uuid, String)>, String> {
        let mut q = self.queued.lock().expect("memory queued");
        let Some(pos) = q.iter().position(|(id, _)| *id == message_id) else {
            return Ok(None);
        };
        let (_, text) = q.remove(pos);
        drop(q);
        let mut m = self.messages.lock().expect("memory chat");
        let n = m.len();
        m.push(ChatMessage {
            id: format!("m{}", n + 1),
            role: ChatRole::User,
            text: text.clone(),
            failed: false,
            attachments: Vec::new(),
            mute: None,
            steps: Vec::new(),
            job: None,
        });
        Ok(Some((Uuid::nil(), text)))
    }
    fn dismiss_queued_message(&self, message_id: Uuid) -> Result<bool, String> {
        let mut q = self.queued.lock().expect("memory queued");
        let before = q.len();
        q.retain(|(id, _)| *id != message_id);
        Ok(q.len() != before)
    }
    fn replay(&self, _: Uuid) -> Result<Replay, String> {
        Ok(Replay::Nothing)
    }
    fn rollover(&self, _: Uuid) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn threads(&self) -> Result<Vec<ChatThreadSummary>, String> {
        Ok(Vec::new())
    }
    fn open_side_chat(&self) -> Result<View, String> {
        Err("side chats need the saved store".into())
    }
    fn select(&self, _: Uuid) -> Result<Option<View>, String> {
        Ok(None)
    }
}

/// Builds the memory block from ranked passages and facts. Secrets are cleaned out of every
/// line first, and the block keeps to the memory token budget.
fn assemble_recall(passages: &[(String, String)], facts: &[String]) -> moss_chat_store::Recall {
    let clean = safety_core::redact::redact_text;
    let passages: Vec<(String, String)> = passages
        .iter()
        .map(|(date, text)| (date.clone(), clean(text)))
        .collect();
    let facts: Vec<String> = facts.iter().map(|f| clean(f)).collect();
    let (text, count) = chat_replay::memory_seed_counted(&passages, &facts);
    moss_chat_store::Recall {
        text,
        count,
        unknown_history: false,
    }
}

#[cfg(test)]
mod recall_tests {
    use super::*;

    #[test]
    fn secrets_never_enter_the_recalled_block() {
        let secret = format!("sk-ant-api03-{}", "A".repeat(28));
        let passages = vec![(
            "2026-12-01".to_owned(),
            format!("User: my key is {secret} and Authorization: Bearer abcdef1234567890abcdef"),
        )];
        let facts = vec![format!("The password=hunter2hunter2 is {secret}")];
        let recall = assemble_recall(&passages, &facts);
        assert!(recall.count > 0);
        assert!(!recall.text.contains("abcdef1234567890abcdef"));
        assert!(!recall.text.contains("hunter2hunter2"));
    }

    #[test]
    fn the_block_keeps_to_the_budget_and_nothing_found_is_empty() {
        let facts: Vec<String> = (0..600)
            .map(|i| format!("fact {i} with enough padding to take real room in the block"))
            .collect();
        let passages: Vec<(String, String)> = (0..7)
            .map(|i| {
                (
                    "2026-12-01".to_owned(),
                    format!("{i} {}", "word ".repeat(500)),
                )
            })
            .collect();
        let recall = assemble_recall(&passages, &facts);
        assert!(chat_replay::estimate_tokens(&recall.text) <= chat_replay::SEED_BUDGET_TOKENS);
        assert!(recall.count > 0);
        assert_eq!(assemble_recall(&[], &[]), Default::default());
    }

    /// Run only through the gate (needs the throwaway database).
    #[tokio::test]
    #[ignore]
    async fn recall_stays_with_its_owner_and_skips_marked_chats() {
        use safety_core::db::{Database, RuntimeRole};
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let url = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n} is not set"));
        let (root, c) = tokio_postgres::connect(&url("JS48_BOOTSTRAP_URL"), tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = c.await;
        });
        let (me, other) = (Uuid::new_v4(), Uuid::new_v4());
        let vector = format!("[{}]", vec!["0.5"; 768].join(","));
        let mut threads = Vec::new();
        for (owner, label, tainted, has_row) in [
            (me, "mine-clean", false, true),
            (me, "mine-marked", true, true),
            (me, "mine-no-provenance", false, false),
            (other, "theirs-clean", false, true),
        ] {
            root.execute(
                "INSERT INTO app.users(id,email,name) VALUES($1,$2,'Recall') ON CONFLICT DO NOTHING",
                &[&owner, &format!("{owner}@example.test")],
            )
            .await
            .unwrap();
            let thread = Uuid::new_v4();
            root.execute(
                "INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at) VALUES ($1,$2,'t',false,'drawer',false,now())",
                &[&thread, &owner],
            )
            .await
            .unwrap();
            // The thread trigger may already have made a clean row.
            root.execute(
                "DELETE FROM app.chat_conversation_provenance WHERE thread_id=$1",
                &[&thread],
            )
            .await
            .unwrap();
            if has_row {
                if tainted {
                    root.execute(
                        "INSERT INTO app.chat_conversation_provenance(thread_id, owner_user_id, tainted_at, first_admission_path) VALUES ($1,$2,now(),'agent.web')",
                        &[&thread, &owner],
                    )
                    .await
                    .unwrap();
                } else {
                    root.execute(
                        "INSERT INTO app.chat_conversation_provenance(thread_id, owner_user_id) VALUES ($1,$2)",
                        &[&thread, &owner],
                    )
                    .await
                    .unwrap();
                }
            }
            root.execute(
                "INSERT INTO app.memory_chunks(owner_user_id, source_kind, source_path, line_start, line_end, content_hash, text, embedding) VALUES ($1,'chat',$2,0,0,$3,$4,$5::text::vector)",
                &[&owner, &thread.to_string(), &label, &label, &vector],
            )
            .await
            .unwrap();
            threads.push(thread);
        }
        // A clean chat of mine that holds a bare credential is never recalled either.
        root.execute(
            "INSERT INTO app.memory_chunks(owner_user_id, source_kind, source_path, line_start, line_end, content_hash, text, embedding) VALUES ($1,'chat',$2,1,1,'s',$4,$3::text::vector)",
            &[&me, &threads[0].to_string(), &vector, &format!("my key sk-ant-api03-{}", "A".repeat(16))],
        )
        .await
        .unwrap();
        root.execute(
            "INSERT INTO app.chat_memory_facts(owner_user_id, category, content) VALUES ($1,'fact','my-fact'),($1,'fact',$3),($2,'fact','their-fact')",
            &[&me, &other, &format!("key sk-ant-api03-{}", "A".repeat(16))],
        )
        .await
        .unwrap();
        let database = Database::connect(&url("JS48_APP_URL"), 2, RuntimeRole::App)
            .await
            .unwrap();
        let cx = DataContext::open(&database, &AccessContext::new(me, Uuid::new_v4()))
            .await
            .unwrap();
        let mut found: Vec<(String, bool)> = store::recall_candidates(cx.db(), &vector)
            .await
            .unwrap()
            .into_iter()
            .map(|c| (c.text, c.unknown))
            .collect();
        found.sort();
        let facts = store::active_facts(cx.db()).await.unwrap();
        cx.commit().await.unwrap();
        let expect = [
            ("mine-clean".to_owned(), false),
            ("mine-no-provenance".to_owned(), true),
        ];
        assert_eq!(
            found, expect,
            "known-marked and foreign chats stay out; unknown ones are flagged"
        );
        assert_eq!(facts, ["my-fact"]);

        // Row security already hides other people's rows. As the table owner it does not, so
        // this run leaves the query's own owner filter as the only guard.
        root.execute(
            "SELECT set_config('app.actor_user_id', $1, false)",
            &[&me.to_string()],
        )
        .await
        .unwrap();
        let mut bare: Vec<(String, bool)> = store::recall_candidates(&root, &vector)
            .await
            .unwrap()
            .into_iter()
            .map(|c| (c.text, c.unknown))
            .collect();
        bare.sort();
        let bare_facts = store::active_facts(&root).await.unwrap();
        assert_eq!(
            bare, expect,
            "the owner filter alone keeps foreign chats out"
        );
        assert_eq!(
            bare_facts,
            ["my-fact"],
            "the owner filter alone keeps foreign facts out"
        );
    }
}

#[cfg(test)]
mod follow_up_tests {
    use super::*;

    fn msg(id: u128, user: bool) -> store::StoredMessage {
        store::StoredMessage {
            id: Uuid::from_u128(id),
            role: if user {
                store::Role::User
            } else {
                store::Role::Assistant
            },
            body: String::new(),
            failed: false,
            mute: None,
            attachments: None,
            steps: None,
            job: None,
            turn_id: None,
        }
    }

    #[test]
    fn a_saved_turn_queues_the_fact_job_with_ids_only() {
        let (actor, thread) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let messages = [msg(10, true), msg(11, false), msg(12, true), msg(13, false)];
        let user = user_before(&messages, Uuid::from_u128(13)).expect("user message");
        assert_eq!(user, Uuid::from_u128(12));

        let (payload, key) =
            extract_facts::extract_facts_job(actor, thread, user, Uuid::from_u128(13));
        let params = &payload["params"];
        assert_eq!(params["threadId"], thread.to_string());
        assert_eq!(params["userMessageId"], user.to_string());
        assert_eq!(
            params["assistantMessageId"],
            Uuid::from_u128(13).to_string()
        );
        assert_eq!(params.as_object().map(|o| o.len()), Some(3));
        assert_eq!(
            key,
            extract_facts::extract_facts_job(actor, thread, user, Uuid::from_u128(13)).1
        );
        assert_ne!(
            key,
            extract_facts::extract_facts_job(actor, thread, user, Uuid::from_u128(11)).1
        );
    }

    #[test]
    fn attachment_manifests_can_make_condensation_due_even_when_bodies_are_short() {
        let metadata = serde_json::json!((1..=5)
            .map(|n| serde_json::json!({
                "id":Uuid::from_u128(n).to_string(), "fileName":"a".repeat(120),
                "mimeType":"application/pdf", "sizeBytes":100
            }))
            .collect::<Vec<_>>());
        let state = store::SummaryState {
            summary: None,
            frontier: None,
            revision: 0,
            turns: (10..50)
                .map(|n| store::CoverageTurn {
                    id: Uuid::from_u128(n),
                    user: true,
                    body: String::new(),
                    attachments: Some(metadata.clone()),
                })
                .collect(),
        };
        assert!(moss_host_jobs::model_jobs::due_through(
            &state
                .turns
                .iter()
                .map(|t| (t.id, t.tokens()))
                .collect::<Vec<_>>()
        )
        .is_none());
        assert!(due_of(Uuid::from_u128(42), &state).is_some());
        let tokens = state
            .turns
            .iter()
            .map(|t| chat_replay::saved_turn_tokens(t.user, &t.body, t.attachments.as_ref()))
            .sum();
        assert!(!chat_replay::fits(0, 0, tokens));
    }

    /// Real Postgres test covering restart recovery (`Stopped: Moss restarted`) and queued
    /// follow-up message insert / list / promote / dismiss / message-list filtering.
    #[tokio::test]
    #[ignore = "requires JS48_APP_URL and JS48_MIGRATION_URL"]
    async fn pg_restart_recovery_and_queued_messages_round_trip() {
        let app_url = std::env::var("JS48_APP_URL").expect("JS48_APP_URL");
        let mig_url = std::env::var("JS48_MIGRATION_URL").expect("JS48_MIGRATION_URL");
        let (root, conn) = tokio_postgres::connect(&mig_url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });

        let owner = Uuid::new_v4();
        let other = Uuid::new_v4();
        root.execute(
            "INSERT INTO app.users(id, email, name, is_instance_admin) VALUES ($1, $2, 'Restart Tester', false), ($3, $4, 'Other Admin', true)",
            &[
                &owner,
                &format!("{owner}@example.test"),
                &other,
                &format!("{other}@example.test"),
            ],
        )
        .await
        .unwrap();

        let db = safety_core::db::Database::connect(&app_url, 2, safety_core::db::RuntimeRole::App)
            .await
            .unwrap();
        let access = AccessContext::new(owner, Uuid::new_v4());
        let other_access = AccessContext::new(other, Uuid::new_v4());

        // 1. Insert a user message for a turn and mark it as a running background job from an old boot.
        let turn_id = Uuid::new_v4().to_string();
        let thread = {
            let cx = DataContext::open(&db, &access).await.unwrap();
            let thread = store::ensure_main(cx.db()).await.unwrap();
            let tools = serde_json::json!({"selectedTools": [], "turnId": turn_id});
            store::insert_message(
                cx.db(),
                &store::NewMessage {
                    id: Uuid::new_v4(),
                    thread,
                    role: store::Role::User,
                    status: store::Status::Stored,
                    body: "Process annual statements",
                    origin: None,
                    tool_metadata: Some(&tools),
                    created_at: None,
                },
            )
            .await
            .unwrap();
            let bg = serde_json::json!({
                "id": turn_id,
                "title": "Process annual statements",
                "state": "running",
                "bootId": "old-boot-1",
                "startedAtUnix": chrono::Utc::now().timestamp() - 30,
                "steps": [{"id": "s1", "text": "Read statements", "status": "done"}],
            });
            store::record_running_job(cx.db(), thread, &turn_id, &bg)
                .await
                .unwrap();
            cx.commit().await.unwrap();
            thread
        };

        // 1b. Another account (even an instance admin) must not see or reconcile owner's running marker.
        {
            let cx = DataContext::open(&db, &other_access).await.unwrap();
            assert_eq!(
                store::reconcile_restarted_jobs(cx.db(), thread, "new-boot-2")
                    .await
                    .unwrap(),
                0
            );
            // Unfiltered SELECT proves PostgreSQL FORCE RLS blocks foreign job markers directly.
            let leaked_keys: Vec<String> = cx
                .db()
                .query(
                    "SELECT key FROM app.preferences WHERE key = $1",
                    &[&format!("chat.active_job:{thread}:{turn_id}")],
                )
                .await
                .unwrap()
                .into_iter()
                .map(|r| r.get(0))
                .collect();
            assert!(
                leaked_keys.is_empty(),
                "RLS must hide owner's active job marker: {leaked_keys:?}"
            );
            cx.commit().await.unwrap();
        }

        // 2. Reconciling from a new boot settles the job card as "Stopped: Moss restarted".
        {
            let cx = DataContext::open(&db, &access).await.unwrap();
            let settled = store::reconcile_restarted_jobs(cx.db(), thread, "new-boot-2")
                .await
                .unwrap();
            assert_eq!(settled, 1);
            // Re-running reconciliation is a no-op.
            let second = store::reconcile_restarted_jobs(cx.db(), thread, "new-boot-2")
                .await
                .unwrap();
            assert_eq!(second, 0);
            let msgs = store::messages(cx.db(), thread).await.unwrap();
            let last = msgs.last().unwrap();
            let job: moss_shell_contract::ChatJob =
                serde_json::from_value(last.job.clone().expect("job card")).unwrap();
            assert_eq!(job.state, moss_shell_contract::JobState::Stopped);
            assert_eq!(job.status_text.as_deref(), Some("Stopped: Moss restarted"));
            assert_eq!(job.steps_done, 1);
            cx.commit().await.unwrap();
        }

        // 3. Queued message insert, cross-account RLS isolation, list, dismiss, and promote.
        let (q1, q2) = {
            let cx = DataContext::open(&db, &access).await.unwrap();
            let q1 = store::insert_queued_message(cx.db(), thread, "First queued")
                .await
                .unwrap();
            let q2 = store::insert_queued_message(cx.db(), thread, "Second queued")
                .await
                .unwrap();
            cx.commit().await.unwrap();
            (q1, q2)
        };

        // Another account (even an instance admin) cannot list, load, dismiss, promote, or read
        // owner's queued messages via unfiltered SQL under FORCE RLS.
        {
            let cx = DataContext::open(&db, &other_access).await.unwrap();
            assert!(store::list_queued_messages(cx.db(), thread)
                .await
                .unwrap()
                .is_empty());
            assert!(store::load_queued_message(cx.db(), q1)
                .await
                .unwrap()
                .is_none());
            assert!(!store::dismiss_queued_message(cx.db(), q1).await.unwrap());
            assert!(store::promote_queued_message(cx.db(), q1, "turn-hijack")
                .await
                .unwrap()
                .is_none());
            let leaked_queued: Vec<String> = cx
                .db()
                .query(
                    "SELECT key FROM app.preferences WHERE key IN ($1, $2)",
                    &[
                        &format!("chat.queued_msg:{q1}"),
                        &format!("chat.queued_msg:{q2}"),
                    ],
                )
                .await
                .unwrap()
                .into_iter()
                .map(|r| r.get(0))
                .collect();
            assert!(
                leaked_queued.is_empty(),
                "RLS must hide owner's queued messages: {leaked_queued:?}"
            );
            cx.commit().await.unwrap();
        }

        {
            let cx = DataContext::open(&db, &access).await.unwrap();
            let listed = store::list_queued_messages(cx.db(), thread).await.unwrap();
            assert_eq!(listed.len(), 2);
            // Queued messages must NOT appear in sent messages().
            let shown = store::messages(cx.db(), thread).await.unwrap();
            assert!(!shown
                .iter()
                .any(|m| m.body == "First queued" || m.body == "Second queued"));
            // Dismiss q2.
            assert!(store::dismiss_queued_message(cx.db(), q2).await.unwrap());
            let listed = store::list_queued_messages(cx.db(), thread).await.unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].0, q1);
            // Promote q1 -> now appears in messages() and disappears from queued list.
            let promoted = store::promote_queued_message(cx.db(), q1, "turn-q1")
                .await
                .unwrap();
            assert_eq!(promoted, Some((thread, "First queued".to_owned())));
            let listed = store::list_queued_messages(cx.db(), thread).await.unwrap();
            assert!(listed.is_empty());
            let shown = store::messages(cx.db(), thread).await.unwrap();
            assert!(shown.iter().any(|m| m.body == "First queued"));
            assert!(!shown.iter().any(|m| m.body == "Second queued"));
            cx.commit().await.unwrap();
        }

        let _ = root
            .execute(
                "DELETE FROM app.users WHERE id IN ($1, $2)",
                &[&owner, &other],
            )
            .await;
    }
}
