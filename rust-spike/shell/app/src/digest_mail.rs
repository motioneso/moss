//! The notification digest's way into email: Connectors' public `sendDigestMail` call.
//! Connectors picks the sending account and holds the credentials.

use async_trait::async_trait;
use moss_host_jobs::digest_job::{DigestPort, Sent};
use safety_core::access::AccessContext;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::modules::Slot;
use moss_platform_jobs::Queue;
use safety_core::db::{DataContext, Database};

pub struct ConnectorsDigest {
    pub modules: Slot,
}

#[async_trait]
impl DigestPort for ConnectorsDigest {
    async fn send(&self, actor: Uuid, to: &str, subject: &str, text: &str) -> Sent {
        let Some(application) = self.modules.lock().ok().and_then(|slot| slot.as_ref().map(|m| m.application.clone())) else {
            return Sent::Failed;
        };
        let access = AccessContext::new(actor, Uuid::new_v4());
        let request = json!({"name": "sendDigestMail", "parameters": {"to": to, "subject": subject, "body": text}}).to_string();
        let reply = tokio::task::spawn_blocking(move || application.installer.call("connectors", access, "api", &request)).await;
        let Ok(Ok(reply)) = reply else { return Sent::Failed };
        match serde_json::from_str::<Value>(&reply) {
            Ok(v) if v["sent"] == true => Sent::Sent,
            Ok(v) if v["reason"] == "no-sender" => Sent::NoSender,
            _ => Sent::Failed,
        }
    }
}

/// Keeps the person's digest schedule in step with their saved digest setting.
pub async fn reconcile(app: &Database, queue: &Queue, actor: Uuid) {
    let Ok(cx) = DataContext::open(app, &AccessContext::new(actor, Uuid::new_v4())).await else {
        eprintln!("moss-server: digest schedule not saved: database unavailable");
        return;
    };
    let preference = moss_host_jobs::digest_job::read_preference(&cx, actor).await;
    let _ = cx.commit().await;
    match preference {
        Ok(p) => {
            if let Err(error) = moss_host_jobs::digest_job::reconcile_schedule(queue, actor, &p).await {
                eprintln!("moss-server: digest schedule not saved: {error:?}");
            }
        }
        Err(error) => eprintln!("moss-server: digest schedule not saved: {error:?}"),
    }
}
