//! Host-side IMAP IDLE watcher. Holds at most one persistent IDLE connection on INBOX per
//! active IMAP account (Gmail app password and all other IMAP providers). Re-IDLEs every 20
//! minutes, reconnects with exponential backoff, runs a 15-minute fallback poll while IDLE is
//! healthy, and falls back to a 5-minute poll when a provider refuses IDLE.
//!
//! Never logs mail content, usernames or passwords. Stops watchers cleanly when an account is
//! removed/revoked or when the server shuts down.
use crate::{
    imap::MailConfig,
    imap_sync::{self, Fail, Login},
};
use access_context::AccessContext;
use anyhow::Result;
use async_imap::extensions::idle::IdleResponse;
use chrono::{DateTime, Utc};
use portability::secrets::JsonSecretCipher;
use safety_core::db::{DataContext, Database, RuntimeRole};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Arc,
    thread,
    time::Duration,
};
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

/// Timing policy for IMAP IDLE watchers. Production uses RFC 2177-safe intervals; tests can
/// override with shorter durations.
#[derive(Debug, Clone)]
pub struct IdlePolicy {
    /// Exit and re-issue IDLE at least this often (RFC 2177 recommends <= 29m; default 20m).
    pub reidle_interval: Duration,
    /// Fallback sync interval while IDLE is healthy (default 15m).
    pub fallback_poll_interval: Duration,
    /// Fallback sync interval when a provider refuses IDLE (default 5m).
    pub no_idle_poll_interval: Duration,
    /// Initial reconnect backoff after a drop or transient failure (default 2s).
    pub initial_backoff: Duration,
    /// Maximum reconnect backoff, also used on auth failure (default 5m).
    pub max_backoff: Duration,
    /// How often the manager reconciles active IMAP accounts from Postgres (default 10s).
    pub reconcile_interval: Duration,
}

impl Default for IdlePolicy {
    fn default() -> Self {
        Self {
            reidle_interval: Duration::from_secs(20 * 60),
            fallback_poll_interval: Duration::from_secs(15 * 60),
            no_idle_poll_interval: Duration::from_secs(5 * 60),
            initial_backoff: Duration::from_secs(2),
            max_backoff: Duration::from_secs(5 * 60),
            reconcile_interval: Duration::from_secs(10),
        }
    }
}

/// Callback invoked when IDLE reports new mail or a fallback poll fires.
/// Receives `(owner_user_id, account_id)` — metadata ids only, never secrets or content.
pub type SyncTrigger =
    Arc<dyn Fn(Uuid, Uuid) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Cheap wake-up handle so `ConnectorsPorts` can notify the IDLE manager immediately when an
/// IMAP account is connected, updated, or revoked.
#[derive(Clone)]
pub struct ImapIdleNudge {
    tx: mpsc::UnboundedSender<()>,
}

impl ImapIdleNudge {
    pub fn notify(&self) {
        let _ = self.tx.send(());
    }
}

struct AccountRecord {
    id: Uuid,
    owner_user_id: Uuid,
    provider_id: String,
    updated_at: DateTime<Utc>,
}

