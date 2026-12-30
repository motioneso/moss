//! Server-held agent backend slot (`Option<Arc<dyn AgentBackend>>`), held inside
//! `ServerModules` beside the IMAP idle manager and shared with the agent routes and P4/P7
//! host jobs.
//!
//! When a link already exists at server start, connects in the background (with a brief
//! initial wait so healthy local herdr is ready before the first request) and retries with
//! backoff if herdr is down. Once connected (at startup, after retry, or via `POST
//! /api/agents/link`), the background keeper watches coordinator and open-task chats and
//! enqueues `agents.keep-chat` at most once every two seconds per chat.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use moss_agent_backend::herdr::{HerdrConfig, HerdrService, WATCH_LIMIT};
use moss_agent_backend::{
    AgentBackend, BackendError, Change, ChatKey, CoordinatorStatus, Health, OwnerId, Status,
};
use moss_chat_store::agents::{self, NewAgentThread, ThreadKind};
use moss_host_jobs::agents_keep::{enqueue_keep_chat, AgentsBackendPort};
use moss_platform_jobs::Queue;
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database};
use tokio::sync::{broadcast, watch, RwLock};
use tokio::time::Instant;
use uuid::Uuid;

const STARTUP_CONNECT_WAIT: Duration = Duration::from_secs(2);
const RETRY_INITIAL: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(30);
const ROTATE_INTERVAL: Duration = Duration::from_secs(30);
const STOP_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Minimum spacing between `agents.keep-chat` enqueues for the same chat key (plan P4).
pub const CHAT_KEEP_THROTTLE: Duration = Duration::from_secs(2);

/// Factory seam for opening an [`AgentBackend`]. Production uses [`HerdrConnector`]; tests
/// plug in `FakeBackend`.
#[async_trait::async_trait]
pub trait BackendConnector: Send + Sync {
    async fn connect(&self, owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError>;
}

pub struct HerdrConnector;

#[async_trait::async_trait]
impl BackendConnector for HerdrConnector {
    async fn connect(&self, owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
        let cfg = HerdrConfig::from_herdr_defaults()?;
        let svc = HerdrService::connect(cfg, owner).await?;
        Ok(Arc::new(svc))
    }
}

/// Shared holder for the server's single `Option<Arc<dyn AgentBackend>>`.
#[derive(Clone)]
pub struct AgentBackendHolder {
    inner: Arc<RwLock<Option<Arc<dyn AgentBackend>>>>,
    down_since: Arc<Mutex<Option<SystemTime>>>,
    generation: Arc<watch::Sender<u64>>,
    connector: Arc<dyn BackendConnector>,
}

#[async_trait::async_trait]
impl AgentsBackendPort for AgentBackendHolder {
    async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
        self.get().await
    }
}

impl AgentBackendHolder {
    pub fn herdr() -> Self {
        Self::with_connector(Arc::new(HerdrConnector))
    }

    pub fn with_connector(connector: Arc<dyn BackendConnector>) -> Self {
        let (generation, _rx) = watch::channel(0u64);
        Self {
            inner: Arc::new(RwLock::new(None)),
            down_since: Arc::new(Mutex::new(None)),
            generation: Arc::new(generation),
            connector,
        }
    }

    /// Returns the currently held backend, if connected.
    pub async fn get(&self) -> Option<Arc<dyn AgentBackend>> {
        self.inner.read().await.clone()
    }

    /// Installs a connected backend into the holder and wakes any background watcher.
    pub async fn set(&self, backend: Arc<dyn AgentBackend>) {
        *self.inner.write().await = Some(backend);
        *self.down_since.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.generation.send_modify(|g| *g = g.wrapping_add(1));
    }

    /// Subscribes to backend replacement / reconnect notifications.
    pub fn subscribe_generation(&self) -> watch::Receiver<u64> {
        self.generation.subscribe()
    }

    /// Connects a new backend for `owner` without installing it yet.
    pub async fn connect_for(&self, owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
        self.connector.connect(owner).await
    }

