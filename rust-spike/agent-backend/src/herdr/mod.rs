//! The herdr service adapter. All herdr wire shapes stay inside this module, apart from the raw reads the headless probe uses.

pub mod actions;
pub mod chat;
pub mod recipe;
pub mod snapshot;
pub(crate) mod socket;

use crate::*;
use actions::Actions;
use serde_json::{json, Value};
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

/// How long to wait for the switch to show: the service reads it at least every ten seconds.
const AUTOPILOT_READ_BACK: Duration = Duration::from_secs(12);

fn url_encode_component(raw: &str) -> String {
    raw.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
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

    /// A known chat that can be read now. A stopped coordinator has no chat to wait for.
    fn readable_chat(&self, key: &str) -> bool {
        let stopped = self
            .snapshot
            .as_ref()
            .and_then(|s| s.get("places").and_then(Value::as_array))
            .is_some_and(|places| {
                places.iter().any(|p| {
                    p.get("chat").and_then(Value::as_str) == Some(key)
                        && p.pointer("/assistantTab/live").and_then(Value::as_bool) == Some(false)
                })
            });
        !stopped && self.known_chat(key)
    }

    /// A chat that can be sent to. Sending is what starts a stopped coordinator.
    fn known_chat(&self, key: &str) -> bool {
        let Some(s) = &self.snapshot else {
            return false;
        };
        let in_places = s
            .get("places")
            .and_then(Value::as_array)
            .map_or(false, |a| {
                a.iter()
                    .any(|p| p.get("chat").and_then(Value::as_str) == Some(key))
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
            actions: Arc::new(actions::HttpActions::new(cfg.port, token)),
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

    /// Applies one more recorded frame, as the socket would.
    pub fn feed_frame(&self, frame: &str) {
        self.shared.lock().unwrap().apply_frame(frame);
        self.frame.notify_waiters();
    }

    /// The last snapshot and chat frames as served, for the probe.
    pub fn raw_snapshot(&self) -> Option<Value> {
        self.shared.lock().unwrap().snapshot.clone()
    }

    pub fn raw_chat(&self, key: &str) -> Option<Value> {
        self.shared.lock().unwrap().chats.get(key).cloned()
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

    fn snapshot_overview(&self) -> Result<(Overview, Option<String>), BackendError> {
        let sh = self.shared.lock().unwrap();
        let snap = sh.snapshot.as_ref().ok_or(BackendError::Down)?;
        let local = snapshot::local_machine(snap);
        let ov = snapshot::parse_snapshot(snap, &sh.home)?;
        Ok((ov, local))
    }

    fn artifact_query(&self, id: &str, version: u32) -> Result<String, BackendError> {
        let (ov, _) = self.snapshot_overview()?;
        let art = ov
            .artifacts
            .iter()
            .find(|a| a.id == id)
            .ok_or(BackendError::NotFound)?;
        let mut q = format!("v={version}");
        if let Some(m) = art.machine.as_deref().filter(|m| !m.is_empty()) {
            q.push_str("&on=");
            q.push_str(&url_encode_component(m));
        }
        Ok(q)
    }
}

#[async_trait::async_trait]
impl AgentBackend for HerdrService {
    async fn health(&self) -> Health {
        self.health_now()
    }

    async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError> {
        self.check(owner)?;
        let (ov, _) = self.snapshot_overview()?;
        Ok(ov)
    }

    async fn chat(&self, owner: &OwnerId, key: &ChatKey) -> Result<Chat, BackendError> {
        self.check(owner)?;
        {
            let sh = self.shared.lock().unwrap();
            if !sh.readable_chat(&key.0) {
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

    async fn keep_open(&self, owner: &OwnerId, key: &ChatKey) -> Result<(), BackendError> {
        self.check(owner)?;
        if !self.shared.lock().unwrap().readable_chat(&key.0) {
            return Err(BackendError::NotFound);
        }
        let mut w = self.want.lock().unwrap();
        let held = w.priority.iter().position(|k| *k == key.0);
        if let Some(i) = held {
            w.priority.remove(i);
        }
        w.priority.push(key.0.clone());
        if w.priority.len() > PRIORITY_KEEP {
            w.priority.remove(0);
        }
        if held.is_none() {
            self.push_want(&mut w);
        }
        Ok(())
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
        self.send_with_options(owner, key, text, SendOptions { hold: false })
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
        let mut body = json!({ "type": "accept", "task": task });
        if let Some(c) = comment {
            body["comment"] = c.into();
        }
        self.actions.action(body).await.map(|_| ())
    }

    async fn applies_routing_plan(&self) -> bool {
        self.actions
            .health()
            .await
            .is_ok_and(|h| h.get("taskRouting").and_then(Value::as_bool) == Some(true))
    }

    async fn task_show(&self, owner: &OwnerId, task: &str) -> Result<TaskDetail, BackendError> {
        self.check(owner)?;
        let (ov, _) = self.snapshot_overview()?;
        let mut found = ov
            .tasks
            .into_iter()
            .find(|t| t.reference == task)
            .ok_or(BackendError::NotFound)?;
        let v = self
            .actions
            .action(json!({ "type": "task-show", "task": task }))
            .await?;
        if let Some(title) = v
            .get("title")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            found.title = title.to_string();
        }
        let brief = v
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let held = v.get("held").and_then(Value::as_bool).unwrap_or(false);
        let notes = v
            .get("notes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|n| TaskNote {
                        at: n.get("at").and_then(snapshot::time_ms),
                        author: n.get("by").and_then(Value::as_str).map(String::from),
                        text: n
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(TaskDetail {
            task: found,
            brief,
            held,
            notes,
        })
    }

    async fn task_add(
        &self,
        owner: &OwnerId,
        space: &SpaceId,
        new: NewTask,
    ) -> Result<String, BackendError> {
        self.check(owner)?;
        if new.title.trim().is_empty() {
            return Err(BackendError::Refused("task title is required".into()));
        }
        if new.title.chars().count() > MAX_TITLE_CHARS {
            return Err(BackendError::Refused(format!(
                "task title must be at most {MAX_TITLE_CHARS} characters"
            )));
        }
        if new.brief.chars().count() > MAX_TEXT_CHARS {
            return Err(BackendError::Refused(format!(
                "task brief must be at most {MAX_TEXT_CHARS} characters"
            )));
        }
        let (ov, _) = self.snapshot_overview()?;
        if !ov.spaces.iter().any(|s| s.id == *space) {
            return Err(BackendError::NotFound);
        }
        let mut body = json!({
            "type": "task-add",
            "place": space.0,
            "title": new.title,
            "prompt": new.brief,
        });
        if let Some(plan) = &new.routing {
            body["agent"] = plan.agent_kind.clone().into();
            body["model"] = plan.provider_model_id.clone().into();
            if let Some(effort) = &plan.effort {
                body["effort"] = effort.clone().into();
            }
            if let Some(reviewer) = &plan.reviewer {
                body["reviewer"] = reviewer.agent_kind.clone().into();
                body["reviewerModel"] = reviewer.provider_model_id.clone().into();
                if let Some(effort) = &reviewer.effort {
                    body["reviewerEffort"] = effort.clone().into();
                }
            }
        }
        let v = self.actions.action(body).await?;
        let raw_ref = v
            .get("ref")
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty())
            .ok_or(BackendError::Uncertain)?;
        if let Some((machine, _)) = space.0.split_once('/') {
            if !raw_ref.contains(':') {
                return Ok(format!("{machine}:{raw_ref}"));
            }
        }
        Ok(raw_ref.to_string())
    }

    async fn task_mutate(
        &self,
        owner: &OwnerId,
        task: &str,
        change: TaskChange,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        let (ov, _) = self.snapshot_overview()?;
        let found = ov
            .tasks
            .iter()
            .find(|t| t.reference == task)
            .ok_or(BackendError::NotFound)?;
        let body = match change {
            TaskChange::Hold => json!({ "type": "task-hold", "task": task, "on": true }),
            TaskChange::Release => json!({ "type": "task-hold", "task": task, "on": false }),
            TaskChange::Move(pos) => {
                if found.status != Status::ToDo {
                    return Err(BackendError::Refused(
                        "only To do tasks can be reordered".into(),
                    ));
                }
                let to = match pos {
                    Position::First => json!("first"),
                    Position::Last => json!("last"),
                    Position::Place(n) => {
                        if n == 0 {
                            return Err(BackendError::Refused("place must be at least 1".into()));
                        }
                        json!(n)
                    }
                };
                json!({ "type": "task-move", "task": task, "to": to })
            }
            TaskChange::Comment(text) => {
                if found.status != Status::Ready {
                    return Err(BackendError::Refused(
                        "only Ready tasks can be commented on".into(),
                    ));
                }
                if text.trim().is_empty() {
                    return Err(BackendError::Refused("comment text is required".into()));
                }
                if text.chars().count() > MAX_TEXT_CHARS {
                    return Err(BackendError::Refused(format!(
                        "comment must be at most {MAX_TEXT_CHARS} characters"
                    )));
                }
                json!({ "type": "task-comment", "task": task, "text": text })
            }
            TaskChange::Note(text) => {
                if text.trim().is_empty() {
                    return Err(BackendError::Refused("note text is required".into()));
                }
                if text.chars().count() > MAX_NOTE_CHARS {
                    return Err(BackendError::Refused(format!(
                        "note must be at most {MAX_NOTE_CHARS} characters"
                    )));
                }
                json!({ "type": "task-note", "task": task, "text": text })
            }
            TaskChange::SendBack(text) => {
                if found.status != Status::Ready {
                    return Err(BackendError::Refused(
                        "only Ready tasks can be sent back".into(),
                    ));
                }
                if text.chars().count() > MAX_TEXT_CHARS {
                    return Err(BackendError::Refused(format!(
                        "send-back text must be at most {MAX_TEXT_CHARS} characters"
                    )));
                }
                json!({ "type": "task-reject", "task": task, "text": text })
            }
            TaskChange::Edit(brief) => {
                if brief.trim().is_empty() {
                    return Err(BackendError::Refused("task brief is required".into()));
                }
                if brief.chars().count() > MAX_TEXT_CHARS {
                    return Err(BackendError::Refused(format!(
                        "task brief must be at most {MAX_TEXT_CHARS} characters"
                    )));
                }
                json!({ "type": "task-edit", "task": task, "text": brief })
            }
            TaskChange::Resume => {
                json!({ "type": "task-resume", "chat": format!("{task}/worker") })
            }
            TaskChange::Close => {
                json!({ "type": "close", "chat": format!("{task}/worker") })
            }
        };
        self.actions.action(body).await.map(|_| ())
    }

    async fn task_evidence(
        &self,
        owner: &OwnerId,
        task: &str,
    ) -> Result<TaskEvidence, BackendError> {
        self.check(owner)?;
        let (ov, _) = self.snapshot_overview()?;
        if !ov.tasks.iter().any(|t| t.reference == task) {
            return Err(BackendError::NotFound);
        }
        let v = self
            .actions
            .action(json!({ "type": "evidence", "task": task }))
            .await?;
        let ev = v.get("evidence").unwrap_or(&v);
        // Only summary, details, and proof artifact id cross the seam; folder paths and agent
        // command lines are dropped here.
        let summary = ev
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let details = ev
            .get("details")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let proof = ev
            .get("proof")
            .and_then(|p| p.as_str().or_else(|| p.get("id").and_then(Value::as_str)))
            .filter(|s| !s.is_empty())
            .map(String::from);
        Ok(TaskEvidence {
            summary,
            details,
            proof,
        })
    }

    async fn stop(&self, owner: &OwnerId, chat: &ChatKey) -> Result<(), BackendError> {
        self.check(owner)?;
        if !self.shared.lock().unwrap().known_chat(&chat.0) {
            return Err(BackendError::NotFound);
        }
        self.actions
            .action(json!({ "type": "stop", "chat": chat.0 }))
            .await
            .map(|_| ())
    }

    async fn send_with_options(
        &self,
        owner: &OwnerId,
        chat: &ChatKey,
        text: &str,
        options: SendOptions,
    ) -> Result<SendOutcome, BackendError> {
        self.check(owner)?;
        if !self.shared.lock().unwrap().known_chat(&chat.0) {
            return Err(BackendError::NotFound);
        }
        let mut body = json!({ "type": "send", "chat": chat.0, "text": text });
        if options.hold {
            body["hold"] = json!(true);
        }
        let v = self.actions.action(body).await?;
        if v.get("waiting").and_then(Value::as_bool) == Some(true) {
            Ok(SendOutcome::Waiting)
        } else {
            Ok(SendOutcome::Sent)
        }
    }

    async fn asks(&self, owner: &OwnerId) -> Result<Vec<Ask>, BackendError> {
        self.check(owner)?;
        let sh = self.shared.lock().unwrap();
        let snap = sh.snapshot.as_ref().ok_or(BackendError::Down)?;
        Ok(snapshot::parse_asks(snap))
    }

    async fn answer_ask(
        &self,
        owner: &OwnerId,
        ask: &str,
        answer: AskAnswer,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        let (target, snap) = {
            let sh = self.shared.lock().unwrap();
            let snap = sh.snapshot.clone().ok_or(BackendError::Down)?;
            let target = snapshot::parse_asks(&snap)
                .into_iter()
                .find(|a| a.id == ask)
                .ok_or(BackendError::NotFound)?;
            (target, snap)
        };
        validate_ask_answer(&target, &answer)?;
        // Send the position of the offered choice, so a changed card is refused and not guessed.
        let offered = |label: &str| {
            snapshot::offered_position(&snap, ask, label)
                .ok_or_else(|| BackendError::Refused("choice was not offered".into()))
        };

        // The service approves whatever sits first, whatever its label says.
        let approving = match target.kind {
            AskKind::Permission => Some("Allow"),
            AskKind::Plan => Some("Approve"),
            _ => None,
        };
        if let Some(label) = approving {
            if offered(label)? != 0 {
                return Err(BackendError::Refused(
                    "the choices are in an unexpected order".into(),
                ));
            }
        }

        let body = match answer {
            AskAnswer::Allow => {
                json!({ "type": "answer", "question": ask, "choice": offered("Allow")? })
            }
            AskAnswer::AlwaysAllow => {
                return Err(BackendError::Refused(
                    "always allow needs Drive access".into(),
                ));
            }
            AskAnswer::ApprovePlan => {
                json!({ "type": "answer", "question": ask, "choice": offered("Approve")? })
            }
            AskAnswer::Deny => {
                json!({ "type": "answer", "question": ask, "choice": offered("Deny")? })
            }
            AskAnswer::KeepPlanning(note) => {
                json!({ "type": "answer", "question": ask, "choice": offered("Keep planning")?, "note": note })
            }
            AskAnswer::Answers(answers) => {
                if target.questions.len() == 1 {
                    match &answers[0] {
                        QuestionAnswer::Picked(indices) => {
                            json!({ "type": "answer", "question": ask, "choices": indices })
                        }
                        QuestionAnswer::Typed(text) => {
                            json!({ "type": "answer", "question": ask, "other": text })
                        }
                    }
                } else {
                    let mapped: Vec<String> = target
                        .questions
                        .iter()
                        .zip(answers.iter())
                        .map(|(q, a)| match a {
                            QuestionAnswer::Picked(indices) => indices
                                .iter()
                                .map(|&i| q.choices[i].as_str())
                                .collect::<Vec<_>>()
                                .join(", "),
                            QuestionAnswer::Typed(text) => text.trim().to_string(),
                        })
                        .collect();
                    json!({ "type": "answer", "question": ask, "answers": mapped })
                }
            }
        };
        match self.actions.action(body).await {
            Err(BackendError::Refused(why)) if why.contains("already answered or closed") => {
                Err(BackendError::NotFound)
            }
            other => other.map(|_| ()),
        }
    }

    async fn set_autopilot(
        &self,
        owner: &OwnerId,
        space: &SpaceId,
        on: bool,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        let (ov, local) = self.snapshot_overview()?;
        let found = ov
            .spaces
            .iter()
            .find(|s| s.id == *space)
            .ok_or(BackendError::NotFound)?;
        if local.as_deref() != Some(found.machine.as_str()) {
            return Err(BackendError::Refused(AUTOPILOT_OTHER_MACHINE.into()));
        }
        let mode = if on { "autopilot" } else { "regular" };
        self.actions
            .action(json!({ "type": "mode", "place": space.0, "mode": mode }))
            .await?;
        // The service reads the switch back later, so an early overview still shows the old value.
        let shows_it = |sh: &Shared| {
            sh.snapshot
                .as_ref()
                .and_then(|snap| snapshot::parse_snapshot(snap, &sh.home).ok())
                .is_some_and(|ov| {
                    ov.spaces
                        .iter()
                        .any(|s| s.id == *space && s.autopilot == on)
                })
        };
        // The change is made either way, so a slow read back is not a failure.
        let _ = self.wait_for(shows_it, AUTOPILOT_READ_BACK).await;
        Ok(())
    }

    async fn artifact_get(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
    ) -> Result<Recipe, BackendError> {
        self.check(owner)?;
        validate_artifact_id(id)?;
        if version == 0 {
            return Err(BackendError::Refused("invalid artifact version".into()));
        }
        let query = self.artifact_query(id, version)?;
        let path = format!("/api/artifacts/{id}/recipe?{query}");
        let v = self.actions.get_json(&path).await?;
        recipe::parse_recipe(&v)
    }

    async fn artifact_file(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
        name: &str,
    ) -> Result<ArtifactFile, BackendError> {
        self.check(owner)?;
        validate_artifact_id(id)?;
        if version == 0 {
            return Err(BackendError::Refused("invalid artifact version".into()));
        }
        validate_artifact_filename(name)?;
        let query = self.artifact_query(id, version)?;
        let encoded_name = url_encode_component(name);
        let path = format!("/api/artifacts/{id}/file/{encoded_name}?{query}");
        let stream = self.actions.get_stream(&path).await?;
        tokio::time::timeout(self.actions.reply_timeout(), sniff_artifact_stream(stream))
            .await
            .map_err(|_| BackendError::Uncertain)?
    }

    async fn artifact_reply(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
        text: &str,
        block: Option<&str>,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        validate_artifact_id(id)?;
        if version == 0 {
            return Err(BackendError::Refused("invalid artifact version".into()));
        }
        if text.trim().is_empty() {
            return Err(BackendError::Refused("reply text is required".into()));
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(BackendError::Refused(format!(
                "reply must be at most {MAX_TEXT_CHARS} characters"
            )));
        }
        let (ov, _) = self.snapshot_overview()?;
        if !ov.artifacts.iter().any(|a| a.id == id) {
            return Err(BackendError::NotFound);
        }
        let mut body = json!({
            "type": "artifact-say",
            "artifact": id,
            "v": version,
            "text": text,
        });
        if let Some(b) = block {
            body["target"] = json!(b);
        }
        self.actions.action(body).await.map(|_| ())
    }

    async fn task_delete(&self, owner: &OwnerId, task: &str) -> Result<(), BackendError> {
        self.check(owner)?;
        let (ov, _) = self.snapshot_overview()?;
        if !ov.tasks.iter().any(|t| t.reference == task) {
            return Err(BackendError::NotFound);
        }
        self.actions
            .action(json!({ "type": "delete", "chat": format!("{task}/worker") }))
            .await?;
        // Check after: read the task again; if it is still there, the delete failed.
        match self
            .actions
            .action(json!({ "type": "task-show", "task": task }))
            .await
        {
            Ok(_) => Err(BackendError::Refused("task was not deleted".into())),
            Err(BackendError::NotFound) => Ok(()),
            Err(BackendError::Refused(why)) => {
                let low = why.to_ascii_lowercase();
                if low.contains("isn't here")
                    || low.contains("no task")
                    || low.contains("not found")
                {
                    Ok(())
                } else {
                    Err(BackendError::Uncertain)
                }
            }
            Err(_) => Err(BackendError::Uncertain),
        }
    }

    async fn artifact_delete(&self, owner: &OwnerId, id: &str) -> Result<(), BackendError> {
        self.check(owner)?;
        validate_artifact_id(id)?;
        let (ov, local) = self.snapshot_overview()?;
        let mut listed = ov.artifacts.iter().filter(|a| a.id == id);
        let art = match (listed.next(), listed.next()) {
            (Some(a), None) => a,
            _ => return Err(BackendError::NotFound),
        };
        if let Some(m) = art.machine.as_deref().filter(|m| !m.is_empty()) {
            if local.as_deref() != Some(m) {
                return Err(BackendError::Refused(
                    "artifact can only be deleted on its own machine".into(),
                ));
            }
        }
        let query = self.artifact_query(id, art.version)?;
        let path = format!("/api/artifacts/{id}/recipe?{query}");
        self.actions
            .action(json!({ "type": "artifact-delete", "artifact": id }))
            .await?;
        // Check after: read the artifact again; if it is still there, the delete failed.
        match self.actions.get_json(&path).await {
            Ok(_) => return Err(BackendError::Refused("artifact was not deleted".into())),
            Err(BackendError::NotFound) => {}
            Err(_) => return Err(BackendError::Uncertain),
        }
        if self.live {
            let gone = |sh: &Shared| {
                sh.snapshot
                    .as_ref()
                    .and_then(|snap| snapshot::parse_snapshot(snap, &sh.home).ok())
                    .is_some_and(|ov| ov.artifacts.iter().all(|a| a.id != id))
            };
            self.wait_for(gone, AUTOPILOT_READ_BACK)
                .await
                .map_err(|_| BackendError::Refused("artifact was not deleted".into()))?;
        }
        Ok(())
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

    fn delete_test_frames() -> Vec<String> {
        vec![
            r#"{"type":"hello","version":"3.1.2"}"#.to_string(),
            json!({
                "type": "snapshot",
                "snapshot": {
                    "machines": [{"id": "local", "label": "Local", "online": true}],
                    "localMachine": "local",
                    "places": [{"id": "alpha", "name": "Alpha", "machine": "local", "chat": "p:alpha"}],
                    "tasks": [{
                        "id": "AL-1",
                        "name": "Scratch task",
                        "place": "alpha",
                        "status": "todo",
                        "agent": {"chat": "AL-1/worker", "live": false}
                    }],
                    "artifacts": [{
                        "id": "art-1",
                        "title": "Scratch artifact",
                        "place": "alpha",
                        "at": 1700000000000u64,
                        "by": "agent",
                        "v": 2
                    }]
                }
            })
            .to_string(),
        ]
    }

    /// Spec §9.2 Test 19: the service drops the connection after receiving a delete.
    /// It receives exactly one delete request and the adapter returns `Uncertain` (504).
    #[tokio::test]
    async fn test_19_dropped_connection_on_delete_sends_once_and_returns_uncertain() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::AsyncReadExt;
        use tokio::net::TcpListener;

        for is_task in [true, false] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let hits = Arc::new(AtomicUsize::new(0));
            let hits_srv = hits.clone();
            let srv = tokio::spawn(async move {
                while let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    hits_srv.fetch_add(1, Ordering::SeqCst);
                    // Drop the socket immediately without sending a reply.
                    drop(sock);
                }
            });

            let owner = OwnerId(uuid::Uuid::from_u128(1));
            let http = Arc::new(actions::HttpActions::with_timeouts(
                port,
                Token::new("tok"),
                Duration::from_secs(2),
                Duration::from_secs(2),
            ));
            let svc = HerdrService::from_frames(
                owner,
                PathBuf::from("/tmp"),
                &delete_test_frames(),
                http,
            );
            let res = if is_task {
                svc.task_delete(&owner, "AL-1").await
            } else {
                svc.artifact_delete(&owner, "art-1").await
            };
            srv.abort();
            assert_eq!(res, Err(BackendError::Uncertain));
            assert_eq!(hits.load(Ordering::SeqCst), 1, "delete must never retry");
        }
    }

    /// Spec §9.2 Test 20: a fake service that says ok but keeps the item is reported as failed.
    #[tokio::test]
    async fn test_20_fake_service_that_says_ok_but_keeps_item_fails_read_after_delete() {
        use std::sync::atomic::{AtomicBool, Ordering};

        struct StubbornService {
            keep_item: bool,
            deleted: AtomicBool,
            task_show_transient_err: bool,
        }
        #[async_trait::async_trait]
        impl Actions for StubbornService {
            async fn action(&self, body: Value) -> Result<Value, BackendError> {
                match body.get("type").and_then(Value::as_str) {
                    Some("delete") | Some("artifact-delete") => {
                        self.deleted.store(true, Ordering::SeqCst);
                        Ok(json!({ "ok": true }))
                    }
                    Some("task-show") => {
                        if self.task_show_transient_err {
                            Err(BackendError::Refused("internal server error".into()))
                        } else if self.keep_item || !self.deleted.load(Ordering::SeqCst) {
                            Ok(json!({ "title": "Still here", "prompt": "", "state": "todo" }))
                        } else {
                            Err(BackendError::Refused("No task AL-1".into()))
                        }
                    }
                    _ => Err(BackendError::NotFound),
                }
            }
            async fn health(&self) -> Result<Value, BackendError> {
                Ok(json!({ "ok": true }))
            }
            async fn get_json(&self, _path: &str) -> Result<Value, BackendError> {
                if self.keep_item || !self.deleted.load(Ordering::SeqCst) {
                    Ok(json!({ "recipe": 1, "blocks": [] }))
                } else {
                    Err(BackendError::NotFound)
                }
            }
        }

        let owner = OwnerId(uuid::Uuid::from_u128(1));
        let stubborn = HerdrService::from_frames(
            owner,
            PathBuf::from("/tmp"),
            &delete_test_frames(),
            Arc::new(StubbornService {
                keep_item: true,
                deleted: AtomicBool::new(false),
                task_show_transient_err: false,
            }),
        );
        assert!(matches!(
            stubborn.task_delete(&owner, "AL-1").await,
            Err(BackendError::Refused(_))
        ));
        assert!(matches!(
            stubborn.artifact_delete(&owner, "art-1").await,
            Err(BackendError::Refused(_))
        ));

        // Transient error during read-after-delete must return Uncertain, not Ok.
        let transient = HerdrService::from_frames(
            owner,
            PathBuf::from("/tmp"),
            &delete_test_frames(),
            Arc::new(StubbornService {
                keep_item: false,
                deleted: AtomicBool::new(false),
                task_show_transient_err: true,
            }),
        );
        assert_eq!(
            transient.task_delete(&owner, "AL-1").await,
            Err(BackendError::Uncertain)
        );

        let honest = HerdrService::from_frames(
            owner,
            PathBuf::from("/tmp"),
            &delete_test_frames(),
            Arc::new(StubbornService {
                keep_item: false,
                deleted: AtomicBool::new(false),
                task_show_transient_err: false,
            }),
        );
        honest.task_delete(&owner, "AL-1").await.unwrap();
        honest.artifact_delete(&owner, "art-1").await.unwrap();
    }
}