struct RunningWatcher {
    updated_at: DateTime<Utc>,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

/// Owned supervisor thread for all IMAP IDLE watchers on this server. Dropping it signals
/// shutdown, closes IDLE sessions cleanly, and joins the supervisor thread.
pub struct ImapIdleManager {
    stop: watch::Sender<bool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl ImapIdleManager {
    /// Creates the nudge channel before starting, so `ConnectorsPorts` can hold the sender.
    pub fn channel() -> (ImapIdleNudge, mpsc::UnboundedReceiver<()>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (ImapIdleNudge { tx }, rx)
    }

    /// Starts the supervisor on its own OS thread + Tokio runtime, matching `Worker`'s clean
    /// drop semantics outside the main async executor.
    pub fn start(
        worker_url: String,
        cipher: JsonSecretCipher,
        mail: MailConfig,
        policy: IdlePolicy,
        trigger_sync: SyncTrigger,
        nudge_rx: mpsc::UnboundedReceiver<()>,
    ) -> Result<Self> {
        let (stop, stop_rx) = watch::channel(false);
        let thread = thread::Builder::new()
            .name("moss-imap-idle".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Runtime::new() else {
                    safety_core::http::log(serde_json::json!({
                        "event": "imap_idle_runtime_failed"
                    }));
                    return;
                };
                runtime.block_on(supervise(
                    worker_url,
                    cipher,
                    mail,
                    policy,
                    trigger_sync,
                    nudge_rx,
                    stop_rx,
                ));
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for ImapIdleManager {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn list_active_imap_accounts(db: &Database) -> Result<Vec<AccountRecord>> {
    // Runs on RuntimeRole::Worker via DataContext; app.list_connected_imap_accounts() is a
    // narrow SECURITY DEFINER function granted only to jarvis_worker_runtime returning
    // account/owner/provider ids and updatedAt (never scopes or secrets).
    let access = AccessContext::new(Uuid::nil(), "imap-idle-reconcile");
    let cx = DataContext::open(db, &access)
        .await
        .map_err(|_| anyhow::anyhow!("Worker database unavailable"))?;
    let rows = cx
        .db()
        .query(
            r#"SELECT id, "ownerUserId", "providerId", "updatedAt" FROM app.list_connected_imap_accounts()"#,
            &[],
        )
        .await?;
    let accounts = rows
        .into_iter()
        .map(|row| AccountRecord {
            id: row.get(0),
            owner_user_id: row.get(1),
            provider_id: row.get(2),
            updated_at: row.get(3),
        })
        .collect();
    let _ = cx.commit().await;
    Ok(accounts)
}

async fn load_login(
    db: &Database,
    cipher: &JsonSecretCipher,
    mail: &MailConfig,
    owner_user_id: Uuid,
    account_id: Uuid,
) -> Result<Option<Login>> {
    let access = AccessContext::new(owner_user_id, format!("imap-idle-{account_id}"));
    let cx = DataContext::open(db, &access)
        .await
        .map_err(|_| anyhow::anyhow!("Connectors data unavailable"))?;
    let login = imap_sync::login(&cx, cipher, mail, account_id).await?;
    let _ = cx.commit().await;
    Ok(login)
}

async fn stop_watcher(running: RunningWatcher) {
    let _ = running.stop.send(true);
    let mut task = running.task;
    if tokio::time::timeout(Duration::from_secs(2), &mut task)
        .await
        .is_err()
    {
        task.abort();
        let _ = task.await;
    }
}

async fn supervise(
    worker_url: String,
    cipher: JsonSecretCipher,
    mail: MailConfig,
    policy: IdlePolicy,
    trigger_sync: SyncTrigger,
    mut nudge_rx: mpsc::UnboundedReceiver<()>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let db = match Database::connect(&worker_url, 4, RuntimeRole::Worker).await {
        Ok(db) => db,
        Err(_) => {
            safety_core::http::log(serde_json::json!({
                "event": "imap_idle_db_unavailable"
            }));
            return;
        }
    };
    let mut watchers: HashMap<Uuid, RunningWatcher> = HashMap::new();

    loop {
        if *stop_rx.borrow() {
            break;
        }
        match list_active_imap_accounts(&db).await {
            Err(_) => {
                safety_core::http::log(serde_json::json!({
                    "event": "imap_idle_list_failed"
                }));
            }
            Ok(active) => {
                let active_ids: HashSet<Uuid> = active.iter().map(|a| a.id).collect();

                // Stop watchers for removed or revoked accounts.
                let removed: Vec<Uuid> = watchers
                    .keys()
                    .copied()
                    .filter(|id| !active_ids.contains(id))
                    .collect();
                for id in removed {
                    if let Some(running) = watchers.remove(&id) {
                        stop_watcher(running).await;
                        safety_core::http::log(serde_json::json!({
                            "event": "imap_idle_watcher_stopped",
                            "accountId": id.to_string(),
                            "reason": "account_removed",
                        }));
                    }
                }

                // Start or restart watchers for new or updated accounts (strictly 1 per account).
                for account in active {
                    if *stop_rx.borrow() {
                        break;
                    }
                    let needs_start = match watchers.get(&account.id) {
                        None => true,
                        Some(existing) if existing.updated_at != account.updated_at => {
                            if let Some(old) = watchers.remove(&account.id) {
                                stop_watcher(old).await;
                            }
                            true
                        }
                        Some(existing) if existing.task.is_finished() => {
                            watchers.remove(&account.id);
                            true
                        }
                        Some(_) => false,
                    };
                    if !needs_start {
                        continue;
                    }
                    let Ok(Some(login)) =
                        load_login(&db, &cipher, &mail, account.owner_user_id, account.id).await
                    else {
                        continue;
                    };
                    let (acct_stop_tx, acct_stop_rx) = watch::channel(false);
                    let task = tokio::spawn(watch_account(
                        account.id,
                        account.owner_user_id,
                        account.provider_id,
                        login,
                        policy.clone(),
                        trigger_sync.clone(),
                        acct_stop_rx,
                    ));
                    watchers.insert(
                        account.id,
                        RunningWatcher {
                            updated_at: account.updated_at,
                            stop: acct_stop_tx,
                            task,
                        },
                    );
                }
            }
        }

        tokio::select! {
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    break;
                }
            }
            _ = nudge_rx.recv() => {
                // Drain any queued nudges so bursts coalesce into one reconcile pass.
                while nudge_rx.try_recv().is_ok() {}
            }
            _ = tokio::time::sleep(policy.reconcile_interval) => {}
        }
    }

    // Shutdown: stop every watcher cleanly in parallel.
    let mut stops = Vec::with_capacity(watchers.len());
    for (_, running) in watchers.drain() {
        let _ = running.stop.send(true);
        stops.push(running.task);
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        for task in &mut stops {
            let _ = task.await;
        }
    })
    .await;
    for task in stops {
        if !task.is_finished() {
            task.abort();
        }
    }
}

async fn sleep_or_stop(duration: Duration, shutdown: &mut watch::Receiver<bool>) -> bool {
    if *shutdown.borrow() {
        return true;
    }
    tokio::select! {
        _ = shutdown.changed() => *shutdown.borrow(),
        _ = tokio::time::sleep(duration) => false,
    }
}

/// Fallback polling loop used when a provider does not support or refuses IDLE.
async fn poll_loop(
    account_id: Uuid,
    owner_user_id: Uuid,
    provider_id: &str,
    interval: Duration,
    trigger_sync: &SyncTrigger,
    shutdown: &mut watch::Receiver<bool>,
) {
    safety_core::http::log(serde_json::json!({
        "event": "imap_idle_fallback_poll",
        "accountId": account_id.to_string(),
        "providerId": provider_id,
        "pollSecs": interval.as_secs(),
    }));
    loop {
        if sleep_or_stop(interval, shutdown).await {
            return;
        }
        trigger_sync(owner_user_id, account_id).await;
    }
}

/// Watches one IMAP account on INBOX with at most one open connection at a time.
pub(crate) async fn watch_account(
    account_id: Uuid,
    owner_user_id: Uuid,
    provider_id: String,
    login: Login,
    policy: IdlePolicy,
    trigger_sync: SyncTrigger,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut backoff = policy.initial_backoff;
    let mut had_disconnect = false;
    let mut idle_init_failures: u32 = 0;

    loop {
        if *shutdown.borrow() {
            return;
        }

        // Open one connection for this account, interruptible by shutdown.
        let open_result = tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    return;
                }
                continue;
            }
            res = imap_sync::open(&login) => res,
        };

