//! Chat through the Moss runner. The shell and Today screens still use sample data.
//!
//! The runner's socket and secret are owner-only files in its data folder, so only a program
//! running as the same OS user can open a chat.
//!
//! A turn runs on its own thread over one socket held for the whole turn, so an approval
//! answer reaches the connection that asked. The drawer polls the thread meanwhile.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::chat_approvals::{self, Book, Record};
#[cfg(test)]
use crate::chat_saved::Memory;
use crate::chat_saved::{ChatStore, Outcome, Replay, VoiceBegin};
use moss_shell_contract::stub::StubShellData;
use moss_shell_contract::{
    ApprovalKind, ApprovalState, ChatError, ChatJob, ChatThread, ChatThreadSummary, Decision,
    JobState, JobWarning, JobWarningKind, SendMessage, ShellData, ShellView, StepStatus,
};
use serde_json::{json, Value};

/// A turn with nothing pending and no word from the runner this long has stalled.
const IDLE_LIMIT: Duration = Duration::from_secs(300);
/// A pending approval expires this long after it is raised. The runner's own timer is one
/// minute longer, as a backstop.
const APPROVAL_TTL: Duration = Duration::from_secs(10 * 60);
const TICK: Duration = Duration::from_millis(250);
/// A turn running past this duration promotes into a background job card.
const JOB_PROMOTE_AFTER: Duration = Duration::from_secs(2 * 60);
/// A background job running past this duration displays a long-running warning banner.
const LONG_JOB_WARN_AFTER: Duration = Duration::from_secs(2 * 60 * 60);
/// Estimated token volume at which a background job displays a costly-job warning banner.
const COSTLY_JOB_WARN_TOKENS: u64 = 500_000;

#[derive(Clone, Copy)]
pub struct Limits {
    /// Optional hard turn cap (None by default: long jobs have no time limit, only warnings + Stop).
    pub turn: Option<Duration>,
    pub idle: Duration,
    pub approval_ttl: Duration,
    pub tick: Duration,
    pub job_promote_after: Duration,
    pub long_job_warn_after: Duration,
    pub costly_job_warn_tokens: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            turn: None,
            idle: IDLE_LIMIT,
            approval_ttl: APPROVAL_TTL,
            tick: TICK,
            job_promote_after: JOB_PROMOTE_AFTER,
            long_job_warn_after: LONG_JOB_WARN_AFTER,
            costly_job_warn_tokens: COSTLY_JOB_WARN_TOKENS,
        }
    }
}

impl Limits {
    /// Default limits with optional threshold overrides for live testing.
    pub fn from_env() -> Self {
        let mut limits = Self::default();
        if let Some(secs) = std::env::var("MOSS_CHAT_JOB_PROMOTE_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&n| n >= 1)
        {
            limits.job_promote_after = Duration::from_secs(secs);
        }
        if let Some(secs) = std::env::var("MOSS_CHAT_JOB_LONG_WARN_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&n| n >= 1)
        {
            limits.long_job_warn_after = Duration::from_secs(secs);
        }
        if let Some(tokens) = std::env::var("MOSS_CHAT_JOB_COST_WARN_TOKENS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&n| n >= 100)
        {
            limits.costly_job_warn_tokens = tokens;
        }
        limits
    }
}

/// How a turn begins. A voice request is claimed and saved on its reserved ids.
enum Begin<'a> {
    Drawer,
    /// A steering continuation: `context_prefix` is prepended only to the model prompt, never saved.
    DrawerSteer(String),
    /// A previously queued pending message `(thread, message_id)` promoted to a real turn.
    Queued(uuid::Uuid, uuid::Uuid),
    Voice(&'a moss_chat_store::voice::Request, uuid::Uuid),
}

/// How a start went. The drawer only ever sees `Started`.
#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    Started,
    /// A turn is running, or Main is not the conversation shown.
    Deferred,
    /// A voice request that was no longer waiting.
    Unclaimed,
}

struct OpenTurn {
    /// The turn id for this open turn.
    turn_id: String,
    /// The saved conversation this turn belongs to.
    thread: uuid::Uuid,
    /// The held socket's write half. Answers to the runner go through it.
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    /// Shuts down the runner socket when the person stops the turn mid-flight.
    shutdown: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Set when the person explicitly stops the running turn.
    cancelled: Arc<AtomicBool>,
    /// Set when the turn is stopped specifically to steer it with a new instruction.
    steered: Arc<AtomicBool>,
    /// Live steps and streamed text accumulated while this turn runs.
    live: crate::chat_steps::LiveTurn,
    started_at: Instant,
    started_at_unix: i64,
    title: String,
    promoted: bool,
    in_flight_tools: usize,
    usage_input: u64,
    usage_output: u64,
    streamed_chars: usize,
    long_warn_next: Duration,
    costly_warn_next_tokens: u64,
    approval_notified: bool,
}

impl OpenTurn {
    fn new(turn_id: String, title: String, limits: Limits) -> Self {
        Self {
            turn_id,
            thread: uuid::Uuid::nil(),
            writer: Arc::new(Mutex::new(Box::new(std::io::sink()))),
            shutdown: None,
            cancelled: Arc::new(AtomicBool::new(false)),
            steered: Arc::new(AtomicBool::new(false)),
            live: crate::chat_steps::LiveTurn::default(),
            started_at: Instant::now(),
            started_at_unix: chrono::Utc::now().timestamp(),
            title,
            promoted: false,
            in_flight_tools: 0,
            usage_input: 0,
            usage_output: 0,
            streamed_chars: 0,
            long_warn_next: limits.long_job_warn_after,
            costly_warn_next_tokens: limits.costly_job_warn_tokens,
            approval_notified: false,
        }
    }

    fn estimated_tokens(&self) -> u64 {
        let reported = self.usage_input.saturating_add(self.usage_output);
        let fallback = (self.streamed_chars / 4) as u64;
        reported.max(fallback)
    }

    fn active_warning(&self, now: Instant) -> Option<JobWarning> {
        let elapsed = now.saturating_duration_since(self.started_at);
        if elapsed >= self.long_warn_next {
            return Some(JobWarning {
                kind: JobWarningKind::Long,
                message: format_long_warning(elapsed),
            });
        }
        let tokens = self.estimated_tokens();
        if tokens >= self.costly_warn_next_tokens {
            return Some(JobWarning {
                kind: JobWarningKind::Costly,
                message: format_cost_warning(tokens),
            });
        }
        None
    }

    fn job_snapshot(&mut self, now: Instant) -> Option<ChatJob> {
        if !self.promoted {
            return None;
        }
        let snap = self.live.snapshot();
        let steps_done = snap
            .steps
            .iter()
            .filter(|s| s.status == StepStatus::Done)
            .count();
        let current_step = snap
            .steps
            .iter()
            .rev()
            .find(|s| s.status == StepStatus::Now)
            .map(|s| s.text.clone());
        let elapsed_secs = now.saturating_duration_since(self.started_at).as_secs();
        let warning = self.active_warning(now);
        Some(ChatJob {
            id: self.turn_id.clone(),
            title: self.title.clone(),
            state: JobState::Running,
            status_text: None,
            elapsed_secs,
            steps_done,
            current_step,
            summary: None,
            warning,
            steps: snap.steps,
        })
    }
}

fn derive_job_title(question: &str) -> String {
    let cleaned = safety_core::redact::redact_text(question);
    let single: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.is_empty() {
        return "Background job".into();
    }
    let first_sentence = single
        .split(['\n', '.', '?', '!'])
        .next()
        .unwrap_or(&single)
        .trim();
    let base = if first_sentence.is_empty() {
        single.as_str()
    } else {
        first_sentence
    };
    const MAX_CHARS: usize = 72;
    if base.chars().count() <= MAX_CHARS {
        return base.to_owned();
    }
    let mut out = String::new();
    for word in base.split_whitespace() {
        let next = out.chars().count() + usize::from(!out.is_empty()) + word.chars().count();
        if next > MAX_CHARS.saturating_sub(1) {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_empty() {
        base.chars().take(MAX_CHARS).collect()
    } else {
        format!("{out}…")
    }
}

fn format_long_warning(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    if secs >= 3600 {
        let hours = secs / 3600;
        if hours == 1 {
            "Running for over 1 hour".into()
        } else {
            format!("Running for over {hours} hours")
        }
    } else if secs >= 60 {
        let mins = secs / 60;
        format!("Running for over {mins} min")
    } else {
        format!("Running for over {secs} s")
    }
}

fn format_cost_warning(tokens: u64) -> String {
    // Rough blended estimate (~$12 / 1M tokens) when tokens are large enough to show whole dollars.
    let approx_dollars = (tokens.saturating_mul(12)) / 1_000_000;
    if approx_dollars >= 1 {
        format!("Used about ${approx_dollars} of model time so far")
    } else {
        let k = (tokens / 1000).max(1);
        format!("Used about {k}k tokens of model time so far")
    }
}

/// Rough tokens one agent session may hold before the next turn hands off to a fresh one.
const SESSION_BUDGET_TOKENS: usize = 64_000;

#[derive(Default)]
struct State {
    turn: Option<OpenTurn>,
    /// The conversation the agent last answered in. The agent keeps one conversation per
    /// account, so a turn in any other conversation starts it fresh.
    agent_thread: Option<uuid::Uuid>,
    /// Rough tokens the live agent session has been fed and has produced, and the turns it has
    /// served. Counted as the old app counts them, one token per four characters.
    agent_tokens: usize,
    agent_turns: usize,
    book: Book,
    completed: Vec<moss_shell_contract::CompletedWrite>,
    /// Voice requests that found a turn running. They are offered again when it ends.
    waiting: std::collections::HashSet<uuid::Uuid>,
    wake: Option<Arc<dyn Fn(uuid::Uuid) + Send + Sync>>,
    /// True once stale jobs from an earlier server boot have been reconciled for this account.
    reconciled_boot: bool,
}

/// What one finished agent turn reported, beyond its reply text.
#[derive(Default)]
struct TurnReport {
    usage: Option<(Option<u64>, Option<u64>)>,
    model: Option<String>,
    tools: Vec<String>,
    started: Option<Instant>,
    /// Cached input and reasoning tokens, which only spend accounting reads.
    cached_tokens: Option<u64>,
    reasoning_tokens: Option<u64>,
    decision: Option<(uuid::Uuid, String)>,
}

/// Where a saved turn's activity row goes, and the runtime that writes it.
struct ActivitySink {
    writer: Arc<dyn moss_module_host::ai::EmbeddingActivity>,
    runtime: tokio::runtime::Handle,
}

struct Inner {
    activity: Option<ActivitySink>,
    spend: Option<(safety_core::db::Database, tokio::runtime::Handle)>,
    attachments: Option<(
        Arc<moss_chat_attachments::Store>,
        safety_core::access::AccessContext,
    )>,
    app_actions: Option<(
        crate::app_actions::AppActionCaller,
        safety_core::access::AccessContext,
        tokio::runtime::Handle,
    )>,
    provenance: crate::chat_provenance::Source,
    root: PathBuf,
    account: String,
    boot_id: String,
    tools: crate::chat_tools::Source,
    instructions: Option<crate::chat_instructions::Source>,
    limits: Limits,
    store: Arc<dyn ChatStore>,
    state: Mutex<State>,
    turn_done: Condvar,
}

pub struct RunnerShellData {
    sample: StubShellData,
    inner: Arc<Inner>,
}

impl RunnerShellData {
    #[cfg(test)]
    pub fn with_limits(
        root: PathBuf,
        account: String,
        tools: crate::chat_tools::Source,
        limits: Limits,
    ) -> Self {
        Self::with_store(root, account, tools, limits, Arc::new(Memory::default()))
    }

    /// Writes one activity row per saved agent turn. Needs a running runtime to write on.
    pub fn with_activity(
        mut self,
        writer: Arc<dyn moss_module_host::ai::EmbeddingActivity>,
    ) -> Self {
        if let (Ok(runtime), Some(inner)) = (
            tokio::runtime::Handle::try_current(),
            Arc::get_mut(&mut self.inner),
        ) {
            inner.activity = Some(ActivitySink { writer, runtime });
        }
        self
    }

    /// Charges each finished turn's tokens against the route that answered it.
    pub fn with_spend(mut self, database: safety_core::db::Database) -> Self {
        if let (Ok(runtime), Some(inner)) = (
            tokio::runtime::Handle::try_current(),
            Arc::get_mut(&mut self.inner),
        ) {
            inner.spend = Some((database, runtime));
        }
        self
    }

    pub fn with_attachments(
        mut self,
        store: Option<Arc<moss_chat_attachments::Store>>,
        access: safety_core::access::AccessContext,
    ) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.attachments = store.map(|s| (s, access));
        }
        self
    }

    /// Builds standing instructions for each agent session from the person's own profile and
    /// enabled modules.
    pub fn with_instructions(mut self, source: crate::chat_instructions::Source) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.instructions = Some(source);
        }
        self
    }

