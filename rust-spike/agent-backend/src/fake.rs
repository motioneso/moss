//! A scripted backend for tests. It enforces the linked-owner rule like a real one must.

use crate::*;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Mutex;

pub struct FakeBackend {
    owner: OwnerId,
    state: Mutex<State>,
    tx: tokio::sync::broadcast::Sender<Change>,
}

struct DetailData {
    brief: String,
    held: bool,
    notes: Vec<TaskNote>,
}

struct State {
    health: Health,
    overview: Overview,
    local_machine: Option<String>,
    chats: HashMap<ChatKey, Chat>,
    watched: Vec<ChatKey>,
    kept_open: Vec<ChatKey>,
    sent: Vec<(ChatKey, String)>,
    sent_with_options: Vec<(ChatKey, String, SendOptions)>,
    accepted: Vec<(String, Option<String>)>,
    stopped: Vec<ChatKey>,
    task_details: HashMap<String, DetailData>,
    task_evidence: HashMap<String, TaskEvidence>,
    asks: Vec<Ask>,
    answered_asks: Vec<(String, AskAnswer)>,
    unchecked_answers: bool,
    recipes: HashMap<(String, u32), Recipe>,
    artifact_files: HashMap<(String, u32, String), Vec<u8>>,
    artifact_replies: Vec<(String, u32, String, Option<String>)>,
    deleted_tasks: Vec<String>,
    deleted_artifacts: Vec<String>,
    next_task_seq: u32,
    applies_routing: bool,
    added_plans: Vec<Option<SpawnRoutingPlan>>,
    next_error: Option<BackendError>,
}

impl FakeBackend {
    pub fn new(owner: OwnerId, overview: Overview, chats: Vec<Chat>) -> Self {
        let local_machine = overview
            .spaces
            .iter()
            .find(|s| s.folder.is_some())
            .map(|s| s.machine.clone())
            .or_else(|| overview.machines.first().map(|m| m.id.clone()));
        let mut task_details = HashMap::new();
        for t in &overview.tasks {
            task_details.insert(
                t.reference.clone(),
                DetailData {
                    brief: String::new(),
                    held: t.status == Status::OnHold,
                    notes: vec![],
                },
            );
        }
        let (tx, _) = tokio::sync::broadcast::channel(64);
        FakeBackend {
            owner,
            state: Mutex::new(State {
                health: Health::Up {
                    version: "fake".into(),
                },
                overview,
                local_machine,
                chats: chats.into_iter().map(|c| (c.key.clone(), c)).collect(),
                watched: vec![],
                kept_open: vec![],
                sent: vec![],
                sent_with_options: vec![],
                accepted: vec![],
                stopped: vec![],
                task_details,
                task_evidence: HashMap::new(),
                asks: vec![],
                answered_asks: vec![],
                unchecked_answers: false,
                recipes: HashMap::new(),
                artifact_files: HashMap::new(),
                artifact_replies: vec![],
                deleted_tasks: vec![],
                deleted_artifacts: vec![],
                next_task_seq: 1,
                applies_routing: false,
                added_plans: vec![],
                next_error: None,
            }),
            tx,
        }
    }

    pub fn set_health(&self, h: Health) {
        self.state.lock().unwrap().health = h;
        let _ = self.tx.send(Change::Health);
    }

    pub fn set_overview(&self, overview: Overview) {
        self.state.lock().unwrap().overview = overview;
        let _ = self.tx.send(Change::Overview);
    }

    pub fn set_chat(&self, chat: Chat) {
        let key = chat.key.clone();
        self.state.lock().unwrap().chats.insert(key.clone(), chat);
        let _ = self.tx.send(Change::Chat(key));
    }

    pub fn emit_change(&self, change: Change) {
        let _ = self.tx.send(change);
    }

    pub fn set_local_machine(&self, machine: impl Into<String>) {
        self.state.lock().unwrap().local_machine = Some(machine.into());
    }