        let mut session = match open_result {
            Ok(session) => session,
            Err(Fail::Auth) => {
                safety_core::http::log(serde_json::json!({
                    "event": "imap_idle_auth_failed",
                    "accountId": account_id.to_string(),
                    "providerId": provider_id,
                    "backoffSecs": policy.max_backoff.as_secs(),
                }));
                if sleep_or_stop(policy.max_backoff, &mut shutdown).await {
                    return;
                }
                continue;
            }
            Err(Fail::Tls | Fail::Unreachable) => {
                safety_core::http::log(serde_json::json!({
                    "event": "imap_idle_connect_failed",
                    "accountId": account_id.to_string(),
                    "providerId": provider_id,
                    "backoffSecs": backoff.as_secs(),
                }));
                if sleep_or_stop(backoff, &mut shutdown).await {
                    return;
                }
                backoff = (backoff.saturating_mul(2)).min(policy.max_backoff);
                continue;
            }
        };

        // Check CAPABILITY for IDLE before entering IDLE.
        let supports_idle =
            match tokio::time::timeout(imap_sync::OPEN_LIMIT, session.capabilities()).await {
                Ok(Ok(caps)) => caps.has_str("IDLE"),
                _ => {
                    let _ = tokio::time::timeout(Duration::from_secs(2), session.logout()).await;
                    had_disconnect = true;
                    if sleep_or_stop(backoff, &mut shutdown).await {
                        return;
                    }
                    backoff = (backoff.saturating_mul(2)).min(policy.max_backoff);
                    continue;
                }
            };

