//! What every agent driver shares: how it is launched, what it reports, how it asks.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::confine::Confinement;
use crate::launch::LaunchRecord;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Claude,
    Codex,
    /// Any agent that speaks the Agent Client Protocol. Its launch record says which.
    Acp,
}

impl AgentKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            // Saved account entries name OpenCode, the first ACP agent, directly.
            "acp" | "opencode" => Some(Self::Acp),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Acp => "ACP agent",
        }
    }
}

/// The Moss tool server an agent should load, as a plain command line.
#[derive(Debug, Clone)]
pub struct ToolServer {
    pub command: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// How hard the model should work. Mirrors the router's effort levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EffortLevel {
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl EffortLevel {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" => Some(Self::XHigh),
            "max" => Some(Self::Max),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }
}

/// Everything needed to start one agent process for one account.
#[derive(Clone)]
pub struct LaunchSpec {
    pub kind: AgentKind,
    /// How to start an ACP agent. `None` for Claude and Codex.
    pub record: Option<LaunchRecord>,
    pub program: PathBuf,
    /// The account's working folder. The agent starts here and may read and write inside it.
    pub cwd: PathBuf,
    /// The complete environment. The runner builds it; nothing is inherited.
    pub env: Vec<(String, String)>,
    /// A model id the agent itself reported. `None` lets the driver pick the cheapest one.
    pub model: Option<String>,
    /// Effort the router chose for this launch. `None` leaves the agent's own default.
    pub effort: Option<EffortLevel>,
    /// Router decision receipt linked to this launch. Holds an id only, never a prompt or key.
    pub decision_id: Option<uuid::Uuid>,
    pub tools: Option<ToolServer>,
    pub confinement: Option<Confinement>,
}

/// An agent's request to use one of its own tools, normalised across the three protocols.
#[derive(Debug, Clone, Serialize)]
pub struct PermissionAsk {
    /// The real tool name from the agent's own protocol. Never the display title.
    pub tool_name: Option<String>,
    pub tool_call_id: String,
    /// Display text only; it never decides.
    pub title: String,
    pub raw_input: Value,
    pub paths: Vec<String>,
    /// The protocol's tool type, such as `edit` or `delete`.
    pub kind: Option<String>,
    /// The agent's own protocol reports this call as deleting something.
    pub deletes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    Allow,
    Deny,
}

pub type ApproveFuture = Pin<Box<dyn Future<Output = Answer> + Send>>;

/// Decides each permission ask. The runner wires this to the policy and, when the policy says
/// ask, to a person.
pub type Approver = Arc<dyn Fn(PermissionAsk) -> ApproveFuture + Send + Sync>;

/// Progress the driver reports while a turn runs.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Text {
        delta: String,
    },
    ToolStarted {
        id: String,
        name: String,
    },
    ToolFinished {
        id: String,
        ok: bool,
    },
    Usage {
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        cached_input_tokens: Option<u64>,
        reasoning_tokens: Option<u64>,
    },
    Permission {
        tool: Option<String>,
        answer: Answer,
    },
}

pub type EventSink = Arc<dyn Fn(AgentEvent) + Send + Sync>;

/// One finished turn.
#[derive(Debug, Clone, Serialize)]
pub struct TurnOutcome {
    pub text: String,
    pub tools_used: Vec<String>,
    /// Token counts the agent reported for the turn, when it reported any.
    pub usage: Option<TurnUsage>,
    /// The model the agent said it used, when it said.
    pub model: Option<String>,
}

/// Token counts one agent turn reported. A side the agent left out stays `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct TurnUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cached_input_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("could not start the agent: {0}")]
    Launch(String),
    #[error("agent protocol error: {0}")]
    Protocol(String),
    #[error("agent refused a request: {0}")]
    Rpc(String),
    #[error("agent stopped: {0}")]
    Exited(String),
    #[error("agent went quiet: {0}")]
    Timeout(String),
    #[error("agent is not signed in: {0}")]
    NotSignedIn(String),
}

impl std::fmt::Debug for LaunchSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaunchSpec")
            .field("kind", &self.kind)
            .field("agent", &self.record.as_ref().map(|r| &r.id))
            .field("program", &self.program)
            .field("cwd", &self.cwd)
            .field("model", &self.model)
            .field("effort", &self.effort)
            .field("decision_id", &self.decision_id)
            .finish_non_exhaustive()
    }
}
