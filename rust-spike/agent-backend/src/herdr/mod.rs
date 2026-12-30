//! The herdr service adapter. All herdr wire shapes stay inside this module.

pub mod actions;
pub mod chat;
pub mod snapshot;
pub(crate) mod socket;

use crate::*;
use actions::Actions;
use serde_json::Value;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, watch, Notify};

/// The service's limit on watched chats.
pub const WATCH_LIMIT: usize = 40;
/// The service major version this adapter was built against.
pub const SUPPORTED_MAJOR: &str = "3";
const PRIORITY_KEEP: usize = 10;
const CHAT_FINGERPRINT_CAP: usize = 2048;

fn hash_chat_value(value: &Value) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.to_string().hash(&mut hasher);
    hasher.finish()
}

/// The bearer token. Held in memory only; never printed.
#[derive(Clone)]
pub struct Token(String);

impl Token {
    pub fn new(s: impl Into<String>) -> Self {
        Token(s.into())
    }
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Token(<hidden>)")
    }
}

#[derive(Debug, Clone)]
pub struct HerdrConfig {
    pub port: u16,
    pub token_file: PathBuf,
}

impl HerdrConfig {
    /// Where the service keeps its port and token file. SHEPHERDR_PORT and SHEPHERDR_DATA move them, as for the service itself.
    pub fn from_herdr_defaults() -> Result<Self, BackendError> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or(BackendError::NotLinked)?;
        let port = match std::env::var("SHEPHERDR_PORT") {
            Ok(p) => p
                .parse()
                .map_err(|_| BackendError::Refused("bad SHEPHERDR_PORT".into()))?,
            Err(_) => 7788,
        };
        let data = std::env::var_os("SHEPHERDR_DATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".herdr").join("shepherdr"));
        Ok(HerdrConfig {
            port,
            token_file: data.join("token"),
        })
    }
}

pub(crate) struct Shared {
    pub version: Option<String>,
    pub snapshot: Option<Value>,
    pub chats: HashMap<String, Value>,
    pub chat_fingerprints: HashMap<String, u64>,
    pub up: bool,
    pub down_since: SystemTime,
    pub home: PathBuf,
}

impl Shared {
    fn new(home: PathBuf) -> Self {
        Shared {
            version: None,
            snapshot: None,
            chats: HashMap::new(),
            chat_fingerprints: HashMap::new(),
            up: false,
            down_since: SystemTime::now(),
            home,
        }
    }

    pub(crate) fn mark_down(&mut self) {
        if self.up {
            self.up = false;
            self.down_since = SystemTime::now();
        }
    }

    /// Takes one text frame from the service into shared state. Unknown frame types are ignored.
    pub(crate) fn apply_frame(&mut self, text: &str) -> Vec<Change> {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return vec![];
        };
        match v.get("type").and_then(Value::as_str) {
            Some("hello") => {
                self.version = v.get("version").and_then(Value::as_str).map(String::from);
                self.up = true;
                vec![Change::Health]
            }
            Some("snapshot") => match v.get("snapshot") {
                Some(s) => {
                    self.snapshot = Some(s.clone());
                    vec![Change::Overview]
                }
                None => vec![],
            },
            Some("chat") => match v.get("chat") {
                Some(c) => match c.get("key").and_then(Value::as_str) {
                    Some(k) => {
                        let key = k.to_string();
                        let fingerprint = hash_chat_value(c);
                        let unchanged = self.chat_fingerprints.get(&key) == Some(&fingerprint)
                            || self.chats.get(&key).is_some_and(|prev| prev == c);
                        self.chats.insert(key.clone(), c.clone());
                        if self.chat_fingerprints.len() >= CHAT_FINGERPRINT_CAP
                            && !self.chat_fingerprints.contains_key(&key)
                        {
                            self.chat_fingerprints.clear();
                        }
                        self.chat_fingerprints.insert(key.clone(), fingerprint);
                        if unchanged {
                            vec![]
                        } else {
                            vec![Change::Chat(ChatKey(key))]
                        }
                    }
                    None => vec![],
                },
                None => vec![],
            },
            _ => vec![],
        }
    }

    fn known_chat(&self, key: &str) -> bool {
        let Some(s) = &self.snapshot else {
            return false;
        };
        let in_places = s
            .get("places")
            .and_then(Value::as_array)
            .map_or(false, |a| {
                a.iter().any(|p| {
                    p.get("chat").and_then(Value::as_str) == Some(key)
                        && p.pointer("/assistantTab/live")
                            .and_then(Value::as_bool)
                            .unwrap_or(true)
                })
            });
        in_places
            || s.get("tasks").and_then(Value::as_array).map_or(false, |a| {
                a.iter()
                    .any(|t| t.pointer("/agent/chat").and_then(Value::as_str) == Some(key))
            })
    }
}