        if !supports_idle {
            let _ = tokio::time::timeout(Duration::from_secs(2), session.logout()).await;
            poll_loop(
                account_id,
                owner_user_id,
                &provider_id,
                policy.no_idle_poll_interval,
                &trigger_sync,
                &mut shutdown,
            )
            .await;
            return;
        }

        // Open INBOX read-only so we never alter \Seen flags.
        if !matches!(
            tokio::time::timeout(imap_sync::OPEN_LIMIT, session.examine(imap_sync::FOLDER)).await,
            Ok(Ok(_))
        ) {
            let _ = tokio::time::timeout(Duration::from_secs(2), session.logout()).await;
            had_disconnect = true;
            if sleep_or_stop(backoff, &mut shutdown).await {
                return;
            }
            backoff = (backoff.saturating_mul(2)).min(policy.max_backoff);
            continue;
        }

        // Connection is healthy; reset reconnect backoff.
        backoff = policy.initial_backoff;
        if std::mem::take(&mut had_disconnect) {
            trigger_sync(owner_user_id, account_id).await;
        }

        let mut next_fallback = tokio::time::Instant::now() + policy.fallback_poll_interval;

        enum IdleAction {
            NewMail,
            Reidle,
            FallbackPoll,
            Shutdown,
            Disconnected,
        }

        // Inner IDLE loop on this open session.
        loop {
            if *shutdown.borrow() {
                let _ = tokio::time::timeout(Duration::from_secs(2), session.logout()).await;
                return;
            }
            let mut idle = session.idle();
            match tokio::time::timeout(imap_sync::OPEN_LIMIT, idle.init()).await {
                Ok(Ok(())) => {
                    idle_init_failures = 0;
                }
                Ok(Err(async_imap::error::Error::No(_) | async_imap::error::Error::Bad(_))) => {
                    poll_loop(
                        account_id,
                        owner_user_id,
                        &provider_id,
                        policy.no_idle_poll_interval,
                        &trigger_sync,
                        &mut shutdown,
                    )
                    .await;
                    return;
                }
                Ok(Err(async_imap::error::Error::Io(ref e)))
                    if e.kind() == std::io::ErrorKind::ConnectionRefused =>
                {
                    // async-imap maps a BAD reply to IDLE into ConnectionRefused.
                    poll_loop(
                        account_id,
                        owner_user_id,
                        &provider_id,
                        policy.no_idle_poll_interval,
                        &trigger_sync,
                        &mut shutdown,
                    )
                    .await;
                    return;
                }
                _ => {
                    idle_init_failures += 1;
                    if idle_init_failures >= 3 {
                        poll_loop(
                            account_id,
                            owner_user_id,
                            &provider_id,
                            policy.no_idle_poll_interval,
                            &trigger_sync,
                            &mut shutdown,
                        )
                        .await;
                        return;
                    }
                    had_disconnect = true;
                    break;
                }
            }

            let action = {
                let (wait_fut, _stop_source) = idle.wait_with_timeout(policy.reidle_interval);
                tokio::select! {
                    _ = shutdown.changed() => {
                        if *shutdown.borrow() {
                            IdleAction::Shutdown
                        } else {
                            IdleAction::Reidle
                        }
                    }
                    _ = tokio::time::sleep(policy.reidle_interval) => IdleAction::Reidle,
                    _ = tokio::time::sleep_until(next_fallback) => IdleAction::FallbackPoll,
                    res = wait_fut => match res {
                        Ok(IdleResponse::NewData(_)) => IdleAction::NewMail,
                        Ok(IdleResponse::Timeout) => IdleAction::Reidle,
                        Ok(IdleResponse::ManualInterrupt) | Err(_) => IdleAction::Disconnected,
                    }
                }
            };

            match action {
                IdleAction::Shutdown => {
                    if let Ok(Ok(mut s)) =
                        tokio::time::timeout(Duration::from_secs(2), idle.done()).await
                    {
                        let _ = tokio::time::timeout(Duration::from_secs(2), s.logout()).await;
                    }
                    return;
                }
                IdleAction::Disconnected => {
                    had_disconnect = true;
                    break;
                }
                IdleAction::NewMail => {
                    match tokio::time::timeout(imap_sync::OPEN_LIMIT, idle.done()).await {
                        Ok(Ok(s)) => session = s,
                        _ => {
                            // Even if DONE failed, new mail arrived — trigger sync before reconnecting.
                            trigger_sync(owner_user_id, account_id).await;
                            had_disconnect = true;
                            break;
                        }
                    }
                    safety_core::http::log(serde_json::json!({
                        "event": "imap_idle_mail_arrived",
                        "accountId": account_id.to_string(),
                        "providerId": provider_id,
                    }));
                    trigger_sync(owner_user_id, account_id).await;
                    next_fallback = tokio::time::Instant::now() + policy.fallback_poll_interval;
                }
                IdleAction::Reidle => {
                    match tokio::time::timeout(imap_sync::OPEN_LIMIT, idle.done()).await {
                        Ok(Ok(s)) => session = s,
                        _ => {
                            had_disconnect = true;
                            break;
                        }
                    }
                    safety_core::http::log(serde_json::json!({
                        "event": "imap_idle_refresh",
                        "accountId": account_id.to_string(),
                        "providerId": provider_id,
                    }));
                }
                IdleAction::FallbackPoll => {
                    match tokio::time::timeout(imap_sync::OPEN_LIMIT, idle.done()).await {
                        Ok(Ok(s)) => session = s,
                        _ => {
                            trigger_sync(owner_user_id, account_id).await;
                            had_disconnect = true;
                            break;
                        }
                    }
                    trigger_sync(owner_user_id, account_id).await;
                    next_fallback = tokio::time::Instant::now() + policy.fallback_poll_interval;
                }
            }
        }