    /// The tools a chat turn would offer right now.
    pub fn offered_tools(&self) -> Result<Vec<moss_agents::gateway::ToolDef>, String> {
        self.inner.tools.list()
    }

    pub fn with_provenance(mut self, provenance: crate::chat_provenance::Source) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.provenance = provenance;
        }
        self
    }

    pub fn with_app_actions(
        mut self,
        caller: crate::app_actions::AppActionCaller,
        access: safety_core::access::AccessContext,
    ) -> Self {
        if let (Ok(runtime), Some(inner)) = (
            tokio::runtime::Handle::try_current(),
            Arc::get_mut(&mut self.inner),
        ) {
            inner.app_actions = Some((caller, access, runtime));
        }
        self
    }

    /// Saves and reads the conversation through `store`.
    pub fn with_store(
        root: PathBuf,
        account: String,
        tools: crate::chat_tools::Source,
        limits: Limits,
        store: Arc<dyn ChatStore>,
    ) -> Self {
        Self {
            sample: StubShellData::default(),
            inner: Arc::new(Inner {
                activity: None,
                spend: None,
                attachments: None,
                app_actions: None,
                provenance: crate::chat_provenance::MemoryProvenance::clean(),
                root,
                account,
                boot_id: uuid::Uuid::new_v4().to_string(),
                tools,
                instructions: None,
                limits,
                store,
                state: Mutex::new(State::default()),
                turn_done: Condvar::new(),
            }),
        }
    }
}

fn send_line(writer: &Mutex<Box<dyn Write + Send>>, v: &Value) -> Result<(), String> {
    let mut line = serde_json::to_vec(v).map_err(|e| e.to_string())?;
    line.push(b'\n');
    let mut w = writer.lock().map_err(|_| "socket lock")?;
    w.write_all(&line)
        .and_then(|_| w.flush())
        .map_err(|e| e.to_string())
}

impl Inner {
    fn thread(&self) -> ChatThread {
        // Snapshot in-memory turn state BEFORE reading the database. `finish_turn` commits the
        // saved reply to Postgres before setting `st.turn = None`, so reading state first ensures
        // a poll that observes `running == false` is guaranteed to see the committed reply, while
        // `last_assistant_turn_id` prevents showing live progress beside an already-committed reply.
        let now = Instant::now();
        let (turn_snapshot, has_pending, approvals, completed, needs_reconcile) = {
            let mut st = self.state.lock().expect("chat lock");
            let snap = st.turn.as_mut().map(|open| {
                (
                    open.turn_id.clone(),
                    open.live.snapshot(),
                    open.job_snapshot(now),
                )
            });
            let needs_reconcile = snap.is_none() && !st.reconciled_boot;
            (
                snap,
                st.book.has_pending(),
                st.book.views(&self.account),
                st.completed.clone(),
                needs_reconcile,
            )
        };
        if needs_reconcile {
            match self.store.reconcile_restarted_jobs(&self.boot_id) {
                Ok(_) => {
                    self.state.lock().expect("chat lock").reconciled_boot = true;
                }
                Err(e) => {
                    eprintln!("moss-server: could not settle restarted background jobs: {e}");
                }
            }
        }
        let (messages, last_assistant_turn_id, queued, unavailable) = match self.store.view() {
            Ok(view) => (
                view.messages,
                view.last_assistant_turn_id,
                view.queued,
                false,
            ),
            Err(e) => {
                eprintln!("moss-server: chat history unavailable: {e}");
                (Vec::new(), None, Vec::new(), true)
            }
        };
        let (live, active_job) = match turn_snapshot {
            Some((turn_id, snap, job))
                if last_assistant_turn_id.as_deref() != Some(turn_id.as_str()) =>
            {
                (Some(snap), job)
            }
            _ => (None, None),
        };
        let running = live.is_some();
        ChatThread {
            status: if unavailable {
                "Chat history is unavailable".into()
            } else if running && has_pending {
                "Waiting for your approval".into()
            } else if active_job.is_some() {
                "Running job".into()
            } else if running {
                "Working".into()
            } else {
                "Connected".into()
            },
            model_label: "Your agent".into(),
            messages,
            running,
            approvals,
            completed,
            live,
            active_job,
            queued,
        }
    }

