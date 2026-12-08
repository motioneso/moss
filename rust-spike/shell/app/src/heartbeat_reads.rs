//! The heartbeat's way into each module: its read tool, run as the owner with no chat turn.
//! The module host checks the parameters and the module's current state before the tool runs.

use async_trait::async_trait;
use moss_host_jobs::source_read::{ReadFailure, SourceReader};
use safety_core::access::AccessContext;
use serde_json::Value;
use uuid::Uuid;

use crate::modules::Slot;

pub struct ModuleReads {
    pub modules: Slot,
}

#[async_trait]
impl SourceReader for ModuleReads {
    async fn read(&self, actor: Uuid, tool: &str, input: Value) -> Result<Value, ()> {
        self.read_classified(actor, tool, input).await.map_err(|_| ())
    }

    /// A call the module host turns away before running the tool (unknown tool, bad input, policy) is a refusal.
    /// A tool that ran and failed, or an unreadable reply, is a lasting failure. Temporary failures are not told apart.
    async fn read_classified(&self, actor: Uuid, tool: &str, input: Value) -> Result<Value, ReadFailure> {
        let lasting = ReadFailure::Failed { retryable: false };
        let (module, _) = tool.split_once('.').ok_or(ReadFailure::Refused)?;
        // The module's tool table is keyed by the full `module.tool` name.
        let (module, name) = (module.to_owned(), tool.to_owned());
        let application = self
            .modules
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|m| m.application.clone()))
            .ok_or(lasting)?;
        let access = AccessContext::new(actor, Uuid::new_v4());
        let reply = tokio::task::spawn_blocking(move || application.installer.run_chat_tool(&access, &module, &name, input))
            .await
            .map_err(|_| lasting)?
            .map_err(|error| {
                eprintln!("moss-server: heartbeat read {tool} failed: {error:#}");
                classify(&format!("{error:#}"))
            })?;
        reply.get("data").cloned().ok_or_else(|| {
            eprintln!("moss-server: heartbeat read {tool} returned no data");
            lasting
        })
    }
}

/// The module host's messages for a tool that ran and broke. Anything else was stopped before the tool ran.
fn classify(message: &str) -> ReadFailure {
    if matches!(message, "Chat tool failed" | "Invalid chat tool reply" | "Module changes are busy") {
        ReadFailure::Failed { retryable: false }
    } else {
        ReadFailure::Refused
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_that_ran_and_broke_is_a_lasting_failure_and_the_rest_are_refusals() {
        assert_eq!(classify("Chat tool failed"), ReadFailure::Failed { retryable: false });
        assert_eq!(classify("Invalid chat tool reply"), ReadFailure::Failed { retryable: false });
        assert_eq!(classify("Chat tool unavailable"), ReadFailure::Refused);
        assert_eq!(classify("This chat tool needs an approval card"), ReadFailure::Refused);
    }
}