        // Reconnect with backoff after a dropped IDLE session.
        safety_core::http::log(serde_json::json!({
            "event": "imap_idle_reconnecting",
            "accountId": account_id.to_string(),
            "providerId": provider_id,
            "backoffSecs": backoff.as_secs(),
        }));
        if sleep_or_stop(backoff, &mut shutdown).await {
            return;
        }
        backoff = (backoff.saturating_mul(2)).min(policy.max_backoff);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail_probe::{Servers, Smtp, Trust};
    use moss_standins::mail::{MailConfig as StandInConfig, MailStandIn};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn test_login(mail: &MailStandIn) -> Login {
        Login {
            servers: Servers {
                imap_host: "127.0.0.1".into(),
                imap_port: mail.imap_addr.port(),
                imap_tls: false,
                smtp_host: "127.0.0.1".into(),
                smtp_port: mail.smtp_addr.port(),
                smtp_security: Smtp::None,
            },
            trust: Trust::default(),
            username: "bob@example.com".into(),
            password: "correct-horse-battery".into(),
        }
    }

    fn counting_trigger() -> (
        SyncTrigger,
        Arc<AtomicU32>,
        mpsc::UnboundedReceiver<(Uuid, Uuid)>,
    ) {
        let count = Arc::new(AtomicU32::new(0));
        let (tx, rx) = mpsc::unbounded_channel();
        let c = count.clone();
        let trigger: SyncTrigger = Arc::new(move |owner, account| {
            c.fetch_add(1, Ordering::SeqCst);
            let _ = tx.send((owner, account));
            Box::pin(async {})
        });
        (trigger, count, rx)
    }

