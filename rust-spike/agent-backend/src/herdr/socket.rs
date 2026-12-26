//! The one live socket: reads frames into shared state, keeps the watch list current, reconnects.

use super::{Shared, Token};
use crate::Change;
use futures_util::{SinkExt, StreamExt};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, watch, Notify};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message as Ws};

pub(crate) struct Link {
    pub port: u16,
    pub token: Token,
    pub shared: Arc<Mutex<Shared>>,
    pub tx: broadcast::Sender<Change>,
    pub want: watch::Receiver<Vec<String>>,
    pub frame: Arc<Notify>,
}

fn watch_frame(keys: &[String]) -> String {
    serde_json::json!({ "type": "watch", "chats": keys }).to_string()
}

pub(crate) async fn run(mut l: Link) {
    let mut wait = Duration::from_secs(1);
    loop {
        if l.want.has_changed().is_err() {
            return;
        }
        let url = format!("ws://127.0.0.1:{}/api/ws", l.port);
        let attempt = async {
            let mut req = url.as_str().into_client_request().ok()?;
            req.headers_mut().insert(
                "authorization",
                format!("Bearer {}", l.token.expose()).parse().ok()?,
            );
            tokio_tungstenite::connect_async(req)
                .await
                .ok()
                .map(|(ws, _)| ws)
        }
        .await;
        match attempt {
            None => {
                l.shared.lock().unwrap().mark_down();
                let _ = l.tx.send(Change::Health);
            }
            Some(ws) => {
                wait = Duration::from_secs(1);
                let (mut sink, mut stream) = ws.split();
                let first = l.want.borrow().clone();
                let _ = sink.send(Ws::text(watch_frame(&first))).await;
                loop {
                    tokio::select! {
                        changed = l.want.changed() => {
                            if changed.is_err() { return; }
                            let keys = l.want.borrow().clone();
                            if sink.send(Ws::text(watch_frame(&keys))).await.is_err() { break; }
                        }
                        msg = stream.next() => match msg {
                            Some(Ok(Ws::Text(t))) => {
                                let changes = l.shared.lock().unwrap().apply_frame(t.as_str());
                                for c in changes { let _ = l.tx.send(c); }
                                l.frame.notify_waiters();
                            }
                            Some(Ok(Ws::Ping(p))) => { let _ = sink.send(Ws::Pong(p)).await; }
                            Some(Ok(_)) => {}
                            _ => break,
                        }
                    }
                }
                l.shared.lock().unwrap().mark_down();
                let _ = l.tx.send(Change::Health);
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            r = l.want.changed() => if r.is_err() { return; },
        }
        wait = (wait * 2).min(Duration::from_secs(30));
    }
}
