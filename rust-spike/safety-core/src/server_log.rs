//! The server log: who did what on this server, and when.
//!
//! Rows go to `app.admin_audit_events`. Each holds a fixed action code, the actor and a target
//! id, plus metadata limited to short identifiers (a module id, a version, an on/off flag).
//! Callers never pass message text, prompts, email addresses, paths or other private content.
//! Only administrators can read the table.

use serde_json::Value;
use uuid::Uuid;

use crate::access::AccessContext;
use crate::db::{DataContext, Database};
use crate::error::ApiError;

pub const SIGN_IN: &str = "user.sign_in";
pub const SIGN_UP: &str = "user.sign_up";
pub const MODULE_INSTALL: &str = "module.install";
pub const MODULE_UPDATE: &str = "module.update";
pub const MODULE_REMOVE: &str = "module.remove";
pub const MODULE_DELETE_DATA: &str = "module.delete_data";
pub const MODULE_RESTORE: &str = "module.restore";
pub const SHARING: &str = "settings.sharing";
pub const BACKUPS: &str = "settings.backups";
pub const BACKUP_FOLDER: &str = "settings.backup_folder";
pub const AI_PROVIDER_ADDED: &str = "settings.ai_provider_added";
pub const AI_CHAT_MODEL: &str = "settings.ai_chat_model";
pub const AUTO_APPROVE: &str = "settings.auto_approve";
pub const AUTO_APPROVE_ALL: &str = "settings.auto_approve_all";
pub const SERVER_UPDATED: &str = "server.updated";
pub const AGENTS_LINK: &str = "agents.link";
pub const AGENTS_UNLINK: &str = "agents.unlink";
pub const AGENTS_IMPORT: &str = "agents.import";
pub const AGENTS_SEND: &str = "agents.send";
pub const AGENTS_ACCEPT: &str = "agents.accept";

/// What an event is about.
pub enum Target<'a> {
    User(Uuid),
    Module(&'a str),
    Setting(&'a str),
    Server,
}

impl Target<'_> {
    fn parts(&self) -> (&'static str, Option<String>) {
        match self {
            Target::User(id) => ("user", Some(id.to_string())),
            Target::Module(id) => ("module", Some((*id).to_owned())),
            Target::Setting(key) => ("setting", Some((*key).to_owned())),
            Target::Server => ("server", None),
        }
    }
}

/// Records an event inside the caller's transaction, as the context's actor.
pub async fn record(
    cx: &DataContext,
    action: &str,
    target: Target<'_>,
    metadata: Value,
) -> Result<(), ApiError> {
    let (target_type, target_id) = target.parts();
    cx.db()
        .execute(
            "INSERT INTO app.admin_audit_events \
               (id, actor_user_id, action, target_type, target_id, metadata, request_id, created_at) \
             VALUES ($1, app.current_actor_user_id(), $2, $3, $4, $5, $6, now())",
            &[
                &Uuid::new_v4(),
                &action,
                &target_type,
                &target_id,
                &metadata,
                &cx.access().request_id(),
            ],
        )
        .await?;
    Ok(())
}

/// Records an event after the change it describes has already happened. A failed write is
/// logged and dropped, so the person's change still stands.
pub async fn note(
    app: &Database,
    access: &AccessContext,
    action: &str,
    target: Target<'_>,
    metadata: Value,
) {
    let written = async {
        let cx = DataContext::open(app, access).await?;
        record(&cx, action, target, metadata).await?;
        cx.commit().await
    }
    .await;
    if written.is_err() {
        eprintln!(
            "{}",
            serde_json::json!({ "level": "warn", "event": "server_log.write_failed", "action": action })
        );
    }
}

/// Records an event the server did on its own, with no person behind it.
pub async fn note_server(app: &Database, action: &str, metadata: Value) {
    let access = AccessContext::new(Uuid::nil(), format!("server:{action}"));
    let written = async {
        let cx = DataContext::open(app, &access).await?;
        cx.db()
            .execute(
                "INSERT INTO app.admin_audit_events \
                   (id, actor_user_id, action, target_type, target_id, metadata, request_id, created_at) \
                 VALUES ($1, NULL, $2, 'server', NULL, $3, $4, now())",
                &[&Uuid::new_v4(), &action, &metadata, &access.request_id()],
            )
            .await?;
        cx.commit().await
    }
    .await;
    if written.is_err() {
        eprintln!(
            "{}",
            serde_json::json!({ "level": "warn", "event": "server_log.write_failed", "action": action })
        );
    }
}
