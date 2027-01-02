//! `headless`: runs each daily-work action against a scratch space while no Herdr window is open,
//! through the version 2 `AgentBackend` seam, reading every result back with a second call. Report
//! text is this file's own words and task refs only, so it never carries messages, tokens, paths
//! or service errors.

mod cases;
mod live;
#[cfg(test)]
mod tests;

use async_trait::async_trait;
use moss_agent_backend::{AgentBackend, BackendError, Chat, ChatKey, OwnerId};
use serde_json::{json, Value};
use std::any::Any;
use std::path::Path;
use std::time::Duration;

/// Cases the person agreed to leave out. Named in every report.
pub const DROPPED: &[&str] = &[];

/// Cases that can never be dropped.
#[cfg(test)]
pub const ESSENTIAL: &[&str] = &[
    "start-coordinator",
    "answer-question",
    "answer-permission",
    "proof",
];

pub const CASES: &[(&str, &str)] = &[
    ("new-task", "task_add"),
    ("edit-note", "task_mutate(Edit, Note)"),
    ("hold-release", "task_mutate(Hold, Release)"),
    ("reorder", "task_mutate(Move)"),
    ("start-coordinator", "send_with_options"),
    ("task-starts", "send_with_options"),
    ("held-message", "send_with_options(hold)"),
    ("stop", "stop"),
    ("answer-question", "answer_ask"),
    ("answer-permission", "answer_ask"),
    ("comment", "task_mutate(Comment)"),
    ("accept", "accept"),
    ("send-back", "task_mutate(SendBack)"),
    ("resume", "task_mutate(Resume)"),
    (
        "proof",
        "task_evidence, artifact_get, artifact_file, artifact_reply",
    ),
    ("autopilot", "set_autopilot"),
    ("close", "task_mutate(Close)"),
    ("task-delete", "task_delete"),
    ("artifact-delete", "artifact_delete"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Open,
    Closed,
    /// The check failed some other way, so the window may be open.
    Unknown,
}

impl Window {
    fn word(self) -> &'static str {
        match self {
            Window::Open => "open",
            Window::Closed => "closed",
            Window::Unknown => "unknown",
        }
    }
}

/// Everything the run touches: the v2 `AgentBackend` seam plus the probe-only precondition checks.
#[async_trait]
pub trait Svc: Send + Sync {
    fn backend(&self) -> &dyn AgentBackend;
    fn owner(&self) -> OwnerId;
    /// A fresh chat read through `AgentBackend::chat`.
    async fn fresh_chat(&self, key: &ChatKey) -> Result<Chat, BackendError> {
        self.backend().chat(&self.owner(), key).await
    }
    async fn health(&self) -> Result<Value, ()>;
    /// Whether the artifact was published by an agent of a task kept in `folder`.
    async fn kept_in(&self, artifact: &str, folder: &Path) -> Result<bool, ()>;
    /// Publishes a scratch recipe artifact into `folder` for the delete probe case.
    async fn publish_scratch_artifact(&self, folder: &Path, title: &str) -> Result<String, ()>;
    /// Keeps `key`'s chat watched for as long as the returned value lives.
    async fn watch(&self, key: &str) -> Result<Box<dyn Any + Send>, ()>;
    async fn window(&self) -> Window;
}

pub struct Opts {
    pub space: String,
    pub accept_task: String,
    pub reject_task: String,
    pub resume_task: String,
    pub artifact: String,
    pub linked_windows_closed: bool,
    /// A partial or trial run. The report says so and the run never exits 0.
    pub rehearsal: bool,
    pub only: Vec<String>,
    /// The model for the worker the coordinator starts. None leaves it to the space's settings.
    pub worker_model: Option<String>,
    /// The length of one "second" of waiting.
    pub unit: Duration,
}

pub struct Outcome {
    pub report: Value,
    pub passed: bool,
}

/// Err means refused before any case ran.
pub async fn run(svc: &dyn Svc, opts: &Opts) -> Result<Outcome, &'static str> {
    if !opts.only.is_empty() && !opts.rehearsal {
        return Err("--only needs --rehearsal");
    }
    if opts.only.iter().any(|o| !CASES.iter().any(|(c, _)| c == o)) {
        return Err("--only names no such case");
    }
    let health = svc
        .health()
        .await
        .map_err(|_| "the service does not answer")?;
    if health["jobs"] != json!(true) {
        return Err("the service is not doing its jobs");
    }
    let mut run = cases::Run::new(svc, opts);
    run.check_scope().await?;
    let start = svc.window().await;
    if !opts.rehearsal {
        match start {
            Window::Open => return Err("a Herdr window is open"),
            Window::Unknown => return Err("cannot tell whether a Herdr window is open"),
            Window::Closed => {}
        }
        if run.has_linked_machines().await? && !opts.linked_windows_closed {
            return Err(
                "linked machines exist; close their windows and pass --linked-windows-closed",
            );
        }
    }

    let mut rows = vec![];
    let mut passed = true;
    for (case, action) in CASES {
        if DROPPED.contains(case) || (!opts.only.is_empty() && !opts.only.iter().any(|o| o == case))
        {
            continue;
        }
        let began = std::time::Instant::now();
        let res = run.case(case).await;
        passed &= res.is_ok();
        let (evidence, error) = match res {
            Ok(e) => (json!(e), Value::Null),
            Err(e) => (Value::Null, json!(e)),
        };
        eprintln!("{case}: {}", if error.is_null() { "pass" } else { "FAIL" });
        rows.push(
            json!({"case": case, "action": action, "passed": error.is_null(),
            "evidence": evidence, "error": error, "ms": began.elapsed().as_millis() as u64}),
        );
    }

    let end = svc.window().await;
    let closed = start == Window::Closed && end == Window::Closed;
    let report = json!({
        "service_version": health["version"],
        "rehearsal": opts.rehearsal,
        "window": {"start": start.word(), "end": end.word()},
        "linked_windows": if opts.linked_windows_closed { "closed, on the operator's word" } else { "not stated" },
        "dropped": DROPPED,
        "rows": rows,
    });
    Ok(Outcome {
        report,
        passed: passed && closed && !opts.rehearsal,
    })
}

pub async fn main(args: &[String]) -> Result<bool, String> {
    let need = |name: &str| super::flag(args, name).ok_or(format!("{name} is required"));
    let has = |name: &str| args.iter().any(|a| a == name);
    let opts = Opts {
        space: need("--space")?,
        accept_task: need("--accept-task")?,
        reject_task: need("--reject-task")?,
        resume_task: need("--resume-task")?,
        artifact: need("--artifact")?,
        linked_windows_closed: has("--linked-windows-closed"),
        rehearsal: has("--rehearsal"),
        only: super::flag(args, "--only")
            .map(|s| s.split(',').map(String::from).collect())
            .unwrap_or_default(),
        worker_model: super::flag(args, "--worker-model"),
        unit: Duration::from_secs(1),
    };
    let svc = live::Live::connect().await.map_err(|e| e.to_string())?;
    let out = run(&svc, &opts).await?;
    println!("{}", serde_json::to_string_pretty(&out.report).unwrap());
    Ok(out.passed)
}