    /// Reports health when a link record exists in Postgres.
    pub async fn health_when_linked(&self) -> Health {
        if let Some(backend) = self.get().await {
            return backend.health().await;
        }
        let since = self
            .down_since
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unwrap_or_else(SystemTime::now);
        Health::Down { since }
    }

    /// Reads `app.agent_link_owner()` at startup and connects when a link exists.
    /// Never blocks server startup for long and never crashes startup when herdr is down.
    pub async fn connect_on_startup(&self, database: Database, stop: Arc<AtomicBool>) {
        let owner = match lookup_link_owner(&database).await {
            Ok(Some(owner)) => owner,
            Ok(None) => return,
            Err(()) => {
                safety_core::diag::step("agents", "startup_link_lookup_failed");
                return;
            }
        };

        let first =
            tokio::time::timeout(STARTUP_CONNECT_WAIT, self.connector.connect(OwnerId(owner)))
                .await;
        if let Ok(Ok(backend)) = first {
            self.set(backend).await;
            safety_core::diag::step("agents", "connected_at_startup");
            return;
        }

        {
            let mut down = self.down_since.lock().unwrap_or_else(|e| e.into_inner());
            if down.is_none() {
                *down = Some(SystemTime::now());
            }
        }
        safety_core::diag::step("agents", "startup_connect_retrying");

        let holder = self.clone();
        tokio::spawn(async move {
            let mut wait = RETRY_INITIAL;
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(wait).await;
                if stop.load(Ordering::Relaxed) || holder.get().await.is_some() {
                    return;
                }
                let current_owner = match lookup_link_owner(&database).await {
                    Ok(Some(id)) => id,
                    Ok(None) => return,
                    Err(()) => {
                        wait = (wait * 2).min(RETRY_MAX);
                        continue;
                    }
                };
                if let Ok(backend) = holder.connector.connect(OwnerId(current_owner)).await {
                    holder.set(backend).await;
                    safety_core::diag::step("agents", "connected_after_retry");
                    return;
                }
                wait = (wait * 2).min(RETRY_MAX);
            }
        });
    }

    /// Spawns the background watcher that subscribes to backend change notices, watches every
    /// coordinator and open-task chat (rotating when over the 40-key service limit), and
    /// enqueues `agents.keep-chat` at most once every two seconds per chat.
    pub fn start_chat_keeper(&self, database: Database, queue: Arc<Queue>, stop: Arc<AtomicBool>) {
        let holder = self.clone();
        let mut gen_rx = self.generation.subscribe();
        tokio::spawn(async move {
            while !stop.load(Ordering::Relaxed) {
                let Some(backend) = holder.get().await else {
                    let changed = tokio::time::timeout(STOP_POLL_INTERVAL, gen_rx.changed()).await;
                    if let Ok(Err(_)) = changed {
                        return;
                    }
                    continue;
                };
                let Ok(Some(owner)) = lookup_link_owner(&database).await else {
                    tokio::time::sleep(STOP_POLL_INTERVAL).await;
                    continue;
                };
                run_keeper_session(backend, owner, &database, &queue, &mut gen_rx, &stop).await;
            }
        });
    }
}

#[derive(Clone, Debug)]
struct ChatMeta {
    chat_key: String,
    space_id: String,
    task_ref: Option<String>,
    kind: ThreadKind,
    title: String,
}

/// Per-chat-key coalescing throttle: enforces at most one enqueue per `window` (2 seconds) for
/// each chat while scheduling a trailing flush so final settled messages are never lost.
pub(crate) struct ChatThrottle {
    last_enqueued: HashMap<String, Instant>,
    pending: HashSet<String>,
    window: Duration,
}

impl ChatThrottle {
    pub(crate) fn new(window: Duration) -> Self {
        Self {
            last_enqueued: HashMap::new(),
            pending: HashSet::new(),
            window,
        }
    }