    pub fn set_task_detail(
        &self,
        task: impl Into<String>,
        brief: impl Into<String>,
        held: bool,
        notes: Vec<TaskNote>,
    ) {
        self.state.lock().unwrap().task_details.insert(
            task.into(),
            DetailData {
                brief: brief.into(),
                held,
                notes,
            },
        );
    }

    pub fn set_evidence(&self, task: impl Into<String>, evidence: TaskEvidence) {
        self.state
            .lock()
            .unwrap()
            .task_evidence
            .insert(task.into(), evidence);
    }

    /// Takes every answer unchecked, so a caller's own checks can be tested.
    pub fn accept_any_answer(&self) {
        self.state.lock().unwrap().unchecked_answers = true;
    }

    pub fn set_asks(&self, asks: Vec<Ask>) {
        self.state.lock().unwrap().asks = asks;
    }

    pub fn set_recipe(&self, id: impl Into<String>, version: u32, recipe: Recipe) {
        self.state
            .lock()
            .unwrap()
            .recipes
            .insert((id.into(), version), recipe);
    }

    pub fn set_artifact_file(
        &self,
        id: impl Into<String>,
        version: u32,
        name: impl Into<String>,
        bytes: Vec<u8>,
    ) {
        self.state
            .lock()
            .unwrap()
            .artifact_files
            .insert((id.into(), version, name.into()), bytes);
    }

    /// Forces the next write call (`send`, `send_with_options`, `accept`, `task_add`,
    /// `task_mutate`, `stop`, `answer_ask`, `set_autopilot`, `artifact_reply`) to fail once.
    pub fn fail_next(&self, err: BackendError) {
        self.state.lock().unwrap().next_error = Some(err);
    }

    pub fn set_applies_routing_plan(&self, on: bool) {
        self.state.lock().unwrap().applies_routing = on;
    }

    /// The plan of every task added, in order.
    pub fn added_plans(&self) -> Vec<Option<SpawnRoutingPlan>> {
        self.state.lock().unwrap().added_plans.clone()
    }

    pub fn sent(&self) -> Vec<(ChatKey, String)> {
        self.state.lock().unwrap().sent.clone()
    }

    pub fn sent_with_options(&self) -> Vec<(ChatKey, String, SendOptions)> {
        self.state.lock().unwrap().sent_with_options.clone()
    }

    pub fn accepted(&self) -> Vec<(String, Option<String>)> {
        self.state.lock().unwrap().accepted.clone()
    }

    pub fn watched(&self) -> Vec<ChatKey> {
        self.state.lock().unwrap().watched.clone()
    }

    pub fn kept_open(&self) -> Vec<ChatKey> {
        self.state.lock().unwrap().kept_open.clone()
    }

    pub fn stopped(&self) -> Vec<ChatKey> {
        self.state.lock().unwrap().stopped.clone()
    }

    pub fn answered_asks(&self) -> Vec<(String, AskAnswer)> {
        self.state.lock().unwrap().answered_asks.clone()
    }

    pub fn artifact_replies(&self) -> Vec<(String, u32, String, Option<String>)> {
        self.state.lock().unwrap().artifact_replies.clone()
    }

    pub fn deleted_tasks(&self) -> Vec<String> {
        self.state.lock().unwrap().deleted_tasks.clone()
    }

    pub fn deleted_artifacts(&self) -> Vec<String> {
        self.state.lock().unwrap().deleted_artifacts.clone()
    }

