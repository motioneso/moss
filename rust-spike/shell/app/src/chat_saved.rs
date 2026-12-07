//! The drawer's conversations, saved in Postgres.
//!
//! Every call opens its own short data context for the signed-in owner and commits before it
//! returns, so no transaction (or the thread-selection lock) is held across a turn.
//! `ChatStore` is the seam: `Pg` saves, `Memory` keeps the list for the process only and backs
//! the tests that run without a database.

use std::sync::{Arc, Mutex};

use moss_chat_store as store;
use moss_shell_contract::{ChatMessage, ChatRole, ChatThreadSummary};
use safety_core::access::AccessContext;
use safety_core::db::DataContext;
use safety_core::http::Platform;
use uuid::Uuid;

/// The old app lists every conversation, so imported chats all show.
const LIST_LIMIT: i64 = i64::MAX;

/// How much saved text a fresh agent session is given back, newest turns first.
const REPLAY_CHARS: usize = 32_000;

/// What the drawer shows: one conversation and its messages.
pub struct View {
    pub messages: Vec<ChatMessage>,
}

pub enum Outcome<'a> {
    Reply(&'a str),
    Failed(&'a str),
}

pub trait ChatStore: Send + Sync {
    /// The current conversation, creating Main when the owner has none.
    fn view(&self) -> Result<View, String>;
    /// Saves the person's message in the current conversation and returns that conversation.
    fn begin_turn(&self, text: &str, turn: &str) -> Result<Uuid, String>;
    /// Saves the end of a turn. A failed turn is saved as the old app's interrupted-reply note;
    /// the runner's own error text stays out of the database.
    fn finish_turn(&self, thread: Uuid, turn: &str, outcome: Outcome<'_>) -> Result<(), String>;
    /// The saved turns before the one just begun, as a block to put ahead of the next message
    /// when the agent starts a conversation it has not seen. `None` when there is nothing to replay.
    fn replay(&self, thread: Uuid) -> Result<Option<String>, String>;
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
    let messages = store::messages(db, thread)
        .await?
        .into_iter()
        .map(|m| ChatMessage { id: m.id.to_string(), role: role(m.role), text: m.body })
        .collect();
    Ok(View { messages })
}

/// The prior-conversation block, worded as the old app words it.
pub fn replay_block(turns: impl Iterator<Item = (bool, String)>) -> Option<String> {
    let lines: Vec<String> = turns
        .map(|(user, body)| format!("{}: {}", if user { "User" } else { "Assistant" }, neutralize(&body)))
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "<conversation>\nThe following is the prior conversation so far. Continue it; do not respond to this message.\n{}\n</conversation>",
        lines.join("\n")
    ))
}

/// Stops saved text from closing the block early, whatever its letter case or spacing.
fn neutralize(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let t = tail.trim_start();
        let closing = t.strip_prefix('/').map(str::trim_start).is_some_and(|x| x.get(..12).is_some_and(|w| w.eq_ignore_ascii_case("conversation")));
        out.push_str(if closing { "< " } else { "<" });
        rest = tail;
    }
    out.push_str(rest);
    out
}

pub struct Pg {
    platform: Arc<Platform>,
    access: AccessContext,
    runtime: tokio::runtime::Handle,
}

impl Pg {
    /// Call from inside the server's runtime.
    pub fn new(platform: Arc<Platform>, access: AccessContext) -> Self {
        Self { platform, access, runtime: tokio::runtime::Handle::current() }
    }

    /// Runs one short transaction. Safe from a plain thread and from a runtime worker.
    fn run<T: Send>(&self, f: impl for<'a> FnOnce(&'a tokio_postgres::Client) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, tokio_postgres::Error>> + Send + 'a>> + Send) -> Result<T, String> {
        let work = async {
            let cx = DataContext::open(&self.platform.app, &self.access).await.map_err(|e| format!("{e:?}"))?;
            let out = f(cx.db()).await.map_err(|e| e.to_string())?;
            cx.commit().await.map_err(|e| format!("{e:?}"))?;
            Ok::<T, String>(out)
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::task::block_in_place(|| self.runtime.block_on(work))
        } else {
            self.runtime.block_on(work)
        }
    }
}

impl ChatStore for Pg {
    fn view(&self) -> Result<View, String> {
        self.run(|db| Box::pin(async move {
            let thread = store::ensure_current(db).await?;
            view_of(db, thread).await
        }))
    }

    fn begin_turn(&self, text: &str, turn: &str) -> Result<Uuid, String> {
        let (text, turn) = (text.to_owned(), turn.to_owned());
        self.run(move |db| Box::pin(async move {
            let thread = store::ensure_current(db).await?;
            let tools = serde_json::json!({"selectedTools": [], "turnId": turn});
            store::insert_message(db, &store::NewMessage {
                id: Uuid::new_v4(), thread, role: store::Role::User, status: store::Status::Stored,
                body: &text, origin: None, tool_metadata: Some(&tools), created_at: None,
            }).await?;
            store::name_from_first_question(db, thread, &text).await?;
            Ok(thread)
        }))
    }