    /// Records a change notice for `key` at `now`. Returns `true` if `key` may be enqueued
    /// immediately; returns `false` if it was coalesced for a trailing flush.
    pub(crate) fn record_notice(&mut self, key: &str, now: Instant) -> bool {
        if let Some(&last) = self.last_enqueued.get(key) {
            if now.saturating_duration_since(last) < self.window {
                self.pending.insert(key.to_owned());
                return false;
            }
        }
        self.last_enqueued.insert(key.to_owned(), now);
        self.pending.remove(key);
        true
    }

    /// Drains all pending keys whose throttle window has now elapsed at `now`.
    pub(crate) fn drain_ready(&mut self, now: Instant) -> Vec<String> {
        let ready: Vec<String> = self
            .pending
            .iter()
            .filter(|k| {
                self.last_enqueued
                    .get(*k)
                    .is_none_or(|last| now.saturating_duration_since(*last) >= self.window)
            })
            .cloned()
            .collect();
        for key in &ready {
            self.pending.remove(key);
            self.last_enqueued.insert(key.clone(), now);
        }
        // Prune expired idle entries so `last_enqueued` stays bounded.
        self.last_enqueued.retain(|k, last| {
            self.pending.contains(k) || now.saturating_duration_since(*last) < self.window
        });
        ready
    }

    /// Earliest instant at which any pending key becomes eligible to enqueue.
    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        self.pending
            .iter()
            .filter_map(|k| self.last_enqueued.get(k).map(|last| *last + self.window))
            .min()
    }
}

/// Chats the service always watches: its limit less the ten it may keep for opened chats.
const SURE_WATCH: usize = WATCH_LIMIT - 10;

/// Chats to watch, most urgent group first.
#[derive(Default)]
struct WatchTiers {
    /// A request card is open.
    pinned: Vec<ChatKey>,
    waiting: Vec<ChatKey>,
    working: Vec<ChatKey>,
    idle: Vec<ChatKey>,
}

impl WatchTiers {
    /// The keys in watch order, and how far to move `offset` at the next rotation. Only the
    /// first group that overflows the limit rotates, and open cards never do.
    fn order(self, offset: usize) -> (Vec<ChatKey>, usize) {
        let mut keys = self.pinned;
        let mut step = 0;
        for mut tier in [self.waiting, self.working, self.idle] {
            let mut seen: HashSet<ChatKey> = keys.iter().cloned().collect();
            tier.retain(|k| seen.insert(k.clone()));
            let room = SURE_WATCH.saturating_sub(keys.len());
            if step == 0 && tier.len() > room {
                step = room.max(1);
                let start = offset % tier.len().max(1);
                tier.rotate_left(start);
            }
            keys.extend(tier);
        }
        (keys, step)
    }
}

struct Watched {
    keys: Vec<ChatKey>,
    meta: HashMap<String, ChatMeta>,
    step: usize,
}