    pub fn add_artifact(&self, artifact: Artifact, recipe: Option<Recipe>) {
        let mut st = self.state.lock().unwrap();
        if let Some(r) = recipe {
            st.recipes
                .insert((artifact.id.clone(), artifact.version), r);
        }
        st.overview.artifacts.push(artifact);
        let _ = self.tx.send(Change::Overview);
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

    fn take_injected_error(st: &mut State) -> Result<(), BackendError> {
        if let Some(err) = st.next_error.take() {
            return Err(err);
        }
        Ok(())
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

    async fn keep_open(&self, _owner: &OwnerId, key: &ChatKey) -> Result<(), BackendError> {
        self.state.lock().unwrap().kept_open.push(key.clone());
        Ok(())
    }

    fn changes(&self) -> tokio::sync::broadcast::Receiver<Change> {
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
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        match st.overview.tasks.iter_mut().find(|t| t.reference == task) {
            None => Err(BackendError::NotFound),
            Some(t) if t.status != Status::Ready => {
                Err(BackendError::Refused("task is not ready".into()))
            }
            Some(t) => {
                t.status = Status::Done;
                st.accepted
                    .push((task.to_string(), comment.map(String::from)));
                Ok(())
            }
        }
    }

    async fn task_show(&self, owner: &OwnerId, task: &str) -> Result<TaskDetail, BackendError> {
        self.check(owner)?;
        let st = self.state.lock().unwrap();
        let found = st
            .overview
            .tasks
            .iter()
            .find(|t| t.reference == task)
            .cloned()
            .ok_or(BackendError::NotFound)?;
        let detail = st.task_details.get(task);
        Ok(TaskDetail {
            held: detail.map_or(found.status == Status::OnHold, |d| d.held),
            brief: detail.map_or_else(String::new, |d| d.brief.clone()),
            notes: detail.map_or_else(Vec::new, |d| d.notes.clone()),
            task: found,
        })
    }

    async fn applies_routing_plan(&self) -> bool {
        self.state.lock().unwrap().applies_routing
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
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        if !st.overview.spaces.iter().any(|s| s.id == *space) {
            return Err(BackendError::NotFound);
        }
        st.added_plans.push(new.routing.clone());
        let seq = st.next_task_seq;
        st.next_task_seq += 1;
        let reference = format!("T-new-{seq}");
        st.overview.tasks.push(Task {
            reference: reference.clone(),
            title: new.title,
            space: space.clone(),
            status: Status::ToDo,
            status_line: None,
            progress: None,
            needs: None,
            chat: None,
            updated_at: Some(SystemTime::now()),
            done_at: None,
            agent_running: false,
            summary: None,
        });
        st.task_details.insert(
            reference.clone(),
            DetailData {
                brief: new.brief,
                held: false,
                notes: vec![],
            },
        );
        let _ = self.tx.send(Change::Overview);
        Ok(reference)
    }

    async fn task_mutate(
        &self,
        owner: &OwnerId,
        task: &str,
        change: TaskChange,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        let idx = st
            .overview
            .tasks
            .iter()
            .position(|t| t.reference == task)
            .ok_or(BackendError::NotFound)?;
        let current_status = st.overview.tasks[idx].status;
        let space = st.overview.tasks[idx].space.clone();

        match change {
            TaskChange::Hold => {
                st.overview.tasks[idx].status = Status::OnHold;
                st.task_details
                    .entry(task.to_string())
                    .or_insert(DetailData {
                        brief: String::new(),
                        held: true,
                        notes: vec![],
                    })
                    .held = true;
            }
            TaskChange::Release => {
                if st.overview.tasks[idx].status == Status::OnHold {
                    st.overview.tasks[idx].status = Status::ToDo;
                }
                st.task_details
                    .entry(task.to_string())
                    .or_insert(DetailData {
                        brief: String::new(),
                        held: false,
                        notes: vec![],
                    })
                    .held = false;
            }
            TaskChange::Move(pos) => {
                if current_status != Status::ToDo {
                    return Err(BackendError::Refused(
                        "only To do tasks can be reordered".into(),
                    ));
                }
                let todo_indices: Vec<usize> = st
                    .overview
                    .tasks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.space == space && t.status == Status::ToDo)
                    .map(|(i, _)| i)
                    .collect();
                let mut ordered: Vec<Task> = todo_indices
                    .iter()
                    .map(|&i| st.overview.tasks[i].clone())
                    .collect();
                let cur = ordered
                    .iter()
                    .position(|t| t.reference == task)
                    .ok_or(BackendError::NotFound)?;
                let item = ordered.remove(cur);
                let target = match pos {
                    Position::First => 0,
                    Position::Last => ordered.len(),
                    Position::Place(n) => {
                        if n == 0 {
                            return Err(BackendError::Refused("place must be at least 1".into()));
                        }
                        ((n as usize) - 1).min(ordered.len())
                    }
                };
                ordered.insert(target, item);
                for (slot_idx, t) in todo_indices.into_iter().zip(ordered) {
                    st.overview.tasks[slot_idx] = t;
                }
            }
            TaskChange::Comment(text) => {
                if current_status != Status::Ready {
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
                st.task_details
                    .entry(task.to_string())
                    .or_insert(DetailData {
                        brief: String::new(),
                        held: false,
                        notes: vec![],
                    })
                    .notes
                    .push(TaskNote {
                        at: Some(SystemTime::now()),
                        author: Some("person".into()),
                        text,
                    });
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
                st.task_details
                    .entry(task.to_string())
                    .or_insert(DetailData {
                        brief: String::new(),
                        held: false,
                        notes: vec![],
                    })
                    .notes
                    .push(TaskNote {
                        at: Some(SystemTime::now()),
                        author: Some("person".into()),
                        text,
                    });
            }
            TaskChange::SendBack(text) => {
                if current_status != Status::Ready {
                    return Err(BackendError::Refused(
                        "only Ready tasks can be sent back".into(),
                    ));
                }
                if text.chars().count() > MAX_TEXT_CHARS {
                    return Err(BackendError::Refused(format!(
                        "send-back text must be at most {MAX_TEXT_CHARS} characters"
                    )));
                }
                st.overview.tasks[idx].status = Status::Working;
                if !text.trim().is_empty() {
                    st.task_details
                        .entry(task.to_string())
                        .or_insert(DetailData {
                            brief: String::new(),
                            held: false,
                            notes: vec![],
                        })
                        .notes
                        .push(TaskNote {
                            at: Some(SystemTime::now()),
                            author: Some("person".into()),
                            text,
                        });
                }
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
                st.task_details
                    .entry(task.to_string())
                    .or_insert(DetailData {
                        brief: String::new(),
                        held: false,
                        notes: vec![],
                    })
                    .brief = brief;
            }
            TaskChange::Resume => {
                let chat_key = st.overview.tasks[idx]
                    .chat
                    .clone()
                    .unwrap_or_else(|| ChatKey(format!("{task}/worker")));
                st.overview.tasks[idx].chat = Some(chat_key.clone());
                let entry = st.chats.entry(chat_key.clone()).or_insert_with(|| Chat {
                    key: chat_key,
                    program: Some("fake".into()),
                    messages: vec![],
                    working: false,
                    finished: false,
                });
                entry.finished = false;
            }
            TaskChange::Close => {
                st.overview.tasks[idx].status = Status::Done;
                st.overview.tasks[idx].done_at = Some(SystemTime::now());
            }
        }
        let _ = self.tx.send(Change::Overview);
        Ok(())
    }

    async fn task_evidence(
        &self,
        owner: &OwnerId,
        task: &str,
    ) -> Result<TaskEvidence, BackendError> {
        self.check(owner)?;
        let st = self.state.lock().unwrap();
        if !st.overview.tasks.iter().any(|t| t.reference == task) {
            return Err(BackendError::NotFound);
        }
        Ok(st.task_evidence.get(task).cloned().unwrap_or(TaskEvidence {
            summary: String::new(),
            details: String::new(),
            proof: None,
        }))
    }

    async fn stop(&self, owner: &OwnerId, chat: &ChatKey) -> Result<(), BackendError> {
        self.check(owner)?;
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        let c = st.chats.get_mut(chat).ok_or(BackendError::NotFound)?;
        c.working = false;
        st.stopped.push(chat.clone());
        let _ = self.tx.send(Change::Chat(chat.clone()));
        Ok(())
    }

    async fn send_with_options(
        &self,
        owner: &OwnerId,
        chat: &ChatKey,
        text: &str,
        options: SendOptions,
    ) -> Result<SendOutcome, BackendError> {
        self.check(owner)?;
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        let working = st.chats.get(chat).ok_or(BackendError::NotFound)?.working;
        st.sent.push((chat.clone(), text.to_string()));
        st.sent_with_options
            .push((chat.clone(), text.to_string(), options));
        if options.hold && working {
            Ok(SendOutcome::Waiting)
        } else {
            Ok(SendOutcome::Sent)
        }
    }

    async fn asks(&self, owner: &OwnerId) -> Result<Vec<Ask>, BackendError> {
        self.check(owner)?;
        Ok(self.state.lock().unwrap().asks.clone())
    }

    async fn answer_ask(
        &self,
        owner: &OwnerId,
        ask: &str,
        answer: AskAnswer,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        if st.unchecked_answers {
            st.asks.retain(|a| a.id != ask);
            st.answered_asks.push((ask.to_string(), answer));
            return Ok(());
        }
        let pos = st
            .asks
            .iter()
            .position(|a| a.id == ask)
            .ok_or(BackendError::NotFound)?;
        validate_ask_answer(&st.asks[pos], &answer)?;
        st.asks.remove(pos);
        st.answered_asks.push((ask.to_string(), answer));
        let _ = self.tx.send(Change::Overview);
        Ok(())
    }

    async fn set_autopilot(
        &self,
        owner: &OwnerId,
        space: &SpaceId,
        on: bool,
    ) -> Result<(), BackendError> {
        self.check(owner)?;
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        let local = st.local_machine.clone();
        let found = st
            .overview
            .spaces
            .iter_mut()
            .find(|s| s.id == *space)
            .ok_or(BackendError::NotFound)?;
        if local.as_deref() != Some(found.machine.as_str()) {
            return Err(BackendError::Refused(AUTOPILOT_OTHER_MACHINE.into()));
        }
        found.autopilot = on;
        let _ = self.tx.send(Change::Overview);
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
        let st = self.state.lock().unwrap();
        if !st.overview.artifacts.iter().any(|a| a.id == id) {
            return Err(BackendError::NotFound);
        }
        st.recipes
            .get(&(id.to_string(), version))
            .cloned()
            .ok_or(BackendError::NotFound)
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
        let bytes = {
            let st = self.state.lock().unwrap();
            if !st.overview.artifacts.iter().any(|a| a.id == id) {
                return Err(BackendError::NotFound);
            }
            st.artifact_files
                .get(&(id.to_string(), version, name.to_string()))
                .cloned()
                .ok_or(BackendError::NotFound)?
        };
        let stream: ByteStream = Box::pin(Cursor::new(bytes));
        sniff_artifact_stream(stream).await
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
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        if !st.overview.artifacts.iter().any(|a| a.id == id) {
            return Err(BackendError::NotFound);
        }
        st.artifact_replies.push((
            id.to_string(),
            version,
            text.to_string(),
            block.map(String::from),
        ));
        Ok(())
    }

    async fn task_delete(&self, owner: &OwnerId, task: &str) -> Result<(), BackendError> {
        self.check(owner)?;
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        let pos = st
            .overview
            .tasks
            .iter()
            .position(|t| t.reference == task)
            .ok_or(BackendError::NotFound)?;
        st.overview.tasks.remove(pos);
        st.task_details.remove(task);
        st.task_evidence.remove(task);
        st.deleted_tasks.push(task.to_string());
        let _ = self.tx.send(Change::Overview);
        Ok(())
    }

    async fn artifact_delete(&self, owner: &OwnerId, id: &str) -> Result<(), BackendError> {
        self.check(owner)?;
        validate_artifact_id(id)?;
        let mut st = self.state.lock().unwrap();
        Self::take_injected_error(&mut st)?;
        let before = st.overview.artifacts.len();
        st.overview.artifacts.retain(|a| a.id != id);
        if st.overview.artifacts.len() == before {
            return Err(BackendError::NotFound);
        }
        st.recipes.retain(|(aid, _), _| aid != id);
        st.artifact_files.retain(|(aid, _, _), _| aid != id);
        st.deleted_artifacts.push(id.to_string());
        let _ = self.tx.send(Change::Overview);
        Ok(())
    }
}