    #[tokio::test]
    async fn idle_triggers_sync_within_seconds_on_delivery_and_keeps_one_connection() {
        let mail = MailStandIn::start(StandInConfig::default()).await;
        let (trigger, _count, mut rx) = counting_trigger();
        let (stop_tx, stop_rx) = watch::channel(false);
        let account_id = Uuid::new_v4();
        let owner_id = Uuid::new_v4();
        let policy = IdlePolicy {
            reidle_interval: Duration::from_secs(30),
            fallback_poll_interval: Duration::from_secs(60),
            no_idle_poll_interval: Duration::from_secs(60),
            initial_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(500),
            reconcile_interval: Duration::from_secs(1),
        };

        let handle = tokio::spawn(watch_account(
            account_id,
            owner_id,
            "imap-gmail".into(),
            test_login(&mail),
            policy,
            trigger,
            stop_rx,
        ));

        // Wait until the watcher has entered IDLE.
        tokio::time::timeout(Duration::from_secs(5), async {
            while mail.idle_connections() == 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("watcher entered IDLE");
        assert_eq!(mail.max_idle_connections_seen(), 1);

        // Deliver a message and measure how fast IDLE wakes and triggers sync.
        let started = std::time::Instant::now();
        mail.add_message(
            "INBOX",
            "From: a@example.com\r\nSubject: Urgent\r\n\r\nHello\r\n",
        );
        let (got_owner, got_account) = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect("sync triggered promptly")
            .expect("channel open");
        assert_eq!(got_owner, owner_id);
        assert_eq!(got_account, account_id);
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(mail.max_idle_connections_seen(), 1);

        // Clean shutdown closes the IDLE connection.
        let _ = stop_tx.send(true);
        tokio::time::timeout(Duration::from_secs(3), handle)
            .await
            .expect("watcher stopped cleanly")
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while mail.idle_connections() > 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("IDLE connection closed on shutdown");
    }

    #[tokio::test]
    async fn reidles_on_interval_without_dropping_connection() {
        let mail = MailStandIn::start(StandInConfig::default()).await;
        let (trigger, _count, _rx) = counting_trigger();
        let (stop_tx, stop_rx) = watch::channel(false);
        let policy = IdlePolicy {
            reidle_interval: Duration::from_millis(120),
            fallback_poll_interval: Duration::from_secs(60),
            no_idle_poll_interval: Duration::from_secs(60),
            initial_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(500),
            reconcile_interval: Duration::from_secs(1),
        };
        let handle = tokio::spawn(watch_account(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "imap-gmail".into(),
            test_login(&mail),
            policy,
            trigger,
            stop_rx,
        ));

        tokio::time::timeout(Duration::from_secs(5), async {
            while mail.idle_entries_seen() < 3 {
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .expect("watcher re-idled at least twice");
        // Re-IDLE reuses the same logged-in session (1 login, >= 3 IDLE entries).
        assert_eq!(mail.imap_logins_seen(), 1);
        assert_eq!(mail.max_idle_connections_seen(), 1);

        let _ = stop_tx.send(true);
        tokio::time::timeout(Duration::from_secs(3), handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn provider_refusing_idle_falls_back_to_polling() {
        let mail = MailStandIn::start(StandInConfig::default()).await;
        mail.set_idle_supported(false);
        let (trigger, count, _rx) = counting_trigger();
        let (stop_tx, stop_rx) = watch::channel(false);
        let policy = IdlePolicy {
            reidle_interval: Duration::from_secs(30),
            fallback_poll_interval: Duration::from_secs(60),
            no_idle_poll_interval: Duration::from_millis(80),
            initial_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(500),
            reconcile_interval: Duration::from_secs(1),
        };
        let handle = tokio::spawn(watch_account(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "imap-yahoo".into(),
            test_login(&mail),
            policy,
            trigger,
            stop_rx,
        ));

        tokio::time::timeout(Duration::from_secs(3), async {
            while count.load(Ordering::SeqCst) < 2 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("fallback poll ran at least twice");
        assert_eq!(mail.idle_entries_seen(), 0);
        assert_eq!(mail.idle_connections(), 0);

        let _ = stop_tx.send(true);
        tokio::time::timeout(Duration::from_secs(3), handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn provider_advertising_then_refusing_idle_falls_back_to_polling() {
        let mail = MailStandIn::start(StandInConfig::default()).await;
        mail.set_refuse_idle_command(true);
        let (trigger, count, _rx) = counting_trigger();
        let (stop_tx, stop_rx) = watch::channel(false);
        let policy = IdlePolicy {
            reidle_interval: Duration::from_secs(30),
            fallback_poll_interval: Duration::from_secs(60),
            no_idle_poll_interval: Duration::from_millis(80),
            initial_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(500),
            reconcile_interval: Duration::from_secs(1),
        };
        let handle = tokio::spawn(watch_account(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "imap-yahoo".into(),
            test_login(&mail),
            policy,
            trigger,
            stop_rx,
        ));

        tokio::time::timeout(Duration::from_secs(3), async {
            while count.load(Ordering::SeqCst) < 2 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("fallback poll ran after IDLE command refusal");
        assert_eq!(mail.idle_entries_seen(), 0);
        assert_eq!(mail.idle_connections(), 0);

        let _ = stop_tx.send(true);
        tokio::time::timeout(Duration::from_secs(3), handle)
            .await
            .unwrap()
            .unwrap();
    }
}