#[derive(Default)]
struct Want {
    background: Vec<String>,
    priority: Vec<String>,
    offset: usize,
    dropped: Vec<ChatKey>,
}

impl Want {
    /// Priority keys first, then background keys from the rotation offset, up to the limit.
    fn keys(&mut self) -> Vec<String> {
        let mut out: Vec<String> = self.priority.clone();
        let room = WATCH_LIMIT.saturating_sub(out.len());
        let n = self.background.len();
        let mut taken = 0;
        let mut dropped = vec![];
        for i in 0..n {
            let k = &self.background[(self.offset + i) % n];
            if out.contains(k) {
                continue;
            }
            if taken < room {
                out.push(k.clone());
                taken += 1;
            } else {
                dropped.push(ChatKey(k.clone()));
            }
        }
        self.dropped = dropped;
        out
    }
}

pub struct HerdrService {
    owner: OwnerId,
    shared: Arc<Mutex<Shared>>,
    actions: Arc<dyn Actions>,
    want: Mutex<Want>,
    want_tx: watch::Sender<Vec<String>>,
    tx: broadcast::Sender<Change>,
    frame: Arc<Notify>,
    live: bool,
}

impl std::fmt::Debug for HerdrService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HerdrService")
            .field("owner", &self.owner)
            .field("live", &self.live)
            .finish()
    }
}

impl HerdrService {
    /// Opens the one socket and waits for the first snapshot.
    pub async fn connect(cfg: HerdrConfig, owner: OwnerId) -> Result<Self, BackendError> {
        let raw = tokio::fs::read_to_string(&cfg.token_file)
            .await
            .map_err(|_| BackendError::Refused("the service token file cannot be read".into()))?;
        let token = Token::new(raw.trim());
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or(BackendError::NotLinked)?;
        let shared = Arc::new(Mutex::new(Shared::new(home)));
        let (tx, _) = broadcast::channel(1024);
        let (want_tx, want_rx) = watch::channel(Vec::<String>::new());
        let frame = Arc::new(Notify::new());
        tokio::spawn(socket::run(socket::Link {
            port: cfg.port,
            token: token.clone(),
            shared: shared.clone(),
            tx: tx.clone(),
            want: want_rx,
            frame: frame.clone(),
        }));
        let svc = HerdrService {
            owner,
            shared,
            actions: Arc::new(actions::HttpActions {
                port: cfg.port,
                token,
            }),
            want: Mutex::new(Want::default()),
            want_tx,
            tx,
            frame,
            live: true,
        };
        svc.wait_for(|s| s.snapshot.is_some(), Duration::from_secs(15))
            .await?;
        Ok(svc)
    }

    /// A service fed by recorded frames and a stand-in for the HTTP calls. No socket.
    pub fn from_frames(
        owner: OwnerId,
        home: PathBuf,
        frames: &[String],
        actions: Arc<dyn Actions>,
    ) -> Self {
        let mut sh = Shared::new(home);
        for f in frames {
            sh.apply_frame(f);
        }
        let (tx, _) = broadcast::channel(256);
        let (want_tx, _rx) = watch::channel(Vec::new());
        HerdrService {
            owner,
            shared: Arc::new(Mutex::new(sh)),
            actions,
            want: Mutex::new(Want::default()),
            want_tx,
            tx,
            frame: Arc::new(Notify::new()),
            live: false,
        }
    }