async fn sync_overview_and_watch(
    backend: &dyn AgentBackend,
    owner: Uuid,
    rotation_offset: usize,
    last_watched: &mut Vec<ChatKey>,
) -> Watched {
    let mut tiers = WatchTiers::default();
    let mut meta = HashMap::new();
    let Ok(overview) = backend.overview(&OwnerId(owner)).await else {
        return Watched {
            keys: Vec::new(),
            meta,
            step: 0,
        };
    };

    for space in &overview.spaces {
        if let Some(coord_key) = &space.coordinator {
            if space.coordinator_running {
                match space.status {
                    CoordinatorStatus::NeedsYou => &mut tiers.waiting,
                    CoordinatorStatus::Working => &mut tiers.working,
                    CoordinatorStatus::Idle | CoordinatorStatus::Offline => &mut tiers.idle,
                }
                .push(coord_key.clone());
            }
            meta.insert(
                coord_key.0.clone(),
                ChatMeta {
                    chat_key: coord_key.0.clone(),
                    space_id: space.id.0.clone(),
                    task_ref: None,
                    kind: ThreadKind::Coordinator,
                    title: format!("{} coordinator", space.name),
                },
            );
        }
    }

    for task in &overview.tasks {
        if let Some(task_key) = &task.chat {
            match task.status {
                Status::Done => None,
                Status::NeedsYou => Some(&mut tiers.waiting),
                Status::Working | Status::Merging => Some(&mut tiers.working),
                Status::ToDo | Status::Queued | Status::OnHold | Status::Ready => {
                    Some(&mut tiers.idle)
                }
            }
            .into_iter()
            .for_each(|tier| tier.push(task_key.clone()));
            meta.entry(task_key.0.clone()).or_insert_with(|| ChatMeta {
                chat_key: task_key.0.clone(),
                space_id: task.space.0.clone(),
                task_ref: Some(task.reference.clone()),
                kind: ThreadKind::Task,
                title: format!("{} {}", task.reference, task.title),
            });
        }
    }

    // Without the open cards the list could drop one of their chats, so it stays as it was.
    let asks = backend.asks(&OwnerId(owner)).await;
    let readable = asks.is_ok();
    let mut seen = HashSet::new();
    tiers.pinned = asks
        .unwrap_or_default()
        .into_iter()
        .map(|a| a.chat)
        .filter(|chat| seen.insert(chat.clone()))
        .collect();

    let (keys, step) = tiers.order(rotation_offset);
    if readable && keys != *last_watched && backend.watch(&OwnerId(owner), &keys).await.is_ok() {
        last_watched.clone_from(&keys);
    }

    Watched { keys, meta, step }
}

async fn ensure_and_enqueue_keep(database: &Database, queue: &Queue, owner: Uuid, meta: &ChatMeta) {
    let access = AccessContext::new(owner, "agents:keep-watcher");
    let Ok(cx) = DataContext::open(database, &access).await else {
        return;
    };
    let Ok(thread_id) = agents::ensure_thread(
        cx.db(),
        &NewAgentThread {
            chat_key: &meta.chat_key,
            space_id: &meta.space_id,
            task_ref: meta.task_ref.as_deref(),
            kind: meta.kind,
            title: &meta.title,
        },
    )
    .await
    else {
        return;
    };
    if cx.commit().await.is_err() {
        return;
    }
    let _ = enqueue_keep_chat(queue, owner, thread_id).await;
}