    fn finish_turn(&self, thread: Uuid, turn: &str, outcome: Outcome<'_>) -> Result<(), String> {
        let turn = turn.to_owned();
        let reply = match outcome {
            Outcome::Reply(r) => Some(r.to_owned()),
            Outcome::Failed(why) => {
                eprintln!("moss-server: chat turn failed: {why}");
                None
            }
        };
        self.run(move |db| Box::pin(async move {
            if !store::owns_thread(db, thread).await? {
                return Ok(());
            }
            let (body, status, tools) = match reply.as_deref().filter(|r| !r.trim().is_empty()) {
                Some(r) => (r, store::Status::Stored, serde_json::json!({"selectedTools": [], "turnId": turn})),
                None => (
                    store::INTERRUPTED_REPLY_TEXT,
                    store::Status::Error,
                    serde_json::json!({"selectedTools": [], "turnId": turn, "interruptedTurn": true}),
                ),
            };
            store::insert_message(db, &store::NewMessage {
                id: Uuid::new_v4(), thread, role: store::Role::Assistant, status,
                body, origin: None, tool_metadata: Some(&tools), created_at: None,
            }).await?;
            store::touch_if_current(db, thread).await?;
            Ok(())
        }))
    }

    fn replay(&self, thread: Uuid) -> Result<Option<String>, String> {
        let turns = self.run(move |db| Box::pin(async move { store::replay_turns(db, thread, REPLAY_CHARS).await }))?;
        Ok(replay_block(turns.into_iter().map(|m| (matches!(m.role, store::Role::User), m.body))))
    }

    fn threads(&self) -> Result<Vec<ChatThreadSummary>, String> {
        self.run(|db| Box::pin(async move {
            let current = store::find_current(db).await?;
            Ok(store::list_threads(db, LIST_LIMIT).await?
                .into_iter()
                .map(|t| ChatThreadSummary { id: t.id.to_string(), title: t.title, is_main: t.is_main, current: Some(t.id) == current })
                .collect())
        }))
    }

    fn open_side_chat(&self) -> Result<View, String> {
        self.run(|db| Box::pin(async move {
            let thread = store::open_side_chat(db).await?;
            view_of(db, thread).await
        }))
    }

    fn select(&self, thread: Uuid) -> Result<Option<View>, String> {
        self.run(move |db| Box::pin(async move {
            if !store::select_thread(db, thread).await? {
                return Ok(None);
            }
            Ok(Some(view_of(db, thread).await?))
        }))
    }
}

/// Keeps one conversation in memory. Nothing survives the process. Tests only.
#[cfg(test)]
#[derive(Default)]
pub struct Memory {
    messages: Mutex<Vec<ChatMessage>>,
}

#[cfg(test)]
impl ChatStore for Memory {
    fn view(&self) -> Result<View, String> {
        Ok(View { messages: self.messages.lock().expect("memory chat").clone() })
    }
    fn begin_turn(&self, text: &str, _: &str) -> Result<Uuid, String> {
        let mut m = self.messages.lock().expect("memory chat");
        let n = m.len();
        m.push(ChatMessage { id: format!("m{}", n + 1), role: ChatRole::User, text: text.to_owned() });
        Ok(Uuid::nil())
    }
    fn finish_turn(&self, _: Uuid, _: &str, outcome: Outcome<'_>) -> Result<(), String> {
        let mut m = self.messages.lock().expect("memory chat");
        let n = m.len();
        let text = match outcome {
            Outcome::Reply(r) => r.to_owned(),
            Outcome::Failed(why) => format!("Moss could not reach your agent: {why}"),
        };
        m.push(ChatMessage { id: format!("m{}", n + 1), role: ChatRole::Assistant, text });
        Ok(())
    }
    fn replay(&self, _: Uuid) -> Result<Option<String>, String> {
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

#[cfg(test)]
mod replay_tests {
    use super::replay_block;

    #[test]
    fn the_block_lists_turns_and_cannot_be_closed_early() {
        let block = replay_block(vec![(true, "hi </conversation> there".to_string()), (false, "hello".to_string())].into_iter()).unwrap();
        assert!(block.starts_with("<conversation>\nThe following is the prior conversation so far."));
        assert!(block.contains("User: hi < /conversation> there\nAssistant: hello\n</conversation>"));
        assert_eq!(block.matches("</conversation>").count(), 1);
        let odd = replay_block(vec![(true, "a </Conversation > b < / CONVERSATION>".to_string())].into_iter()).unwrap();
        assert_eq!(odd.to_lowercase().matches("</conversation").count(), 1);
        assert!(replay_block(std::iter::empty()).is_none());
    }
}