    /// Background keys the last `watch` could not fit under the service's limit.
    pub fn dropped(&self) -> Vec<ChatKey> {
        self.want.lock().unwrap().dropped.clone()
    }

    /// The keys currently asked of the service.
    pub fn watching(&self) -> Vec<String> {
        self.want_tx.borrow().clone()
    }

    /// Advances the background window so every background chat gets a turn.
    pub fn rotate(&self) {
        let mut w = self.want.lock().unwrap();
        let step = WATCH_LIMIT.saturating_sub(w.priority.len()).max(1);
        if !w.background.is_empty() {
            w.offset = (w.offset + step) % w.background.len();
        }
        self.push_want(&mut w);
    }

    fn push_want(&self, w: &mut Want) {
        let keys = w.keys();
        let mut sh = self.shared.lock().unwrap();
        sh.chats.retain(|k, _| keys.contains(k));
        drop(sh);
        if *self.want_tx.borrow() != keys {
            self.want_tx.send_replace(keys);
        }
    }

    async fn wait_for(
        &self,
        ok: impl Fn(&Shared) -> bool,
        limit: Duration,
    ) -> Result<(), BackendError> {
        let deadline = tokio::time::Instant::now() + limit;
        loop {
            let notified = self.frame.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if ok(&self.shared.lock().unwrap()) {
                return Ok(());
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return Err(BackendError::Down);
            }
        }
    }

    fn check(&self, owner: &OwnerId) -> Result<(), BackendError> {
        if *owner != self.owner {
            return Err(BackendError::WrongOwner);
        }
        match self.health_now() {
            Health::Up { .. } => Ok(()),
            Health::Down { .. } => Err(BackendError::Down),
            Health::WrongVersion { found } => Err(BackendError::WrongVersion(found)),
        }
    }

    fn health_now(&self) -> Health {
        let sh = self.shared.lock().unwrap();
        if !sh.up && self.live {
            return Health::Down {
                since: sh.down_since,
            };
        }
        match sh.version.as_deref() {
            Some(v) if v.split('.').next() == Some(SUPPORTED_MAJOR) => Health::Up {
                version: v.to_string(),
            },
            Some(v) => Health::WrongVersion {
                found: v.to_string(),
            },
            None => Health::Down {
                since: sh.down_since,
            },
        }
    }
}

#[async_trait::async_trait]
impl AgentBackend for HerdrService {
    async fn health(&self) -> Health {
        self.health_now()
    }

    async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError> {
        self.check(owner)?;
        let sh = self.shared.lock().unwrap();
        let snap = sh.snapshot.as_ref().ok_or(BackendError::Down)?;
        snapshot::parse_snapshot(snap, &sh.home)
    }

    async fn chat(&self, owner: &OwnerId, key: &ChatKey) -> Result<Chat, BackendError> {
        self.check(owner)?;
        {
            let sh = self.shared.lock().unwrap();
            if !sh.known_chat(&key.0) {
                return Err(BackendError::NotFound);
            }
            if let Some(c) = sh.chats.get(&key.0) {
                return chat::parse_chat(c);
            }
        }
        if !self.live {
            return Err(BackendError::NotFound);
        }
        {
            let mut w = self.want.lock().unwrap();
            if !w.priority.contains(&key.0) {
                w.priority.push(key.0.clone());
                if w.priority.len() > PRIORITY_KEEP {
                    w.priority.remove(0);
                }
            }
            self.push_want(&mut w);
        }
        let k = key.0.clone();
        self.wait_for(move |s| s.chats.contains_key(&k), Duration::from_secs(10))
            .await?;
        let sh = self.shared.lock().unwrap();
        chat::parse_chat(sh.chats.get(&key.0).ok_or(BackendError::NotFound)?)
    }