async fn run_keeper_session(
    backend: Arc<dyn AgentBackend>,
    owner: Uuid,
    database: &Database,
    queue: &Queue,
    gen_rx: &mut watch::Receiver<u64>,
    stop: &AtomicBool,
) {
    let mut changes = backend.changes();
    let mut rotation_offset: usize = 0;
    let mut last_watched: Vec<ChatKey> = Vec::new();
    let mut watched =
        sync_overview_and_watch(backend.as_ref(), owner, rotation_offset, &mut last_watched).await;
    let mut throttle = ChatThrottle::new(CHAT_KEEP_THROTTLE);
    let mut last_unknown_sync: Option<Instant> = None;
    let mut rotate_tick = tokio::time::interval(ROTATE_INTERVAL);
    rotate_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    rotate_tick.tick().await;
    let mut stop_tick = tokio::time::interval(STOP_POLL_INTERVAL);
    stop_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    stop_tick.tick().await;

    while !stop.load(Ordering::Relaxed) {
        let next_flush = throttle.next_deadline();
        tokio::select! {
            recv = changes.recv() => {
                match recv {
                    Ok(Change::Chat(key)) => {
                        let now = Instant::now();
                        if !watched.meta.contains_key(&key.0)
                            && last_unknown_sync
                                .is_none_or(|t| now.saturating_duration_since(t) >= CHAT_KEEP_THROTTLE)
                        {
                            last_unknown_sync = Some(now);
                            watched = sync_overview_and_watch(
                                backend.as_ref(),
                                owner,
                                rotation_offset,
                                &mut last_watched,
                            )
                            .await;
                        }
                        if throttle.record_notice(&key.0, now) {
                            if let Some(meta) = watched.meta.get(&key.0) {
                                ensure_and_enqueue_keep(database, queue, owner, meta).await;
                            }
                        }
                    }
                    Ok(Change::Overview) | Ok(Change::Health) => {
                        watched = sync_overview_and_watch(
                            backend.as_ref(),
                            owner,
                            rotation_offset,
                            &mut last_watched,
                        )
                        .await;
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        watched = sync_overview_and_watch(
                            backend.as_ref(),
                            owner,
                            rotation_offset,
                            &mut last_watched,
                        )
                        .await;
                        // Only catch up the active watched window so a burst cannot fan out
                        // into a queue storm across hundreds of unwatched chats.
                        let now = Instant::now();
                        for key in last_watched.iter().take(WATCH_LIMIT) {
                            if throttle.record_notice(&key.0, now) {
                                if let Some(meta) = watched.meta.get(&key.0) {
                                    ensure_and_enqueue_keep(database, queue, owner, meta).await;
                                }
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                }
            }
            _ = async {
                if let Some(deadline) = next_flush {
                    tokio::time::sleep_until(deadline).await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                let ready = throttle.drain_ready(Instant::now());
                for key in ready {
                    if let Some(meta) = watched.meta.get(&key) {
                        ensure_and_enqueue_keep(database, queue, owner, meta).await;
                    }
                }
            }
            _ = rotate_tick.tick() => {
                if lookup_link_owner(database).await != Ok(Some(owner)) {
                    return;
                }
                rotation_offset = rotation_offset.wrapping_add(watched.step);
                watched = sync_overview_and_watch(
                    backend.as_ref(),
                    owner,
                    rotation_offset,
                    &mut last_watched,
                )
                .await;
            }
            changed = gen_rx.changed() => {
                let _ = changed;
                return;
            }
            _ = stop_tick.tick() => {}
        }
    }
}

async fn lookup_link_owner(database: &Database) -> Result<Option<Uuid>, ()> {
    let access = AccessContext::new(Uuid::nil(), "agents:startup");
    let cx = DataContext::open(database, &access).await.map_err(|_| ())?;
    let owner = moss_chat_store::agents::link_owner(cx.db())
        .await
        .map_err(|_| ())?;
    let _ = cx.commit().await;
    Ok(owner)
}

#[cfg(test)]
mod tests {
    use moss_agent_backend::fake::FakeBackend;
    use moss_agent_backend::{Ask, AskKind, Overview, Space, SpaceId, Task};

    use super::*;

    fn task(reference: String, status: Status) -> Task {
        Task {
            chat: Some(ChatKey(format!("{reference}/worker"))),
            title: reference.clone(),
            reference,
            space: SpaceId("alpha".into()),
            status,
            status_line: None,
            progress: None,
            needs: None,
            updated_at: None,
            done_at: None,
            summary: None,
        }
    }

    fn tasks(prefix: &str, count: usize, status: Status) -> impl Iterator<Item = Task> + '_ {
        (1..=count).map(move |n| task(format!("{prefix}-{n}"), status))
    }

    fn fake(owner: Uuid, tasks: Vec<Task>) -> FakeBackend {
        let overview = Overview {
            machines: vec![],
            spaces: vec![Space {
                id: SpaceId("alpha".into()),
                name: "Alpha".into(),
                machine: "m:local".into(),
                coordinator: Some(ChatKey("p:alpha".into())),
                folder: None,
                coordinator_running: true,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            }],
            tasks,
            artifacts: vec![],
        };
        FakeBackend::new(OwnerId(owner), overview, vec![])
    }

    fn count(keys: &[ChatKey], prefix: &str) -> usize {
        keys.iter().filter(|k| k.0.starts_with(prefix)).count()
    }

    #[tokio::test]
    async fn waiting_and_working_chats_are_watched_before_idle_ones() {
        let owner = Uuid::new_v4();
        // Idle tasks come first in the overview, so only the ordering can put them last.
        let all = tasks("IDLE", 20, Status::Ready)
            .chain(tasks("BUSY", 41, Status::Working))
            .chain(tasks("WAIT", 3, Status::NeedsYou))
            .collect();
        let backend = fake(owner, all);
        let mut last = Vec::new();

        let first = sync_overview_and_watch(&backend, owner, 0, &mut last).await;
        let watched = backend.watched();
        println!(
            "watched {}: {} waiting, {} working, {} idle",
            watched.len(),
            count(&watched, "WAIT"),
            count(&watched, "BUSY"),
            count(&watched, "IDLE") + count(&watched, "p:")
        );
        println!(
            "{}",
            watched
                .iter()
                .map(|k| k.0.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert_eq!(watched.len(), WATCH_LIMIT);
        assert_eq!(count(&watched[..3], "WAIT"), 3);
        assert_eq!(count(&watched, "BUSY"), 37);

        // Every working chat gets a turn among the sure places.
        let mut turns = HashSet::new();
        let mut offset = 0;
        let mut step = first.step;
        for _ in 0..3 {
            offset += step;
            step = sync_overview_and_watch(&backend, owner, offset, &mut last)
                .await
               .step;
            let watched = backend.watched();
            assert_eq!(count(&watched[..3], "WAIT"), 3);
            turns.extend(watched[..SURE_WATCH].iter().cloned());
        }
        assert_eq!(turns.iter().filter(|k| k.0.starts_with("BUSY")).count(), 41);
    }

    #[tokio::test]
    async fn control_6_a_chat_with_an_open_card_stays_watched_through_a_rotation() {
        let owner = Uuid::new_v4();
        let all = tasks("IDLE", 90, Status::Ready).collect();
        let backend = fake(owner, all);
        let card = ChatKey("IDLE-77/worker".into());
        backend.set_asks(vec![Ask {
            id: "term.1.1".into(),
            chat: card.clone(),
            task: Some("IDLE-77".into()),
            at: None,
            kind: AskKind::Permission,
            text: "Run a command".into(),
            questions: vec![],
            cut: false,
            window_only: false,
        }]);

        let mut offset = 0;
        let mut last = Vec::new();
        let mut turns = HashSet::new();
        for _ in 0..6 {
            offset += sync_overview_and_watch(&backend, owner, offset, &mut last)
                .await
               .step;
            let watched = backend.watched();
            assert!(watched[..SURE_WATCH].contains(&card), "{watched:?}");
            turns.extend(watched);
        }
        assert_eq!(turns.len(), 91, "the other chats still take turns");
    }

    #[test]
    fn chat_throttle_enforces_two_second_spacing_and_flushes_trailing_notice() {
        let mut t = ChatThrottle::new(CHAT_KEEP_THROTTLE);
        let t0 = Instant::now();

        // First notice fires immediately.
        assert!(t.record_notice("p:alpha", t0));
        assert!(t.next_deadline().is_none());

        // Notices inside the 2s window are coalesced, not enqueued immediately.
        assert!(!t.record_notice("p:alpha", t0 + Duration::from_millis(200)));
        assert!(!t.record_notice("p:alpha", t0 + Duration::from_millis(900)));
        assert_eq!(t.next_deadline(), Some(t0 + Duration::from_secs(2)));

        // Another chat key is throttled independently.
        assert!(t.record_notice("p:beta", t0 + Duration::from_millis(300)));

        // Before 2s elapsed, nothing drains.
        assert!(t.drain_ready(t0 + Duration::from_millis(1999)).is_empty());

        // At 2s, trailing notice for p:alpha drains once.
        let ready = t.drain_ready(t0 + Duration::from_secs(2));
        assert_eq!(ready, vec!["p:alpha".to_owned()]);
        assert!(t.next_deadline().is_none());

        // Immediately after trailing flush, another notice waits another 2s.
        assert!(!t.record_notice("p:alpha", t0 + Duration::from_millis(2500)));
        assert_eq!(t.next_deadline(), Some(t0 + Duration::from_secs(4)));
    }
}
