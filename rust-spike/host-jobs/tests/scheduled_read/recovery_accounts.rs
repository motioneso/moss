//! Independent account controls for scheduled-read recovery.
use super::*;

/// Owner checks must also stand when the test connection can see every account's rows.
#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_foreign_account_cannot_renew_even_without_row_security() {
    let f = build(&env("JS48_BOOTSTRAP_URL"), RuntimeRole::Worker, true).await;
    let (a, b) = (f.user().await, f.user().await);
    f.script(a, vec![Reply::Task("Private renewal", "todo")]);
    f.reader.blocked.lock().unwrap().insert(a);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    let jobs = f.jobs.clone();
    let params = read_params(&p, 1, None);
    let run = tokio::spawn(async move { jobs.scheduled_read(a, &params).await });
    wait_running(&f, &p).await;
    run.abort();
    let token: Uuid = f
        .root
        .query_one(
            "SELECT attempt_token FROM app.chat_scheduled_reads WHERE reminder_id=$1",
            &[&p.reminder],
        )
        .await
        .unwrap()
        .get(0);
    let attempt = moss_host_jobs::scheduled_read::Attempt {
        message: p.reserved,
        token,
        ordinal: 1,
        version: 1,
    };
    let foreign = f.jobs.renew_attempt(b, p.reminder, &attempt).await;
    let own = f.jobs.renew_attempt(a, p.reminder, &attempt).await;
    f.clear().await;
    assert!(
        !foreign.unwrap(),
        "a foreign actor must not extend the owner's lease"
    );
    assert!(own.unwrap());
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_foreign_wake_cannot_redispatch_delivered_follow_ups_without_row_security() {
    let f = build(&env("JS48_BOOTSTRAP_URL"), RuntimeRole::Worker, true).await;
    let (a, b) = (f.user().await, f.user().await);
    f.script(a, vec![Reply::Task("Private follow-up", "todo")]);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    assert_eq!(
        f.jobs
            .scheduled_read(a, &read_params(&p, 1, None))
            .await
            .unwrap(),
        "success"
    );
    f.root
        .execute(
            "DELETE FROM moss_queue.jobs WHERE actor_user_id=$1 AND queue='chat.notify-reminder'",
            &[&a],
        )
        .await
        .unwrap();
    let wake = json!({"resourceId": p.reminder, "version": 1, "idempotencyKey": p.reserved, "operationId": null, "step": 1});
    let foreign = f.jobs.scheduled_read_bookkeeping(b, &wake).await;
    let foreign_jobs = f.queued(b, "chat.notify-reminder").await;
    let owner_jobs_before = f.queued(a, "chat.notify-reminder").await;
    let own = f.jobs.scheduled_read_bookkeeping(a, &wake).await;
    let owner_jobs_after = f.queued(a, "chat.notify-reminder").await;
    f.clear().await;
    assert_eq!(foreign.unwrap(), Recovery::Inactive);
    assert_eq!(
        (foreign_jobs, owner_jobs_before),
        (0, 0),
        "a foreign wake must not dispatch either account's follow-up"
    );
    assert_eq!(own.unwrap(), Recovery::Inactive);
    assert_eq!(owner_jobs_after, 1);
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_foreign_read_is_inactive_without_row_security() {
    let f = build(&env("JS48_BOOTSTRAP_URL"), RuntimeRole::Worker, true).await;
    let (a, b) = (f.user().await, f.user().await);
    f.script(a, vec![Reply::Task("Owner task", "todo")]);
    f.script(b, vec![Reply::Task("Foreign task", "done")]);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    let foreign = f.jobs.scheduled_read(b, &read_params(&p, 1, None)).await;
    let untouched = attempt_row(&f, &p).await;
    let calls = f.reader.calls.lock().unwrap().len();
    let own = f.jobs.scheduled_read(a, &read_params(&p, 1, None)).await;
    f.clear().await;
    assert_eq!(foreign.as_deref().ok(), Some("inactive"));
    assert_eq!((untouched.0.as_str(), untouched.1, calls), ("ready", 0, 0));
    assert_eq!(own.unwrap(), "success");
}

async fn expired_unscoped() -> (Fixture, Uuid, Uuid, Planted) {
    let f = build(&env("JS48_BOOTSTRAP_URL"), RuntimeRole::Worker, true).await;
    let (a, b) = (f.user().await, f.user().await);
    let p = plant(&f, a, Plan::default()).await;
    settle().await;
    let token = Uuid::new_v4();
    let watchdog = Uuid::new_v5(&p.reserved, format!("watchdog:{token}:1").as_bytes());
    f.root.execute("UPDATE app.chat_scheduled_reads SET attempt_message_id=$2, attempt_count=1, attempt_state='running', attempt_token=$3, attempt_version=1, attempt_lease_until=now()-interval '1 second', watchdog_token=$3, watchdog_generation=1, watchdog_job_id=$4 WHERE reminder_id=$1", &[&p.reminder, &p.reserved, &token, &watchdog]).await.unwrap();
    (f, a, b, p)
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_foreign_recovery_is_inactive_without_row_security() {
    let (f, a, b, p) = expired_unscoped().await;
    let foreign = f.jobs.recover_occurrence(b, p.reminder, p.reserved).await;
    let untouched = attempt_row(&f, &p).await;
    let foreign_jobs = f.queued(b, SCHEDULED_READ).await;
    let own = f.jobs.recover_occurrence(a, p.reminder, p.reserved).await;
    f.clear().await;
    assert_eq!(foreign.unwrap(), Recovery::Inactive);
    assert_eq!((untouched.0.as_str(), foreign_jobs), ("running", 0));
    assert_eq!(own.unwrap(), Recovery::RecoveryDispatched);
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_foreign_bookkeeping_is_inactive_without_row_security() {
    let (f, a, b, p) = expired_unscoped().await;
    let wake = wake_params(&f, &p).await;
    let foreign = f.jobs.scheduled_read_bookkeeping(b, &wake).await;
    let untouched = attempt_row(&f, &p).await;
    let foreign_jobs = f.queued(b, SCHEDULED_READ).await;
    let own = f.jobs.scheduled_read_bookkeeping(a, &wake).await;
    f.clear().await;
    assert_eq!(foreign.unwrap(), Recovery::Inactive);
    assert_eq!((untouched.0.as_str(), foreign_jobs), ("running", 0));
    assert_eq!(own.unwrap(), Recovery::RecoveryDispatched);
}

#[tokio::test]
#[ignore = "needs the gate's database"]
async fn a_foreign_failed_queue_row_does_not_exhaust_the_owner_recovery() {
    let (f, a, b, p) = expired_unscoped().await;
    assert_eq!(
        f.jobs
            .recover_occurrence(a, p.reminder, p.reserved)
            .await
            .unwrap(),
        Recovery::RecoveryDispatched
    );
    // Keep the exact recovery key and resource ids, but move the queue row to another actor.
    f.root.execute("UPDATE moss_queue.jobs SET actor_user_id=$2, state='failed', payload=jsonb_set(payload, '{actorUserId}', to_jsonb($2::uuid::text)) WHERE actor_user_id=$1 AND queue=$3", &[&a, &b, &SCHEDULED_READ]).await.unwrap();
    let foreign_failure = f.jobs.recover_occurrence(a, p.reminder, p.reserved).await;
    let reports = f.bodies(a).await.len();
    f.root.execute("UPDATE moss_queue.jobs SET actor_user_id=$1, payload=jsonb_set(payload, '{actorUserId}', to_jsonb($1::uuid::text)) WHERE actor_user_id=$2 AND queue=$3", &[&a, &b, &SCHEDULED_READ]).await.unwrap();
    let own_failure = f.jobs.recover_occurrence(a, p.reminder, p.reserved).await;
    f.clear().await;
    assert_eq!(foreign_failure.unwrap(), Recovery::AwaitingRecovery);
    assert_eq!(reports, 0);
    assert_eq!(own_failure.unwrap(), Recovery::Failed);
}