    /// Acknowledges an active long-run or costly-job warning so the job continues until the next
    /// warning checkpoint.
    fn keep_going_job(&self, actor: &str) -> Result<ChatThread, ChatError> {
        if actor != self.account {
            return Err(ChatError::NotFound);
        }
        {
            let mut st = self.state.lock().expect("chat lock");
            let now = Instant::now();
            if let Some(open) = st.turn.as_mut() {
                let elapsed = now.saturating_duration_since(open.started_at);
                if elapsed >= open.long_warn_next {
                    open.long_warn_next = elapsed + self.limits.long_job_warn_after;
                }
                let tokens = open.estimated_tokens();
                if tokens >= open.costly_warn_next_tokens {
                    open.costly_warn_next_tokens =
                        tokens.saturating_add(self.limits.costly_job_warn_tokens);
                }
            }
        }
        Ok(self.thread())
    }

    /// Answers every record whose time ran out. The runner is told no at that moment.
    fn expire(&self, now: Instant) {
        let mut st = self.state.lock().expect("chat lock");
        let refused = st.book.expire(now);
        if let Some(turn) = &st.turn {
            for id in refused {
                let _ = send_line(&turn.writer, &json!({"op":"answer","id":id,"allow":false}));
            }
        }
    }

    fn decide(&self, actor: &str, id: &str, decision: Decision) -> Result<ChatThread, ChatError> {
        self.expire(Instant::now());
        let mut rejected = None;
        {
            let mut st = self.state.lock().expect("chat lock");
            let writer = st.turn.as_ref().ok_or(ChatError::Closed)?.writer.clone();
            let action = st.book.action_of(actor, id);
            let (runner_id, allow) = st.book.decide(actor, id, decision)?;
            if let (false, Some(action)) = (allow, action) {
                rejected = Some(action);
            }
            send_line(
                &writer,
                &json!({"op":"answer","id":runner_id,"allow":allow}),
            )
            .map_err(|_| ChatError::Closed)?;
        }
        if let Some((module, tool)) = rejected {
            self.tools
                .record_switched(&module, &tool, "rejected", "denied");
        }
        Ok(self.thread())
    }

    fn decide_for_turn(&self, actor: &str, id: &str) -> Result<ChatThread, ChatError> {
        self.expire(Instant::now());
        {
            let mut st = self.state.lock().expect("chat lock");
            let writer = st.turn.as_ref().ok_or(ChatError::Closed)?.writer.clone();
            let runner_id = st.book.decide_for_turn(actor, id)?;
            send_line(&writer, &json!({"op":"answer","id":runner_id,"allow":true}))
                .map_err(|_| ChatError::Closed)?;
        }
        Ok(self.thread())
    }

    fn decide_batch(
        &self,
        actor: &str,
        approved_ids: &[String],
        declined_ids: &[String],
    ) -> Result<ChatThread, ChatError> {
        let now = Instant::now();
        self.expire(now);
        let declined: Vec<(String, String)>;
        {
            let mut st = self.state.lock().expect("chat lock");
            let writer = st.turn.as_ref().ok_or(ChatError::Closed)?.writer.clone();
            declined = declined_ids
                .iter()
                .filter_map(|id| st.book.action_of(actor, id))
                .collect();
            let answers = st.book.decide_batch(actor, approved_ids, declined_ids)?;
            for (runner_id, allow) in answers {
                send_line(
                    &writer,
                    &json!({"op":"answer","id":runner_id,"allow":allow}),
                )
                .map_err(|_| ChatError::Closed)?;
            }
        }
        for (module, tool) in declined {
            self.tools
                .record_switched(&module, &tool, "rejected", "denied");
        }
        Ok(self.thread())
    }

