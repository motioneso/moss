//! Future digests resume from saved preferences, never by replaying old send jobs.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

use moss_platform_contracts::Error;
use moss_platform_jobs::Queue;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database, RuntimeRole},
};
use uuid::Uuid;

use crate::{chat_jobs::db, digest_job};

async fn restore(url: &str, queue: &Queue) -> Result<(), Error> {
    let app = Database::connect(url, 4, RuntimeRole::App)
        .await
        .map_err(|_| Error::Database)?;
    let cx = DataContext::open(&app, &AccessContext::new(Uuid::new_v4(), Uuid::new_v4()))
        .await
        .map_err(db)?;
    // This existing identity-directory helper is the only cross-owner read. Preferences
    // are read below in each owner's ordinary RLS context; no runtime grants change.
    let owners = cx
        .db()
        .query("SELECT id FROM app.list_all_users() ORDER BY id", &[])
        .await
        .map_err(db)?;
    cx.commit().await.map_err(db)?;
    let mut failed = false;
    for row in owners {
        let owner: Uuid = row.get(0);
        let saved = async {
            let cx = DataContext::open(&app, &AccessContext::new(owner, Uuid::new_v4()))
                .await
                .map_err(db)?;
            let preference = digest_job::read_preference(&cx, owner).await?;
            cx.commit().await.map_err(db)?;
            digest_job::reconcile_schedule(queue, owner, &preference).await
        }
        .await;
        // One malformed preference must not prevent the other accounts from resuming.
        failed |= saved.is_err();
    }
    if failed {
        Err(Error::Unavailable)
    } else {
        Ok(())
    }
}

/// Try before the worker starts, then retry transient failures without waiting for an app open.
pub(crate) async fn start(url: String, queue: Arc<Queue>, stop: Arc<AtomicBool>) {
    if restore(&url, &queue).await.is_ok() {
        return;
    }
    eprintln!("moss-server: digest schedules could not be restored; retrying");
    tokio::spawn(async move {
        let mut pause = Duration::from_secs(2);
        while !stop.load(Ordering::Relaxed) {
            tokio::time::sleep(pause).await;
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if restore(&url, &queue).await.is_ok() {
                break;
            }
            eprintln!("moss-server: digest schedules could not be restored; retrying");
            pause = (pause * 2).min(Duration::from_secs(60));
        }
    });
}
