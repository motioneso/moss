//! The heartbeat's way into each module: its read tool, run as the owner with no chat turn.
//! The module host checks the parameters and the module's current state before the tool runs.

use async_trait::async_trait;
use moss_host_jobs::source_read::SourceReader;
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
        let (module, _) = tool.split_once('.').ok_or(())?;
        // The module's tool table is keyed by the full `module.tool` name.
        let (module, name) = (module.to_owned(), tool.to_owned());
        let application = self
            .modules
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|m| m.application.clone()))
            .ok_or(())?;
        let access = AccessContext::new(actor, Uuid::new_v4());
        let reply = tokio::task::spawn_blocking(move || application.installer.run_chat_tool(&access, &module, &name, input))
            .await
            .map_err(|_| ())?
            .map_err(|error| eprintln!("moss-server: heartbeat read {tool} failed: {error:#}"))?;
        reply.get("data").cloned().ok_or_else(|| eprintln!("moss-server: heartbeat read {tool} returned no data"))
    }
}
