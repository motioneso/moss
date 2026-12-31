//! Rust port Phase 3: the chat runner and everything it needs to drive outside agents.

pub mod acp;
pub mod approvals;
pub mod builtins;
pub mod claude;
pub mod codex;
pub mod confine;
pub mod credential;
pub mod driver;
pub mod gateway;
pub mod hello;
pub mod ipc;
pub mod launch;
pub mod local_sockets;
pub mod opencode_config;
mod opencode_folder;
pub mod policy;
pub mod redact;
pub mod runner;
pub mod session;
pub mod terminal;
pub mod tool_bridge;
pub mod transport;
mod turn_tools;
