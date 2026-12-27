//! A scripted backend for tests. It enforces the linked-owner rule like a real one must.

use crate::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub struct FakeBackend {
    owner: OwnerId,
    state: Mutex<State>,
    tx: tokio::sync::broadcast::Sender<Change>,
}

struct State {
    health: Health,
    overview: Overview,
    chats: HashMap<ChatKey, Chat>,
    watched: Vec<ChatKey>,
    sent: Vec<(ChatKey, String)>,
    accepted: Vec<(String, Option<String>)>,
}

impl FakeBackend {
    pub fn new(owner: OwnerId, overview: Overview, chats: Vec<Chat>) -> Self {
        let (tx, _) = tokio::sync::broadcast::channel(64);
        FakeBackend {
            owner,
            state: Mutex::new(State {
                health: Health::Up {
                    version: "fake".into(),
                },
                overview,
                chats: chats.into_iter().map(|c| (c.key.clone(), c)).collect(),
                watched: vec![],
                sent: vec![],
                accepted: vec![],
            }),
            tx,
        }
    }

    pub fn set_health(&self, h: Health) {
        self.state.lock().unwrap().health = h;
        let _ = self.tx.send(Change::Health);
    }

    pub fn sent(&self) -> Vec<(ChatKey, String)> {
        self.state.lock().unwrap().sent.clone()
    }

    pub fn accepted(&self) -> Vec<(String, Option<String>)> {
        self.state.lock().unwrap().accepted.clone()
    }

    pub fn watched(&self) -> Vec<ChatKey> {
        self.state.lock().unwrap().watched.clone()
    }

    fn check(&self, owner: &OwnerId) -> Result<(), BackendError> {
        if *owner != self.owner {
            return Err(BackendError::WrongOwner);
        }
        match self.state.lock().unwrap().health {
            Health::Down { .. } => Err(BackendError::Down),
            Health::WrongVersion { ref found } => Err(BackendError::WrongVersion(found.clone())),
            Health::Up { .. } => Ok(()),
        }
    }
}

#[async_trait::async_trait]
impl AgentBackend for FakeBackend {
    async fn health(&self) -> Health {
        self.state.lock().unwrap().health.clone()
    }

    async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError> {
        self.check(owner)?;
        Ok(self.state.lock().unwrap().overview.clone())
    }

    async fn chat(&self, owner: &OwnerId, key: &ChatKey) -> Result<Chat, BackendError> {
        self.check(owner)?;
        self.state
            .lock()
            .unwrap()
            .chats
            .get(key)
            .cloned()
            .ok_or(BackendError::NotFound)
    }

    async fn watch(&self, owner: &OwnerId, keys: &[ChatKey]) -> Result<(), BackendError> {
        self.check(owner)?;
        self.state.lock().unwrap().watched = keys.iter().take(40).cloned().collect();
        Ok(())
    }

    fn changes(&self) -> tokio::sync::broadcast::Receiver<Change> {
        self.tx.subscribe()
    }

    async fn send(&self, owner: &OwnerId, key: &ChatKey, text: &str) -> Result<(), BackendError> {
        self.check(owner)?;
        let mut st = self.state.lock().unwrap();
        if !st.chats.contains_key(key) {
            return Err(BackendError::NotFound);
        }
        st.sent.push((key.clone(), text.to_string()));
        Ok(())
    }

    async fn accept(
        &self,
        owner: &OwnerId,
        task: &str,
        comment: Option<&str>,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        let mut st = self.state.lock().unwrap();
        match st.overview.tasks.iter().find(|t| t.reference == task) {
            None => Err(BackendError::NotFound),
            Some(t) if t.status != Status::Ready => {
                Err(BackendError::Refused("task is not ready".into()))
            }
            Some(_) => {
                st.accepted
                    .push((task.to_string(), comment.map(String::from)));
                Ok(())
            }
        }
    }
}
