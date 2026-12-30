//! One agent session behind one type, whichever program it is.

use crate::acp::AcpSession;
use crate::claude::ClaudeSession;
use crate::codex::CodexSession;
use crate::driver::*;

pub enum AgentSession {
    Claude(ClaudeSession),
    Codex(CodexSession),
    Acp(AcpSession),
}

impl AgentSession {
    pub async fn start(spec: &LaunchSpec, approver: Approver) -> Result<Self, AgentError> {
        Ok(match spec.kind {
            AgentKind::Claude => Self::Claude(ClaudeSession::start(spec, approver).await?),
            AgentKind::Codex => Self::Codex(CodexSession::start(spec, approver).await?),
            AgentKind::Acp => Self::Acp(AcpSession::start(spec, approver).await?),
        })
    }

    pub async fn prompt(
        &mut self,
        text: &str,
        events: &EventSink,
    ) -> Result<TurnOutcome, AgentError> {
        match self {
            Self::Claude(s) => s.prompt(text, events).await,
            Self::Codex(s) => s.prompt(text, events).await,
            Self::Acp(s) => s.prompt(text, events).await,
        }
    }

    pub fn model(&self) -> &str {
        match self {
            Self::Claude(s) => &s.model,
            Self::Codex(s) => &s.model,
            Self::Acp(s) => &s.model,
        }
    }

    /// The agent's answer to `initialize`, kept for ACP agents.
    pub fn initialize(&self) -> Option<&serde_json::Value> {
        match self {
            Self::Acp(s) => Some(&s.initialize),
            _ => None,
        }
    }

    pub fn pid(&self) -> Option<u32> {
        match self {
            Self::Claude(s) => s.pid(),
            Self::Codex(s) => s.pid(),
            Self::Acp(s) => s.pid(),
        }
    }

    pub async fn shutdown(self) {
        match self {
            Self::Claude(s) => s.shutdown().await,
            Self::Codex(s) => s.shutdown().await,
            Self::Acp(s) => s.shutdown().await,
        }
    }
}