    /// Stops the active turn for `actor`, refuses and clears every pending approval card for it,
    /// closes the runner socket so the agent stops, and returns the settled thread.
    fn stop_turn(&self, actor: &str) -> Result<ChatThread, ChatError> {
        if actor != self.account {
            return Err(ChatError::NotFound);
        }
        let target_turn = {
            let mut st = self.state.lock().expect("chat lock");
            let Some(open) = st.turn.as_mut() else {
                return Ok(self.thread());
            };
            let turn_id = open.turn_id.clone();
            open.cancelled.store(true, Ordering::SeqCst);
            let writer = open.writer.clone();
            let shutdown = open.shutdown.clone();
            let pending_ids = st.book.cancel_turn(actor, &turn_id);
            Some((turn_id, writer, shutdown, pending_ids))
        };
        if let Some((turn_id, writer, shutdown, pending_ids)) = target_turn {
            for id in pending_ids {
                let _ = send_line(&writer, &json!({"op":"answer","id":id,"allow":false}));
            }
            if let Some(shutdown) = shutdown {
                shutdown();
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut st = self.state.lock().expect("chat lock");
            while st.turn.as_ref().is_some_and(|open| open.turn_id == turn_id) {
                let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                let (next, wait) = self.turn_done.wait_timeout(st, rem).expect("chat lock");
                st = next;
                if wait.timed_out() {
                    break;
                }
            }
        }
        // Pressing Stop stops everything in flight and drops pending queued follow-ups so no
        // follow-up starts unexpectedly after the user explicitly asked Moss to stop.
        if let Ok(queued) = self.store.list_queued_messages() {
            for item in queued {
                if let Ok(id) = uuid::Uuid::parse_str(&item.id) {
                    let _ = self.store.dismiss_queued_message(id);
                }
            }
        }
        Ok(self.thread())
    }

    /// True when the runner's secret is readable and its address accepts a connection.
    fn runner_ready(&self) -> bool {
        std::fs::read_to_string(self.root.join("runner.secret")).is_ok()
            && moss_agents::ipc::runner_address(&self.root)
                .is_some_and(|address| moss_agents::ipc::StdStream::connect(&address).is_ok())
    }

    fn run_turn(
        &self,
        message: &SendMessage,
        turn_id: &str,
        report: &mut TurnReport,
    ) -> Result<String, String> {
        report.decision = crate::runner_config::turn_decision(&self.root, &self.account);
        let secret = std::fs::read_to_string(self.root.join("runner.secret"))
            .map_err(|e| format!("cannot read the runner secret: {e}"))?;
        let address =
            moss_agents::ipc::runner_address(&self.root).ok_or("the runner is not running")?;
        let stream = moss_agents::ipc::StdStream::connect(&address)
            .map_err(|e| format!("the runner is not running: {e}"))?;
        let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(
            stream.try_clone().map_err(|e| e.to_string())?,
        )));
        let stopper = stream.try_clone().map_err(|e| e.to_string())?;
        let shutdown: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = stopper.shutdown();
        });
        let (cancelled, turn_thread) = {
            let mut st = self.state.lock().expect("chat lock");
            let open = st.turn.as_mut().ok_or("the turn is not open")?;
            open.writer = writer.clone();
            open.shutdown = Some(shutdown);
            (open.cancelled.clone(), open.thread)
        };
        if cancelled.load(Ordering::SeqCst) {
            let _ = stream.shutdown();
            return Err("Stopped.".to_string());
        }
        send_line(&writer, &json!({"op": "hello", "secret": secret.trim()}))?;
        let mut tools = self.tools.list()?;
        let outside = self
            .store
            .view()?
            .messages
            .iter()
            .any(|m| !m.attachments.is_empty());
        if outside {
            self.provenance.mark_outside(
                turn_thread,
                crate::chat_provenance::OutsideSource::Attachment,
            );
            moss_chat_attachments::require_write_approval(&mut tools);
        }
        let namer = crate::chat_steps::StepNamer::from_tools(&tools);
        let mut turn = ToolTurn::new(tools.clone(), turn_id.to_owned())?;
        let instructions = self
            .instructions
            .as_ref()
            .and_then(|source| source.build(&tools));
        send_line(
            &writer,
            &json!({"op": "chat", "account": self.account, "text": message.text, "tools": tools, "turn_id": turn.id, "fresh_conversation": message.fresh_conversation, "instructions": instructions}),
        )?;

        let (lines, events) = std::sync::mpsc::channel::<Result<Value, String>>();
        let reader = stream.try_clone().map_err(|e| e.to_string())?;
        std::thread::spawn(move || {
            for line in BufReader::new(reader).lines() {
                match line {
                    Ok(line) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&line) {
                            if lines.send(Ok(v)).is_err() {
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        let _ = lines.send(Err(format!("lost the runner: {e}")));
                        return;
                    }
                }
            }
            let _ = lines.send(Err("the runner closed the chat".into()));
        });

        let started = Instant::now();
        let mut last_heard = started;
        let outcome = loop {
            if cancelled.load(Ordering::SeqCst) {
                break Err("Stopped.".to_string());
            }
            self.expire(Instant::now());
            if let Some(limit) = self.limits.turn {
                if started.elapsed() >= limit {
                    break Err("this turn ran longer than the 15 minute limit".to_string());
                }
            }
            // Promote a turn past the background-job threshold so it shows a job card, survives
            // drawer close, and persists a restart-recovery marker.
            let newly_promoted = {
                let mut st = self.state.lock().expect("chat lock");
                let has_pending = st.book.has_pending();
                if let Some(open) = st.turn.as_mut() {
                    if !open.promoted && started.elapsed() >= self.limits.job_promote_after {
                        open.promoted = true;
                        let notify_approval = if has_pending && !open.approval_notified {
                            open.approval_notified = true;
                            true
                        } else {
                            false
                        };
                        Some((
                            open.thread,
                            open.title.clone(),
                            open.started_at_unix,
                            open.live.snapshot().steps,
                            notify_approval,
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some((thread, title, started_at_unix, steps, notify_approval)) = newly_promoted {
                if let Err(e) = self.store.record_running_job(
                    thread,
                    turn_id,
                    &self.boot_id,
                    &title,
                    started_at_unix,
                    &steps,
                ) {
                    eprintln!("moss-server: could not record running job marker: {e}");
                }
                if notify_approval {
                    self.store
                        .notify_job_event(thread, turn_id, "approval_needed");
                }
            }
            let (waiting, tools_active) = {
                let st = self.state.lock().expect("chat lock");
                (
                    st.book.has_pending(),
                    st.turn
                        .as_ref()
                        .is_some_and(|open| open.in_flight_tools > 0),
                )
            };
            // Time spent waiting on the person or a running tool is not the runner going quiet.
            // A relayed model call is also not silence; the relay has its own time limit.
            let quiet_expected =
                waiting || tools_active || crate::runner_relay::call_in_flight(&self.account);
            if quiet_expected {
                last_heard = Instant::now();
            }
            if !quiet_expected && last_heard.elapsed() >= self.limits.idle {
                break Err("the runner stopped answering".to_string());
            }
            let m = match events.recv_timeout(self.limits.tick) {
                Ok(Ok(m)) => m,
                Ok(Err(e)) => {
                    if cancelled.load(Ordering::SeqCst) {
                        break Err("Stopped.".to_string());
                    }
                    break Err(e);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => {
                    if cancelled.load(Ordering::SeqCst) {
                        break Err("Stopped.".to_string());
                    }
                    break Err("the runner closed the chat".into());
                }
            };
            last_heard = Instant::now();
            if cancelled.load(Ordering::SeqCst) {
                break Err("Stopped.".to_string());
            }
            match m["event"].as_str() {
                Some("tool_started") => {
                    let id = m["id"].as_str().unwrap_or_default();
                    let name = m["name"].as_str().unwrap_or_default();
                    if let Some(open) = self.state.lock().expect("chat lock").turn.as_mut() {
                        open.in_flight_tools = open.in_flight_tools.saturating_add(1);
                        open.live.start_tool(id, name, &namer);
                    }
                    if let Some(name) = m["name"].as_str() {
                        if moss_agents::policy::family(name) == moss_agents::policy::Family::Web {
                            self.provenance.mark_outside(
                                turn_thread,
                                crate::chat_provenance::OutsideSource::Web,
                            );
                        }
                    }
                }
                Some("tool_finished") => {
                    let id = m["id"].as_str().unwrap_or_default();
                    let ok = m["ok"].as_bool().unwrap_or(true);
                    let persist_steps = {
                        let mut st = self.state.lock().expect("chat lock");
                        if let Some(open) = st.turn.as_mut() {
                            open.in_flight_tools = open.in_flight_tools.saturating_sub(1);
                            open.live.finish_tool(id, ok);
                            open.promoted.then(|| {
                                (
                                    open.thread,
                                    open.title.clone(),
                                    open.started_at_unix,
                                    open.live.snapshot().steps,
                                )
                            })
                        } else {
                            None
                        }
                    };
                    if let Some((thread, title, started_at_unix, steps)) = persist_steps {
                        let _ = self.store.record_running_job(
                            thread,
                            turn_id,
                            &self.boot_id,
                            &title,
                            started_at_unix,
                            &steps,
                        );
                    }
                }
                Some("usage") => {
                    if let Some(open) = self.state.lock().expect("chat lock").turn.as_mut() {
                        if let Some(n) = m["inputTokens"].as_u64() {
                            open.usage_input = open.usage_input.saturating_add(n);
                        }
                        if let Some(n) = m["outputTokens"].as_u64() {
                            open.usage_output = open.usage_output.saturating_add(n);
                        }
                    }
                }
                Some("text") => {
                    let delta = m["delta"].as_str().unwrap_or_default();
                    if !delta.is_empty() {
                        if let Some(open) = self.state.lock().expect("chat lock").turn.as_mut() {
                            open.streamed_chars = open.streamed_chars.saturating_add(delta.len());
                            open.live.push_text(delta);
                        }
                    }
                }
                Some("tool_resolve") => {
                    let resolve_id = m["resolve_id"].as_str().unwrap_or_default();
                    let name = m["name"].as_str().unwrap_or_default();
                    let resolved = crate::chat_provenance::resolve_turn_call(
                        crate::chat_provenance::TurnScope {
                            defs: &turn.defs,
                            provenance: &*self.provenance,
                            thread: turn_thread,
                            app_caller: self.app_actions.as_ref().map(|(c, _, _)| c),
                            actor: self.app_actions.as_ref().map(|(_, a, _)| a),
                            runtime: self.app_actions.as_ref().map(|(_, _, r)| r),
                        },
                        name,
                        &m["arguments"],
                        &|wire, key| switch_is_on(&*self.tools, &turn, wire, key),
                    )
                    .map(|call| with_ask_before(&*self.tools, call));
                    if let Err(e) = send_line(
                        &writer,
                        &json!({"op": "tool_resolved", "resolve_id": resolve_id, "resolved": resolved}),
                    ) {
                        break Err(e);
                    }
                }
                Some("tool_call") => {
                    let wire_name = m["name"].as_str().unwrap_or_default();
                    let matched_app_entry = if wire_name == crate::app_actions::CALL_ACTION_WIRE {
                        self.app_actions.as_ref().and_then(|(caller, _, _)| {
                            let parsed =
                                crate::app_actions::parse_call_input(&m["arguments"]).ok()?;
                            let guard = caller.catalog.read().unwrap_or_else(|e| e.into_inner());
                            guard
                                .match_request(&parsed.method, &parsed.path)
                                .map(|(e, _)| e.clone())
                        })
                    } else {
                        None
                    };
                    let resolved = crate::chat_provenance::resolve_turn_call(
                        crate::chat_provenance::TurnScope {
                            defs: &turn.defs,
                            provenance: &*self.provenance,
                            thread: turn_thread,
                            app_caller: self.app_actions.as_ref().map(|(c, _, _)| c),
                            actor: self.app_actions.as_ref().map(|(_, a, _)| a),
                            runtime: self.app_actions.as_ref().map(|(_, _, r)| r),
                        },
                        wire_name,
                        &m["arguments"],
                        &|wire, key| switch_is_on(&*self.tools, &turn, wire, key),
                    )
                    .map(|call| with_ask_before(&*self.tools, call));
                    let routed = resolved.as_ref().and_then(|r| {
                        r.refusal
                            .is_none()
                            .then(|| moss_agents::approvals::route(&r.tool_facts, &r.call_facts))
                    });
                    let server_requires_approval = matches!(
                        routed,
                        Some(
                            moss_agents::approvals::Route::Confirm
                                | moss_agents::approvals::Route::YoloConfirm
                        )
                    );
                    let lift = lift_for(
                        turn.offered.get(wire_name).map(String::as_str),
                        resolved.as_ref(),
                        routed,
                    );
                    let (ok, text) = match turn.dispatch_checked(
                        &m,
                        &*self.tools,
                        server_requires_approval,
                        lift,
                        |module, tool, parameters| {
                            self.state.lock().expect("chat lock").book.consume(
                                &self.account,
                                turn_id,
                                module,
                                tool,
                                parameters,
                            )
                        },
                    ) {
                        Ok(text) => {
                            if let Some(module) = turn.offered.get(wire_name) {
                                if let Some(source) =
                                    crate::chat_provenance::tool_admits_outside_content(
                                        module,
                                        wire_name,
                                        matched_app_entry.as_ref(),
                                    )
                                {
                                    self.provenance.mark_outside(turn_thread, source);
                                }
                            }
                            if let Some(ref entry) = matched_app_entry {
                                if let Some(done) = crate::chat_provenance::receipt_for_app_write(
                                    m["call_id"].as_str().unwrap_or_default(),
                                    entry,
                                    &m["arguments"],
                                    &text,
                                    matches!(
                                        routed,
                                        Some(
                                            moss_agents::approvals::Route::AutoRun
                                                | moss_agents::approvals::Route::YoloRun
                                        )
                                    ),
                                ) {
                                    let mut st = self.state.lock().expect("chat lock");
                                    st.completed.push(done);
                                    if st.completed.len() > 200 {
                                        st.completed.remove(0);
                                    }
                                }
                            } else if turn.plain_writes.contains(wire_name) || lift != Lift::None {
                                let call_id = m["call_id"].as_str().unwrap_or_default();
                                let done = if lift == Lift::AskOff {
                                    let description = turn
                                        .defs
                                        .iter()
                                        .find(|d| d.name == wire_name)
                                        .map_or(wire_name, |d| d.description.as_str());
                                    crate::chat_completed::unasked(call_id, &text, description)
                                } else {
                                    crate::chat_completed::from_reply(call_id, &text)
                                };
                                if let Some(done) = done {
                                    let mut st = self.state.lock().expect("chat lock");
                                    st.completed.push(done);
                                    if st.completed.len() > 200 {
                                        st.completed.remove(0);
                                    }
                                }
                            }
                            self.save_mute_result(wire_name, &text);
                            (true, text)
                        }
                        Err(e) => (false, e),
                    };
                    if let Err(e) = send_line(
                        &writer,
                        &json!({"op":"tool_result", "call_id":m["call_id"], "ok":ok, "text":text}),
                    ) {
                        break Err(e);
                    }
                }
                Some("approval") => {
                    if let Err(error) = self.raise_approval(&m, &turn, turn_thread) {
                        if let Err(e) = send_line(
                            &writer,
                            &json!({"op": "answer", "id": m["id"], "allow": false,"error":error}),
                        ) {
                            break Err(e);
                        }
                    }
                }
                Some("done") => {
                    let u = &m["usage"];
                    if u.is_object() {
                        report.usage =
                            Some((u["inputTokens"].as_u64(), u["outputTokens"].as_u64()));
                        report.cached_tokens = u["cachedInputTokens"].as_u64();
                        report.reasoning_tokens = u["reasoningTokens"].as_u64();
                    }
                    report.model = m["model"].as_str().map(str::to_owned);
                    report.tools = m["tools_used"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    break Ok(m["text"].as_str().unwrap_or_default().to_string());
                }
                Some("error") => {
                    break Err(m["message"]
                        .as_str()
                        .unwrap_or("the runner failed")
                        .to_string());
                }
                _ => {}
            }
        };
        // Closing the socket tells the runner to end its side of the turn.
        let _ = stream.shutdown();
        outcome
    }

    /// Store only a card built by the host for a tool offered in this open turn, or a fixed
    /// agent permission disclosure. Preparation failure is returned to the model as a tool error.
    fn raise_approval(
        &self,
        m: &Value,
        turn: &ToolTurn,
        turn_thread: uuid::Uuid,
    ) -> Result<(), moss_agents::gateway::PreparationError> {
        let failure = |message: &str| moss_agents::gateway::PreparationError {
            code: "approval_preparation_failed".into(),
            message: message.into(),
        };
        let Some(runner_id) = m["id"].as_u64() else {
            return Err(failure("Approval request is not available for this turn"));
        };
        let tool = m["card"]["tool"].as_str().unwrap_or("unknown");
        let parameters = &m["card"]["input"];
        // A delete the agent reported for its own files, where nothing but the report asked.
        // The person's delete switch answers that one.
        if m["card"]["source"] == "agent"
            && m["card"]["delete_only"] == true
            && !self.tools.ask_before().delete
        {
            if let Some(open) = self.state.lock().expect("chat lock").turn.as_ref() {
                let _ = send_line(
                    &open.writer,
                    &json!({"op":"answer","id":runner_id,"allow":true}),
                );
            }
            return Ok(());
        }
        let tainted = self.provenance.is_tainted(turn_thread);
        let once = m["card"]["source"] == "agent" && m["card"]["unknown"].is_object();
        let (kind, title, target, fields, content, danger, batch, action) =
            match m["card"]["source"].as_str() {
                Some("agent") if once => {
                    let (title, fields) = chat_approvals::unknown_tool_card(
                        tool,
                        m["card"]["title"].as_str().unwrap_or(""),
                        parameters,
                        &m["card"]["unknown"],
                    );
                    (
                        ApprovalKind::Permission,
                        title,
                        String::new(),
                        fields,
                        None,
                        false,
                        false,
                        None,
                    )
                }
                Some("agent") => (
                    ApprovalKind::Permission,
                    chat_approvals::PERMISSION_TITLE.into(),
                    "Your agent is asking to use a tool.".into(),
                    chat_approvals::permission_fields(tool, parameters),
                    None,
                    false,
                    false,
                    None,
                ),
                Some("moss") => {
                    let Some(module) = turn.offered.get(tool) else {
                        return Err(failure("Approval request is not available for this turn"));
                    };
                    let name = tool.replace('_', ".");
                    let card = self
                        .tools
                        .card_with_taint(module, &name, parameters, tainted)?;
                    let action = chat_approvals::Action {
                        module: module.clone(),
                        tool: name,
                        parameters: parameters.clone(),
                        version: card.version,
                    };
                    (
                        ApprovalKind::Action,
                        card.title,
                        card.target,
                        card.fields
                            .into_iter()
                            .map(|f| moss_shell_contract::CardField {
                                label: f.label,
                                value: f.value,
                            })
                            .collect(),
                        card.content,
                        card.danger,
                        card.batch,
                        Some(action),
                    )
                }
                _ => return Err(failure("Unknown approval request")),
            };
        let notify_approval = {
            let mut st = self.state.lock().expect("chat lock");
            let record = Record {
                id: uuid::Uuid::new_v4(),
                actor: self.account.clone(),
                turn: turn.id.clone(),
                kind,
                runner_id,
                title,
                target,
                fields,
                content,
                danger,
                batch,
                action,
                expires: Instant::now() + self.limits.approval_ttl,
                state: ApprovalState::Pending,
                tainted,
                once,
            };
            let covered = st.book.add_or_cover(record);
            if covered {
                if let Some(open) = st.turn.as_ref() {
                    let _ = send_line(
                        &open.writer,
                        &json!({"op":"answer","id":runner_id,"allow":true}),
                    );
                }
                return Ok(());
            }
            match st.turn.as_mut() {
                Some(open) if open.promoted && !open.approval_notified => {
                    open.approval_notified = true;
                    true
                }
                _ => false,
            }
        };
        if notify_approval {
            self.store
                .notify_job_event(turn_thread, &turn.id, "approval_needed");
        }
        Ok(())
    }

    fn record_spend(&self, turn_id: &str, report: &TurnReport) {
        let (Some((database, runtime)), Some((input, output)), Some((decision, kind)), Ok(actor)) = (
            &self.spend,
            report.usage,
            &report.decision,
            uuid::Uuid::parse_str(&self.account),
        ) else {
            return;
        };
        let count = |n: Option<u64>| n.map(|n| u32::try_from(n).unwrap_or(u32::MAX));
        let usage = moss_platform_routing::Usage {
            input_tokens: count(input),
            output_tokens: count(output),
            cached_input_tokens: count(report.cached_tokens),
            reasoning_tokens: count(report.reasoning_tokens),
        };
        let store = crate::module_ai::AiStore::new(database.clone(), None);
        let actor =
            moss_platform_contracts::Actor::from_authenticated_session(actor, uuid::Uuid::new_v4());
        runtime.block_on(store.record_turn_spend(actor, turn_id, *decision, kind, usage));
    }

    /// One answer row for a saved turn: model, counts, tool count and an owner-only detail of
    /// the person's question and the tool names used. The reply text never goes in.
    fn record_activity(&self, turn_id: &str, quote: &str, report: &TurnReport) {
        let (Some(sink), Ok(actor)) = (&self.activity, uuid::Uuid::parse_str(&self.account)) else {
            return;
        };
        let counts = moss_platform_routing::Usage {
            input_tokens: report
                .usage
                .and_then(|u| u.0)
                .and_then(|n| u32::try_from(n).ok()),
            output_tokens: report
                .usage
                .and_then(|u| u.1)
                .and_then(|n| u32::try_from(n).ok()),
            ..Default::default()
        };
        let (input_tokens, output_tokens) = moss_module_host::ai::usage_columns(Some(counts));
        let duration = report.started.map(|t| t.elapsed());
        let model = report.model.clone().unwrap_or_else(|| "agent".into());
        let mut steps: Vec<Value> = report
            .tools
            .iter()
            .take(19)
            .map(|t| json!({"title": t, "result": "Used."}))
            .collect();
        steps.push(json!({"title": "Answer", "result": format!("Answered. \u{b7} {model}")}));
        let call = moss_module_host::ai::EmbeddingCall {
            actor,
            model,
            action: "chat",
            outcome: "ok",
            result: "completed".into(),
            kind: "chat",
            action_code: Some("chat.answer"),
            duration_ms: duration.and_then(|d| i32::try_from(d.as_millis()).ok()),
            input_tokens,
            output_tokens,
            turn_id: Some(turn_id.to_owned()),
            tools: i32::try_from(report.tools.len()).ok(),
            detail: Some(moss_module_host::ai::ActivityDetail {
                quote: Some(quote.to_owned()),
                steps: Value::Array(steps),
            }),
            ..Default::default()
        };
        sink.runtime.block_on(sink.writer.record(call));
    }

    /// Keeps a mute request's result in the conversation, so the pill or the choices show and
    /// survive a reload. Only a whole, well-formed result is kept. Old code: `durableResult`.
    fn save_mute_result(&self, tool: &str, reply: &str) {
        if tool != crate::chat_mute::WIRE_NAME {
            return;
        }
        let Some(result) = serde_json::from_str::<Value>(reply)
            .ok()
            .as_ref()
            .and_then(moss_shell_contract::MuteResult::read)
        else {
            return;
        };
        let thread = self
            .state
            .lock()
            .expect("chat lock")
            .turn
            .as_ref()
            .map(|t| t.thread);
        if let Some(thread) = thread {
            if let Err(e) = self.store.record_mute(thread, &result) {
                eprintln!("moss-server: could not save the mute result: {e}");
            }
        }
    }

    fn finish_turn(
        self: &Arc<Self>,
        turn_id: &str,
        result: Result<String, String>,
        quote: &str,
        report: TurnReport,
    ) {
        let (thread, steps, job_card, notify_kind, should_wake_queued) = {
            let mut st = self.state.lock().expect("chat lock");
            // Void this turn's approvals BEFORE committing the reply so a concurrent poll never
            // sees the committed reply beside a still-pending approval card.
            st.book.void_turn(turn_id);
            match st.turn.as_mut() {
                Some(open) => {
                    let steps = open.live.finalize(result.is_ok());
                    let cancelled = open.cancelled.load(Ordering::SeqCst);
                    let steered = open.steered.load(Ordering::SeqCst);
                    let (job_card, notify_kind) = if open.promoted {
                        let elapsed_secs = open.started_at.elapsed().as_secs();
                        let steps_done = steps
                            .iter()
                            .filter(|s| s.status == StepStatus::Done)
                            .count();
                        let step_word = if steps_done == 1 { "step" } else { "steps" };
                        let (state, status_text, summary, notice) = if steered {
                            (
                                JobState::Stopped,
                                Some("Steered".to_owned()),
                                Some(format!("Steered after {steps_done} completed {step_word}.")),
                                None,
                            )
                        } else if cancelled {
                            (
                                JobState::Stopped,
                                Some("Stopped".to_owned()),
                                Some(format!("Stopped after {steps_done} completed {step_word}.")),
                                None,
                            )
                        } else if result.is_ok() {
                            (JobState::Done, None, None, Some("finished"))
                        } else {
                            (
                                JobState::Failed,
                                Some("Failed".to_owned()),
                                Some("This job couldn't finish.".to_owned()),
                                Some("failed"),
                            )
                        };
                        (
                            Some(ChatJob {
                                id: open.turn_id.clone(),
                                title: open.title.clone(),
                                state,
                                status_text,
                                elapsed_secs,
                                steps_done,
                                current_step: None,
                                summary,
                                warning: None,
                                steps: steps.clone(),
                            }),
                            notice,
                        )
                    } else {
                        (None, None)
                    };
                    (
                        Some(open.thread),
                        steps,
                        job_card,
                        notify_kind,
                        !cancelled && !steered,
                    )
                }
                None => (None, Vec::new(), None, None, false),
            }
        };
        let result = result.map(|reply| crate::chat_steps::clean_streamed_text(&reply));
        // Tokens are spent even if saving the reply fails.
        self.record_spend(turn_id, &report);
        // Save first, with no lock held. The turn closes even when saving fails, so the
        // account never stays busy.
        if let Some(thread) = thread {
            let outcome = match &result {
                Ok(reply) => Outcome::Reply(reply),
                Err(why) => Outcome::Failed(why),
            };
            match self.store.finish_turn_with_job(
                thread,
                turn_id,
                outcome,
                &steps,
                job_card.as_ref(),
            ) {
                Ok(_) => {
                    if result.is_ok() {
                        self.record_activity(turn_id, quote, &report);
                    }
                    if let Some(notice) = notify_kind {
                        self.store.notify_job_event(thread, turn_id, notice);
                    }
                }
                Err(e) => eprintln!("moss-server: could not save the reply: {e}"),
            }
        }
        let mut st = self.state.lock().expect("chat lock");
        // A failed turn leaves the agent unsure what it saw, so the next turn replays again.
        match &result {
            Ok(reply) => st.agent_tokens += crate::chat_replay::estimate_tokens(reply),
            Err(_) => st.agent_thread = None,
        }
        // No approval outlives its turn.
        st.book.void_turn(turn_id);
        st.turn = None;
        self.turn_done.notify_all();
        drop(st);
        // If the user queued a follow-up while this job ran, start the oldest one now.
        // Leave waiting voice requests intact when a queued turn takes over so they wake as soon
        // as the queued turn finishes instead of being dropped.
        let started_queued = if should_wake_queued {
            if let Ok(queued) = self.store.list_queued_messages() {
                if let Some(first) = queued.first() {
                    if let Ok(message_id) = uuid::Uuid::parse_str(&first.id) {
                        let runner = RunnerShellData {
                            sample: StubShellData::default(),
                            inner: self.clone(),
                        };
                        matches!(runner.start_queued_turn(message_id), Ok(Start::Started))
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        if !started_queued {
            let (waiting, wake) = {
                let mut st = self.state.lock().expect("chat lock");
                (st.waiting.drain().collect::<Vec<_>>(), st.wake.clone())
            };
            // The chat is free, so each waiting voice request is offered again now.
            if let Some(wake) = wake {
                for request in waiting {
                    wake(request);
                }
            }
        }
    }
}

impl RunnerShellData {
    /// Sets what runs for each waiting voice request when the running turn ends.
    pub fn set_wake(&self, wake: Arc<dyn Fn(uuid::Uuid) + Send + Sync>) {
        self.inner.state.lock().expect("chat lock").wake = Some(wake);
    }

    /// Starts a Main turn for a stored voice request, the way the drawer starts one. Returns once
    /// the turn is running. The turn saves its reply, queues the follow-up jobs and settles the
    /// request on its own thread, exactly as a drawer turn does.
    pub fn voice_load(
        &self,
        id: uuid::Uuid,
    ) -> Result<Option<moss_chat_store::voice::Request>, String> {
        self.inner.store.voice_load(id)
    }

    pub fn voice_settle(
        &self,
        id: uuid::Uuid,
        how: moss_host_jobs::voice_request::Settle,
    ) -> Result<(), String> {
        self.inner.store.voice_settle(id, how)
    }

    pub fn start_voice_turn(
        &self,
        request: &moss_chat_store::voice::Request,
        boot: uuid::Uuid,
    ) -> Result<Start, String> {
        let message = SendMessage {
            text: request.transcript.clone(),
            fresh_conversation: false,
            ..Default::default()
        };
        self.start_turn(
            &message,
            request.turn_id.to_string(),
            Begin::Voice(request, boot),
        )
        .map_err(|e| format!("{e:?}"))
    }

    pub fn start_queued_turn(&self, message_id: uuid::Uuid) -> Result<Start, ChatError> {
        {
            let st = self.inner.state.lock().expect("chat lock");
            if st.turn.is_some() {
                return Ok(Start::Deferred);
            }
        }
        // Read without promoting yet: promotion runs inside `start_turn` AFTER `st.turn` is
        // claimed so a concurrent poll never observes both `running == false` and `queued == []`.
        let Some((queued_thread, text)) = self
            .inner
            .store
            .load_queued_message(message_id)
            .map_err(|_| ChatError::Unavailable)?
        else {
            return Ok(Start::Unclaimed);
        };
        let turn_id = uuid::Uuid::new_v4().to_string();
        let message = SendMessage {
            text,
            ..Default::default()
        };
        self.start_turn(&message, turn_id, Begin::Queued(queued_thread, message_id))
    }

    /// Changes the conversation the drawer shows. Never while a turn is running, because the
    /// turn's reply belongs to the conversation it started in.
    fn switch(
        &self,
        change: impl FnOnce(&dyn ChatStore) -> Result<Option<crate::chat_saved::View>, String>,
    ) -> Result<ChatThread, ChatError> {
        if self.inner.state.lock().expect("chat lock").turn.is_some() {
            return Err(ChatError::Busy);
        }
        match change(&*self.inner.store) {
            Ok(Some(_)) => Ok(self.inner.thread()),
            Ok(None) => Err(ChatError::NotFound),
            Err(e) => {
                eprintln!("moss-server: could not change conversation: {e}");
                Err(ChatError::Unavailable)
            }
        }
    }
}

impl ShellData for RunnerShellData {
    fn shell(&self) -> ShellView {
        self.sample.shell()
    }

    fn chat_thread(&self) -> ChatThread {
        self.inner.thread()
    }

    fn send_message(&self, message: &SendMessage) -> Result<ChatThread, ChatError> {
        let turn_id = uuid::Uuid::new_v4().to_string();
        self.start_turn(message, turn_id, Begin::Drawer)?;
        Ok(self.inner.thread())
    }

    fn decide_approval(
        &self,
        actor: &str,
        id: &str,
        decision: Decision,
    ) -> Result<ChatThread, ChatError> {
        self.inner.decide(actor, id, decision)
    }

    fn decide_approval_for_turn(&self, actor: &str, id: &str) -> Result<ChatThread, ChatError> {
        self.inner.decide_for_turn(actor, id)
    }

    fn decide_approval_batch(
        &self,
        actor: &str,
        approved_ids: &[String],
        declined_ids: &[String],
    ) -> Result<ChatThread, ChatError> {
        self.inner.decide_batch(actor, approved_ids, declined_ids)
    }

    fn stop_chat_turn(&self, actor: &str) -> Result<ChatThread, ChatError> {
        self.inner.stop_turn(actor)
    }

    fn keep_going_job(&self, actor: &str) -> Result<ChatThread, ChatError> {
        self.inner.keep_going_job(actor)
    }

    fn queue_message(&self, message: &SendMessage) -> Result<ChatThread, ChatError> {
        let text = message.text.trim();
        if text.is_empty() {
            return Err(ChatError::Refused("Write a message first."));
        }
        if !message.attachment_ids.is_empty() {
            return Err(ChatError::Refused(
                "Wait for the running job to finish before sending attachments.",
            ));
        }
        let is_running = self.inner.state.lock().expect("chat lock").turn.is_some();
        if !is_running {
            return self.send_message(message);
        }
        let (_, msg_id) = self
            .inner
            .store
            .enqueue_queued_message(text)
            .map_err(|_| ChatError::Unavailable)?;
        // Close the race window where the running job finished while the queued message was
        // saving: if the account is now free, start the queued message immediately.
        if self.inner.state.lock().expect("chat lock").turn.is_none() {
            let _ = self.start_queued_turn(msg_id);
        }
        Ok(self.inner.thread())
    }

    fn discard_queued_message(&self, id: &str) -> Result<ChatThread, ChatError> {
        let message_id = uuid::Uuid::parse_str(id).map_err(|_| ChatError::NotFound)?;
        let dismissed = self
            .inner
            .store
            .dismiss_queued_message(message_id)
            .map_err(|_| ChatError::Unavailable)?;
        if !dismissed {
            return Err(ChatError::NotFound);
        }
        Ok(self.inner.thread())
    }

    fn steer_message(&self, message: &SendMessage) -> Result<ChatThread, ChatError> {
        let text = message.text.trim();
        if text.is_empty() {
            return Err(ChatError::Refused("Write a message first."));
        }
        if !message.attachment_ids.is_empty() {
            return Err(ChatError::Refused(
                "Wait for the running job to finish before sending attachments.",
            ));
        }
        let target = {
            let mut st = self.inner.state.lock().expect("chat lock");
            let Some(open) = st.turn.as_mut() else {
                drop(st);
                return self.send_message(message);
            };
            let turn_id = open.turn_id.clone();
            let done_steps: Vec<String> = open
                .live
                .snapshot()
                .steps
                .into_iter()
                .filter(|s| s.status == StepStatus::Done)
                .map(|s| s.text)
                .collect();
            open.steered.store(true, Ordering::SeqCst);
            open.cancelled.store(true, Ordering::SeqCst);
            let writer = open.writer.clone();
            let shutdown = open.shutdown.clone();
            let pending_ids = st.book.cancel_turn(&self.inner.account, &turn_id);
            (turn_id, writer, shutdown, pending_ids, done_steps)
        };
        let (turn_id, writer, shutdown, pending_ids, done_steps) = target;
        for id in pending_ids {
            let _ = send_line(&writer, &json!({"op":"answer","id":id,"allow":false}));
        }
        if let Some(shutdown) = shutdown {
            shutdown();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let still_running = {
            let mut st = self.inner.state.lock().expect("chat lock");
            while st.turn.as_ref().is_some_and(|open| open.turn_id == turn_id) {
                let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                let (next, wait) = self
                    .inner
                    .turn_done
                    .wait_timeout(st, rem)
                    .expect("chat lock");
                st = next;
                if wait.timed_out() {
                    break;
                }
            }
            st.turn.is_some()
        };
        if still_running {
            // Never lose the user's steering text if the runner takes longer than 10s to unwind:
            // persist it as a queued follow-up so it runs as soon as the old turn clears.
            self.inner
                .store
                .enqueue_queued_message(text)
                .map_err(|_| ChatError::Unavailable)?;
            return Ok(self.inner.thread());
        }
        let prefix = if done_steps.is_empty() {
            "The user steered the running job with a new instruction. Continue from the conversation so far with this update:".to_owned()
        } else {
            format!(
                "The user steered the running job after these completed steps ({}). Continue from the current state with this updated instruction:",
                done_steps.join("; ")
            )
        };
        let new_turn_id = uuid::Uuid::new_v4().to_string();
        self.start_turn(message, new_turn_id, Begin::DrawerSteer(prefix))?;
        Ok(self.inner.thread())
    }

    fn chat_threads(&self) -> Result<Vec<ChatThreadSummary>, ChatError> {
        self.inner.store.threads().map_err(|e| {
            eprintln!("moss-server: could not list conversations: {e}");
            ChatError::Unavailable
        })
    }

    fn new_side_chat(&self) -> Result<ChatThread, ChatError> {
        self.switch(|store| store.open_side_chat().map(Some))
    }

    fn select_chat_thread(&self, id: &str) -> Result<ChatThread, ChatError> {
        let id = uuid::Uuid::parse_str(id).map_err(|_| ChatError::NotFound)?;
        let thread = self.switch(|store| store.select(id))?;
        if !thread.running {
            if let Some(first) = thread.queued.first() {
                if let Ok(message_id) = uuid::Uuid::parse_str(&first.id) {
                    if matches!(self.start_queued_turn(message_id), Ok(Start::Started)) {
                        return Ok(self.inner.thread());
                    }
                }
            }
        }
        Ok(thread)
    }
}

/// Whether the person's switch for `key` says to ask first, for the module that offered `wire`.
/// Anything unknown asks.
fn switch_is_on(
    tools: &dyn crate::chat_tools::ChatTools,
    turn: &ToolTurn,
    wire: &str,
    key: &str,
) -> bool {
    turn.offered
        .get(wire)
        .is_none_or(|module| tools.ask_first(module, key))
}

/// Adds the person's delete and send switches to a resolved call, so the runner and the shell
/// route on the same facts.
fn with_ask_before(
    tools: &dyn crate::chat_tools::ChatTools,
    mut call: moss_agents::gateway::ResolvedToolCall,
) -> moss_agents::gateway::ResolvedToolCall {
    let ask = tools.ask_before();
    call.call_facts.ask_delete = Some(ask.delete);
    call.call_facts.ask_send = Some(ask.send);
    call
}

/// Which of the person's switches let a call run with no card.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lift {
    None,
    /// The tool's own switch.
    Switch,
    /// Ask before deleting, or ask before sending.
    AskOff,
}

/// The door the module host opens for a call that routed to run with no card. Both doors check
/// the switch again. The app's own actions need neither.
fn lift_for(
    module: Option<&str>,
    resolved: Option<&moss_agents::gateway::ResolvedToolCall>,
    routed: Option<moss_agents::approvals::Route>,
) -> Lift {
    use moss_agents::approvals::{Risk, Route};
    let (Some(module), Some(call), Some(routed)) = (module, resolved, routed) else {
        return Lift::None;
    };
    if call.tool_facts.switch.is_some() {
        return if routed == Route::AutoRun {
            Lift::Switch
        } else {
            Lift::None
        };
    }
    if module != crate::app_actions::APP_MODULE_ID
        && matches!(call.tool_facts.risk, Risk::Destructive | Risk::Outbound)
        && matches!(routed, Route::AutoRun | Route::YoloRun)
    {
        Lift::AskOff
    } else {
        Lift::None
    }
}

/// The socket owns this snapshot for exactly one turn. Only definitions sent in its chat op
/// can select a module; the runner never supplies a module id or an actor.
struct ToolTurn {
    id: String,
    defs: Vec<moss_agents::gateway::ToolDef>,
    offered: std::collections::HashMap<String, String>,
    used: std::collections::HashSet<String>,
    plain_writes: std::collections::HashSet<String>,
}
impl ToolTurn {
    fn new(tools: Vec<moss_agents::gateway::ToolDef>, id: String) -> Result<Self, String> {
        let mut names = std::collections::HashSet::new();
        let mut offered = std::collections::HashMap::new();
        let mut plain_writes = std::collections::HashSet::new();
        let defs = tools.clone();
        for def in tools {
            if def.facts.risk == moss_agents::approvals::Risk::Write && def.facts.execution_auto {
                plain_writes.insert(def.name.clone());
            }
            if !names.insert(def.name.clone()) {
                return Err("Duplicate offered tool name".into());
            }
            if let Some(module) = def.module {
                offered.insert(def.name, module);
            }
        }
        Ok(Self {
            id,
            defs,
            offered,
            used: Default::default(),
            plain_writes,
        })
    }
    #[cfg(test)]
    fn dispatch(
        &mut self,
        event: &Value,
        tools: &dyn crate::chat_tools::ChatTools,
    ) -> Result<String, String> {
        self.dispatch_checked(event, tools, false, Lift::None, |_, _, _| None)
    }
    fn dispatch_checked(
        &mut self,
        event: &Value,
        tools: &dyn crate::chat_tools::ChatTools,
        requires_approval: bool,
        lift: Lift,
        approved: impl FnOnce(&str, &str, &Value) -> Option<chat_approvals::Action>,
    ) -> Result<String, String> {
        let id = event["call_id"].as_str().unwrap_or_default();
        let valid_id = id
            .strip_prefix(&format!("{}:", self.id))
            .and_then(|n| n.parse::<u64>().ok())
            .is_some_and(|n| n > 0);
        if !valid_id || !self.used.insert(id.to_owned()) {
            eprintln!("moss-server: refused invalid or repeated chat call id");
            return Err("Tool call does not belong to this open turn".into());
        }
        let name = event["name"].as_str().unwrap_or_default();
        let module = self.offered.get(name).ok_or_else(|| {
            eprintln!("moss-server: refused unoffered chat tool");
            "Tool was not offered for this turn".to_string()
        })?;
        let tool = name.replace('_', ".");
        let parameters = event["arguments"].clone();
        if let Some(action) = approved(module, &tool, &parameters) {
            let result = tools.run_approved(module, &tool, parameters, action.version.as_deref());
            tools.record_switched(
                module,
                &tool,
                "confirmed",
                if result.is_ok() { "success" } else { "failed" },
            );
            result
        } else if requires_approval {
            Err("This action requires an approved card before it can run.".into())
        } else if lift == Lift::AskOff {
            tools.run_ask_off(module, &tool, parameters)
        } else if lift == Lift::Switch {
            let result = tools.run_switch_off(module, &tool, parameters);
            tools.record_switched(
                module,
                &tool,
                "auto",
                if result.is_ok() { "success" } else { "failed" },
            );
            result
        } else {
            tools.run(module, &tool, parameters)
        }
    }
}

#[cfg(test)]
#[path = "runner_data_tests.rs"]
mod tests;

#[path = "runner_start.rs"]
mod start;
