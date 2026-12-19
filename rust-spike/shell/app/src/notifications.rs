//! In-app notifications. The same recipient-only RLS policies as the old app apply to
//! every query through DataContext, including reads by instance administrators.
use crate::Accounts;
use axum::{
    extract::{Path, State},
    Extension, Json,
};
use chrono::{DateTime, SecondsFormat, Utc};
use moss_shell_contract::notifications::{Notification, NotificationLocale, Notifications};
use safety_core::{access::AccessContext, db::DataContext, error::ApiError};
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

const NO_STORE: [(axum::http::HeaderName, &str); 1] =
    [(axum::http::header::CACHE_CONTROL, "no-store")];

fn iso(time: Option<DateTime<Utc>>) -> Option<String> {
    time.map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true))
}

fn notification(row: &tokio_postgres::Row) -> Notification {
    Notification {
        id: row.get(0),
        title: row.get(1),
        body: row.get(2),
        created_at: iso(row.get(3)),
        read_at: iso(row.get(4)),
        href: row.get(5),
        // Only the presentation discriminator is needed. Never expose arbitrary producer data.
        metadata: row
            .get::<_, Option<String>>(6)
            .map_or(json!({}), |kind| json!({"kind":kind})),
    }
}

pub async fn unread(cx: &DataContext) -> Result<u32, ApiError> {
    let count: i64 = cx.db().query_one(
        "SELECT count(*) FROM app.notifications n WHERE (n.deferred_until IS NULL OR n.deferred_until<=now())
         AND COALESCE(n.metadata->>'kind', '') <> 'chat_email_alert'
         AND NOT EXISTS (SELECT 1 FROM app.notification_reads r WHERE r.notification_id=n.id AND r.user_id=app.current_actor_user_id())", &[]
    ).await?.get(0);
    Ok(count.try_into().unwrap_or(u32::MAX))
}

pub async fn list(
    State(data): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let cx = DataContext::open(&data.platform.app, &access).await?;
    let rows = cx.db().query(
        "SELECT n.id::text,n.title,n.body,n.created_at,r.read_at,n.href,n.metadata->>'kind'
         FROM app.notifications n LEFT JOIN app.notification_reads r ON r.notification_id=n.id AND r.user_id=app.current_actor_user_id()
         WHERE (n.deferred_until IS NULL OR n.deferred_until<=now())
           AND COALESCE(n.metadata->>'kind', '') <> 'chat_email_alert'
         ORDER BY coalesce(n.updated_at,n.created_at) DESC,n.id", &[]).await?;
    let unread_count = unread(&cx).await?;
    let notifications = rows.iter().map(notification).collect();
    let locale = cx
        .db()
        .query_opt(
            "SELECT value_json FROM app.preferences WHERE key='locale'",
            &[],
        )
        .await?
        .and_then(|row| serde_json::from_value::<NotificationLocale>(row.get(0)).ok())
        .unwrap_or_default();
    cx.commit().await?;
    Ok((
        NO_STORE,
        Json(Notifications {
            notifications,
            unread_count,
            locale,
        }),
    ))
}

pub async fn mark_read(
    State(data): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<Uuid>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let cx = DataContext::open(&data.platform.app, &access).await?;
    let row = cx.db().query_opt(
        "WITH inserted AS (
           INSERT INTO app.notification_reads(notification_id,user_id,read_at)
           SELECT n.id,app.current_actor_user_id(),now() FROM app.notifications n WHERE n.id=$1 FOR UPDATE OF n
           ON CONFLICT(notification_id,user_id) DO UPDATE SET read_at=excluded.read_at RETURNING notification_id,read_at)
         SELECT n.id::text,n.title,n.body,n.created_at,i.read_at,n.href,n.metadata->>'kind'
         FROM app.notifications n JOIN inserted i ON i.notification_id=n.id", &[&id]).await?;
    let notice = row
        .as_ref()
        .map(notification)
        .ok_or_else(|| ApiError::http(404, "Notification not found"))?;
    cx.commit().await?;
    Ok((NO_STORE, Json(json!({"notification":notice}))))
}

pub async fn mark_all(
    State(data): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let cx = DataContext::open(&data.platform.app, &access).await?;
    cx.db()
        .execute(
            "INSERT INTO app.notification_reads(notification_id,user_id,read_at)
         SELECT n.id,app.current_actor_user_id(),now() FROM app.notifications n
         WHERE (n.deferred_until IS NULL OR n.deferred_until<=now())
           AND COALESCE(n.metadata->>'kind', '') <> 'chat_email_alert'
         ON CONFLICT(notification_id,user_id) DO UPDATE SET read_at=excluded.read_at",
            &[],
        )
        .await?;
    let unread_count = unread(&cx).await?;
    cx.commit().await?;
    Ok((NO_STORE, Json(json!({"unreadCount":unread_count}))))
}