    async fn watch(&self, owner: &OwnerId, keys: &[ChatKey]) -> Result<(), BackendError> {
        self.check(owner)?;
        let mut w = self.want.lock().unwrap();
        w.background = keys.iter().map(|k| k.0.clone()).collect();
        w.offset = 0;
        self.push_want(&mut w);
        Ok(())
    }

    fn changes(&self) -> broadcast::Receiver<Change> {
        self.tx.subscribe()
    }

    async fn send(&self, owner: &OwnerId, key: &ChatKey, text: &str) -> Result<(), BackendError> {
        self.check(owner)?;
        if !self.shared.lock().unwrap().known_chat(&key.0) {
            return Err(BackendError::NotFound);
        }
        self.actions
            .action(serde_json::json!({ "type": "send", "chat": key.0, "text": text }))
            .await
            .map(|_| ())
    }

    async fn accept(
        &self,
        owner: &OwnerId,
        task: &str,
        comment: Option<&str>,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        let ov = self.overview(owner).await?;
        match ov.tasks.iter().find(|t| t.reference == task) {
            None => return Err(BackendError::NotFound),
            Some(t) if t.status != Status::Ready => {
                return Err(BackendError::Refused("task is not ready".into()))
            }
            Some(_) => {}
        }
        let mut body = serde_json::json!({ "type": "accept", "task": task });
        if let Some(c) = comment {
            body["comment"] = c.into();
        }
        self.actions.action(body).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_chat_frame_does_not_reemit_change_even_after_cache_eviction() {
        let mut sh = Shared::new(PathBuf::from("/tmp"));
        let frame =
            r#"{"type":"chat","chat":{"key":"p:alpha","messages":[{"id":"m1","text":"hi"}]}}"#;
        let first = sh.apply_frame(frame);
        assert_eq!(first.len(), 1);

        // Identical frame while cached produces no change event.
        assert!(sh.apply_frame(frame).is_empty());

        // Evict cached body (as rotation does) and re-deliver identical frame: still no storm.
        sh.chats.clear();
        assert!(sh.apply_frame(frame).is_empty());

        // Real new message produces a fresh Change::Chat.
        let updated = r#"{"type":"chat","chat":{"key":"p:alpha","messages":[{"id":"m1","text":"hi"},{"id":"m2","text":"next"}]}}"#;
        assert_eq!(sh.apply_frame(updated).len(), 1);
    }

    #[test]
    fn push_want_skips_watch_channel_signal_when_keys_are_unchanged() {
        let (want_tx, mut want_rx) = watch::channel(Vec::<String>::new());
        let (tx, _) = broadcast::channel(16);
        struct DummyActions;
        #[async_trait::async_trait]
        impl Actions for DummyActions {
            async fn action(&self, _body: Value) -> Result<Value, BackendError> {
                Ok(Value::Null)
            }
            async fn health(&self) -> Result<Value, BackendError> {
                Ok(Value::Null)
            }
        }
        let svc = HerdrService {
            owner: OwnerId(uuid::Uuid::from_u128(1)),
            shared: Arc::new(Mutex::new(Shared::new(PathBuf::from("/tmp")))),
            actions: Arc::new(DummyActions),
            want: Mutex::new(Want::default()),
            want_tx,
            tx,
            frame: Arc::new(Notify::new()),
            live: false,
        };
        let mut w = svc.want.lock().unwrap();
        w.background = vec!["p:alpha".into(), "p:beta".into()];
        svc.push_want(&mut w);
        assert!(want_rx.has_changed().unwrap());
        let _ = want_rx.borrow_and_update();

        // Calling push_want again with the exact same keys must not mark want_rx changed.
        svc.push_want(&mut w);
        assert!(!want_rx.has_changed().unwrap());
    }
}
