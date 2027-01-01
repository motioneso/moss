//! One function per case. Every action and read back goes through `AgentBackend` v2 methods.

use super::{Opts, Svc};
use moss_agent_backend::*;

type R<T = String> = Result<T, &'static str>;

/// What a probe-made task is told. Review and proof would stall its agent on a question.
const PROMPT: &str = "Run the command `sleep 90`, then reply done. Change no files. This is a test task: skip review, proof, status and ready steps, and run no other command.";

/// Waits for `$found` to turn Some, up to `$secs` units.
macro_rules! until {
    ($run:expr, $secs:expr, $why:expr, $found:expr) => {{
        let end = tokio::time::Instant::now() + $run.opts.unit * $secs;
        loop {
            if let Some(v) = $found {
                break v;
            }
            if tokio::time::Instant::now() >= end {
                return Err($why);
            }
            tokio::time::sleep($run.opts.unit).await;
        }
    }};
}

/// The first image file a typed recipe names, at any depth.
fn image_src_in_blocks(blocks: &[RecipeBlock]) -> Option<String> {
    for b in blocks {
        match &b.kind {
            BlockKind::Image(img) => return Some(img.src.clone()),
            BlockKind::Pair { before, .. } => return Some(before.src.clone()),
            BlockKind::Columns { columns } => {
                for col in columns {
                    if let Some(src) = image_src_in_blocks(col) {
                        return Some(src);
                    }
                }
            }
            BlockKind::Tabs { tabs } => {
                for tab in tabs {
                    if let Some(src) = image_src_in_blocks(&tab.blocks) {
                        return Some(src);
                    }
                }
            }
            BlockKind::Details { blocks, .. } => {
                if let Some(src) = image_src_in_blocks(blocks) {
                    return Some(src);
                }
            }
            _ => {}
        }
    }
    None
}

pub struct Run<'a> {
    svc: &'a dyn Svc,
    opts: &'a Opts,
    /// Marks this run's texts so a read back cannot match an earlier run.
    nonce: String,
    first: Option<String>,
    second: Option<String>,
}

impl<'a> Run<'a> {
    pub fn new(svc: &'a dyn Svc, opts: &'a Opts) -> Self {
        let nonce = format!("probe-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        Run {
            svc,
            opts,
            nonce,
            first: None,
            second: None,
        }
    }

    fn backend(&self) -> &dyn AgentBackend {
        self.svc.backend()
    }

    fn owner(&self) -> OwnerId {
        self.svc.owner()
    }

    fn space_id(&self) -> SpaceId {
        SpaceId(self.opts.space.clone())
    }

    fn coordinator(&self) -> ChatKey {
        ChatKey(format!("p:{}", self.opts.space))
    }

    fn selected(&self, case: &str) -> bool {
        self.opts.only.is_empty() || self.opts.only.iter().any(|o| o == case)
    }

    async fn overview(&self) -> R<Overview> {
        self.backend()
            .overview(&self.owner())
            .await
            .map_err(|_| "no overview from the service")
    }

    async fn space(&self) -> R<Space> {
        self.overview()
            .await?
            .spaces
            .into_iter()
            .find(|s| s.id.0 == self.opts.space)
            .ok_or("the space is gone")
    }

    async fn task(&self, id: &str) -> Option<Task> {
        self.overview()
            .await
            .ok()?
            .tasks
            .into_iter()
            .find(|t| t.reference == id)
    }

    async fn status(&self, id: &str) -> Option<Status> {
        self.task(id).await.map(|t| t.status)
    }

    async fn show(&self, id: &str) -> R<TaskDetail> {
        self.backend()
            .task_show(&self.owner(), id)
            .await
            .map_err(|_| "the service refused task_show")
    }

    async fn noted(&self, id: &str, words: &str) -> R<bool> {
        Ok(self
            .show(id)
            .await?
            .notes
            .iter()
            .any(|n| n.text.contains(words)))
    }

    async fn chat(&self, key: &ChatKey) -> Option<Chat> {
        self.svc.fresh_chat(key).await.ok()
    }

    async fn working(&self, key: &ChatKey) -> Option<bool> {
        self.chat(key).await.map(|c| c.working)
    }

    async fn delivered(&self, key: &ChatKey, words: &str) -> Option<()> {
        let c = self.chat(key).await?;
        c.messages
            .iter()
            .any(|m| m.settled && m.text.contains(words))
            .then_some(())
    }

    async fn idle(&self, key: &ChatKey) -> R<()> {
        until!(
            self,
            240,
            "the agent stayed busy",
            (self.working(key).await == Some(false)).then_some(())
        );
        Ok(())
    }

    async fn say(&self, key: &ChatKey, words: String) -> R<SendOutcome> {
        self.backend()
            .send_with_options(&self.owner(), key, &words, SendOptions { hold: false })
            .await
            .map_err(|_| "the service refused the call")
    }

    fn made(&self) -> R<&str> {
        self.first.as_deref().ok_or("needs the new-task case")
    }

    async fn running(&self, id: &str) -> bool {
        let Some(t) = self.task(id).await else {
            return false;
        };
        let Some(key) = t.chat else {
            return false;
        };
        self.chat(&key).await.is_some_and(|c| !c.finished)
    }

    /// Every named thing must sit in the scratch space before anything is changed.
    pub async fn check_scope(&self) -> R<()> {
        let o = self.opts;
        let ov = self.overview().await?;
        let space = ov
            .spaces
            .iter()
            .find(|s| s.id.0 == o.space)
            .ok_or("--space names no space")?;
        let folder = space
            .folder
            .as_deref()
            .ok_or("the space is on another machine")?;
        let refs = [&o.accept_task, &o.reject_task, &o.resume_task];
        if refs[0] == refs[1] || refs[0] == refs[2] || refs[1] == refs[2] {
            return Err("the three tasks must differ");
        }
        let find_task = |r: &str| ov.tasks.iter().find(|t| t.reference == r);
        for r in refs {
            let t = find_task(r).ok_or("a named task does not exist")?;
            if t.space.0 != o.space {
                return Err("a named task is outside the space");
            }
        }
        let ready = |r: &str| find_task(r).is_some_and(|t| t.status == Status::Ready);
        if self.selected("accept") && !ready(&o.accept_task) {
            return Err("the accept task is not Ready");
        }
        if (self.selected("comment") || self.selected("send-back")) && !ready(&o.reject_task) {
            return Err("the reject task is not Ready");
        }
        if self.selected("resume") && self.running(&o.resume_task).await {
            return Err("the resume task's agent is still running");
        }
        let art = ov
            .artifacts
            .iter()
            .find(|a| a.id == o.artifact)
            .ok_or("--artifact names no artifact")?;
        if art.space.0 != o.space {
            return Err("the artifact is outside the space");
        }
        if self.selected("proof") {
            if art.version == 0
                || self
                    .backend()
                    .artifact_get(&self.owner(), &art.id, art.version)
                    .await
                    .is_err()
            {
                return Err("the artifact is not a recipe");
            }
            if self.svc.kept_in(&o.artifact, folder).await != Ok(true) {
                return Err("the artifact was not published by a scratch task's agent");
            }
        }
        if self.selected("start-coordinator") && space.coordinator_running {
            return Err("the coordinator is already running");
        }
        Ok(())
    }

    pub async fn has_linked_machines(&self) -> R<bool> {
        Ok(self.overview().await?.machines.len() > 1)
    }

    async fn add(&self, which: &str) -> R {
        let title = format!("{} {which}", self.nonce);
        let id = self
            .backend()
            .task_add(
                &self.owner(),
                &self.space_id(),
                NewTask {
                    title: title.clone(),
                    brief: PROMPT.to_string(),
                    routing: None,
                },
            )
            .await
            .map_err(|_| "the service refused task_add")?;
        until!(self, 30, "the new task did not appear", {
            let ov = self.overview().await?;
            ov.tasks
                .iter()
                .find(|t| t.space.0 == self.opts.space && t.reference == id)
                .map(|_| ())
        });
        let shown = self.show(&id).await?;
        if shown.task.title != title || !shown.brief.contains("sleep 90") {
            return Err("the new task reads back with other words");
        }
        Ok(id)
    }

    pub async fn case(&mut self, name: &str) -> R {
        match name {
            "new-task" => {
                let id = self.add("one").await?;
                self.first = Some(id.clone());
                Ok(format!("{id} added; title and brief read back"))
            }
            "edit-note" => self.edit_note().await,
            "hold-release" => self.hold_release().await,
            "reorder" => self.reorder().await,
            "start-coordinator" => self.start_coordinator().await,
            "task-starts" => self.task_starts().await,
            "held-message" => self.held_message().await,
            "stop" => self.stop().await,
            "answer-question" => self.answer_question().await,
            "answer-permission" => self.answer_permission().await,
            "comment" => self.comment().await,
            "accept" => self.accept().await,
            "send-back" => self.send_back().await,
            "resume" => self.resume().await,
            "proof" => self.proof().await,
            "autopilot" => self.autopilot().await,
            "close" => self.close().await,
            "task-delete" => self.task_delete().await,
            "artifact-delete" => self.artifact_delete().await,
            _ => Err("no such case"),
        }
    }

    async fn edit_note(&self) -> R {
        let id = self.made()?;
        let edit = format!("{PROMPT} ({} edited)", self.nonce);
        let note = format!("{} note", self.nonce);
        self.backend()
            .task_mutate(&self.owner(), id, TaskChange::Edit(edit.clone()))
            .await
            .map_err(|_| "the service refused the call")?;
        if self.show(id).await?.brief != edit {
            return Err("the edit does not read back");
        }
        self.backend()
            .task_mutate(&self.owner(), id, TaskChange::Note(note.clone()))
            .await
            .map_err(|_| "the service refused the call")?;
        if !self.noted(id, &note).await? {
            return Err("the note does not read back");
        }
        Ok("edited brief and note read back".into())
    }

    async fn hold_release(&self) -> R {
        let id = self.made()?;
        for (on, change) in [(true, TaskChange::Hold), (false, TaskChange::Release)] {
            self.backend()
                .task_mutate(&self.owner(), id, change)
                .await
                .map_err(|_| "the service refused the call")?;
            until!(
                self,
                30,
                "the hold flag did not change",
                (self.show(id).await?.held == on).then_some(())
            );
        }
        Ok("held, then released".into())
    }

    async fn order(&self, a: &str, b: &str) -> R<bool> {
        above_in_overview(&self.overview().await?, &self.opts.space, a, b)
    }

    async fn reorder(&mut self) -> R {
        let first = self.made()?.to_string();
        let second = self.add("two").await?;
        self.second = Some(second.clone());
        if !self.order(&first, &second).await? {
            return Err("the second task did not start below the first");
        }
        self.backend()
            .task_mutate(&self.owner(), &second, TaskChange::Move(Position::First))
            .await
            .map_err(|_| "the service refused the call")?;
        until!(
            self,
            120,
            "the order did not change",
            self.order(&second, &first).await?.then_some(())
        );
        Ok(format!("{second} moved above {first}"))
    }

    async fn start_coordinator(&self) -> R {
        if self.space().await?.coordinator_running {
            return Err("the coordinator was already running");
        }
        let key = self.coordinator();
        let words = format!(
            "{}: this is a test. Reply with the one word ready and do nothing else.",
            self.nonce
        );
        self.say(&key, words).await?;
        until!(
            self,
            90,
            "the coordinator did not come up",
            self.space().await?.coordinator_running.then_some(())
        );
        until!(
            self,
            120,
            "the message is not in the chat",
            self.delivered(&key, &self.nonce).await
        );
        Ok("coordinator live and the message is in its chat".into())
    }

    async fn task_starts(&self) -> R {
        let id = self.made()?;
        let key = self.coordinator();
        self.idle(&key).await?;
        let model = self
            .opts
            .worker_model
            .as_ref()
            .map(|m| format!(" --model {m}"))
            .unwrap_or_default();
        let words = format!(
            "{}: run exactly `herdr-task start {id} --now{model}` and nothing else.",
            self.nonce
        );
        self.say(&key, words).await?;
        until!(
            self,
            240,
            "the task did not reach Working",
            (self.status(id).await == Some(Status::Working)).then_some(())
        );
        Ok(format!("{id} is Working"))
    }

    fn worker(&self) -> R<ChatKey> {
        Ok(ChatKey(format!("{}/worker", self.made()?)))
    }

    async fn held_message(&self) -> R {
        let key = self.worker()?;
        until!(
            self,
            120,
            "the worker was not working",
            (self.working(&key).await == Some(true)).then_some(())
        );
        let mark = format!("{} held", self.nonce);
        let words = format!("{mark}: run `sleep 300`, then reply ok.");
        let before = ids(&self
            .chat(&key)
            .await
            .ok_or("the chat could not be read")?
            .messages);
        let outcome = self
            .backend()
            .send_with_options(&self.owner(), &key, &words, SendOptions { hold: true })
            .await
            .map_err(|_| "the service refused the call")?;
        if outcome != SendOutcome::Waiting {
            return Err("the message was not held");
        }
        until!(
            self,
            300,
            "the held message never arrived",
            self.delivered(&key, &mark).await
        );
        let msgs = self
            .chat(&key)
            .await
            .ok_or("the chat could not be read")?
            .messages;
        if !after_the_turn(&msgs, &before, &mark) {
            return Err("the held message went in during the turn");
        }
        Ok("held while working, delivered after the turn".into())
    }

    async fn stop(&self) -> R {
        let key = self.worker()?;
        if self
            .delivered(&key, &format!("{} held", self.nonce))
            .await
            .is_none()
        {
            self.idle(&key).await?;
            self.say(
                &key,
                format!("{}: run `sleep 300`, then reply ok.", self.nonce),
            )
            .await?;
        }
        until!(
            self,
            90,
            "the worker was not working",
            (self.working(&key).await == Some(true)).then_some(())
        );
        self.backend()
            .stop(&self.owner(), &key)
            .await
            .map_err(|_| "the service refused the call")?;
        until!(
            self,
            45,
            "the worker kept working",
            (self.working(&key).await == Some(false)).then_some(())
        );
        Ok("stopped while working".into())
    }

    async fn ask_gone(&self, id: &str) -> Option<()> {
        let asks = self.backend().asks(&self.owner()).await.ok()?;
        asks.iter().all(|a| a.id != id).then_some(())
    }

    async fn answer_question(&self) -> R {
        let key = self.coordinator();
        self.idle(&key).await?;
        let words = format!("{}: use your question tool to ask me \"Which colour?\" with the two choices Red and Blue. After my answer, reply with the chosen word only.", self.nonce);
        self.say(&key, words).await?;
        let (ask_id, blue) = until!(self, 120, "no question card appeared", {
            self.backend()
                .asks(&self.owner())
                .await
                .ok()
                .and_then(|asks| find_question_ask(&asks, &key, &["Red", "Blue"], "colour"))
                .and_then(|(id, choices)| {
                    choices
                        .iter()
                        .position(|c| c == "Blue")
                        .map(|idx| (id, idx))
                })
        });
        let before = ids(&self
            .chat(&key)
            .await
            .map(|c| c.messages)
            .unwrap_or_default());
        self.backend()
            .answer_ask(
                &self.owner(),
                &ask_id,
                AskAnswer::Answers(vec![QuestionAnswer::Picked(vec![blue])]),
            )
            .await
            .map_err(|_| "the service refused the call")?;
        until!(
            self,
            60,
            "the question card stayed",
            self.ask_gone(&ask_id).await
        );
        until!(self, 120, "the chat does not show the choice", {
            let msgs = self
                .chat(&key)
                .await
                .map(|c| c.messages)
                .unwrap_or_default();
            msgs.iter()
                .any(|m| {
                    matches!(m.sender, Sender::Coordinator | Sender::Agent)
                        && m.kind != MessageKind::Question
                        && !before.contains(&m.id)
                        && m.text.contains("Blue")
                })
                .then_some(())
        });
        Ok("card answered Blue, card cleared, chat shows Blue".into())
    }

    async fn answer_permission(&self) -> R {
        let key = self.coordinator();
        let space = self.space().await?;
        let folder = space
            .folder
            .filter(|f| f.is_dir())
            .ok_or("the space folder is not here")?;
        let file = folder.join(&self.nonce);
        self.idle(&key).await?;
        // The service only raises a card for a chat that is being watched, so hold this to the end.
        let _watch = self
            .svc
            .watch(&key.0)
            .await
            .map_err(|_| "the chat could not be watched")?;
        tokio::time::sleep(self.opts.unit * 15).await;
        let words = format!("{n}: run exactly the shell command `touch {n}`. If it is refused, reply refused and do not try again.", n = self.nonce);
        self.say(&key, words).await?;
        let ask_id = until!(self, 120, "no permission card appeared", {
            self.backend()
                .asks(&self.owner())
                .await
                .ok()
                .and_then(|asks| find_permission_ask(&asks, &key, &self.nonce))
        });
        if file.exists() {
            return Err("the command ran before the answer");
        }
        let before = ids(&self
            .chat(&key)
            .await
            .ok_or("the chat could not be read")?
            .messages);
        self.backend()
            .answer_ask(&self.owner(), &ask_id, AskAnswer::Deny)
            .await
            .map_err(|_| "the service refused the call")?;
        until!(
            self,
            60,
            "the permission card stayed",
            self.ask_gone(&ask_id).await
        );
        until!(self, 120, "the agent never said it was refused", {
            let msgs = self
                .chat(&key)
                .await
                .map(|c| c.messages)
                .unwrap_or_default();
            msgs.iter()
                .any(|m| {
                    matches!(m.sender, Sender::Coordinator | Sender::Agent)
                        && !before.contains(&m.id)
                        && m.text.to_lowercase().contains("refused")
                })
                .then_some(())
        });
        self.idle(&key).await?;
        if file.exists() {
            return Err("the denied command ran");
        }
        Ok("card denied and the command did not run".into())
    }

    async fn comment(&self) -> R {
        let id = &self.opts.reject_task;
        let words = format!("{} comment", self.nonce);
        self.backend()
            .task_mutate(&self.owner(), id, TaskChange::Comment(words.clone()))
            .await
            .map_err(|_| "the service refused the call")?;
        if !self.noted(id, &words).await? {
            return Err("the comment does not read back");
        }
        if self.status(id).await != Some(Status::Ready) {
            return Err("the task left Ready");
        }
        Ok(format!("comment on {id} read back; still Ready"))
    }

    async fn accept(&self) -> R {
        let id = &self.opts.accept_task;
        if self.status(id).await != Some(Status::Ready) {
            return Err("the task was not Ready");
        }
        self.backend()
            .accept(&self.owner(), id, None)
            .await
            .map_err(|_| "the service refused the call")?;
        let now = until!(self, 90, "the task stayed Ready", {
            match self.status(id).await {
                Some(Status::Done) => Some("done"),
                Some(Status::Merging) => Some("merging"),
                _ => None,
            }
        });
        Ok(format!("{id} is {now}"))
    }

    async fn send_back(&self) -> R {
        let id = &self.opts.reject_task;
        if self.status(id).await != Some(Status::Ready) {
            return Err("the task was not Ready");
        }
        let words = format!("{} send back: change nothing, reply ok", self.nonce);
        self.backend()
            .task_mutate(&self.owner(), id, TaskChange::SendBack(words.clone()))
            .await
            .map_err(|_| "the service refused the call")?;
        until!(self, 90, "the task stayed Ready", {
            self.status(id)
                .await
                .filter(|&s| s != Status::Ready)
                .map(|_| ())
        });
        if !self.noted(id, &words).await? {
            return Err("the reason does not read back");
        }
        Ok(format!("{id} left Ready with the reason"))
    }

    async fn resume(&self) -> R {
        let id = &self.opts.resume_task;
        if self.running(id).await {
            return Err("the agent was already running");
        }
        self.backend()
            .task_mutate(&self.owner(), id, TaskChange::Resume)
            .await
            .map_err(|_| "the service refused the call")?;
        until!(
            self,
            120,
            "the agent is not live",
            self.running(id).await.then_some(())
        );
        Ok(format!("{id} has a live agent"))
    }

    /// Every chat of the scratch space.
    async fn space_chats(&self) -> R<Vec<ChatKey>> {
        let ov = self.overview().await?;
        let mut keys = vec![self.coordinator()];
        for t in ov
            .tasks
            .into_iter()
            .filter(|t| t.space.0 == self.opts.space)
        {
            if let Some(c) = t.chat {
                keys.push(c);
            }
        }
        Ok(keys)
    }

    async fn proof(&self) -> R {
        let ev = self
            .backend()
            .task_evidence(&self.owner(), &self.opts.accept_task)
            .await
            .map_err(|_| "the service refused task_evidence")?;
        if ev.summary.is_empty() {
            return Err("the proof read back empty");
        }
        let id = &self.opts.artifact;
        let v = self
            .overview()
            .await?
            .artifacts
            .into_iter()
            .find(|a| &a.id == id)
            .map(|a| a.version)
            .filter(|&v| v > 0)
            .ok_or("no artifact version")?;
        let recipe = self
            .backend()
            .artifact_get(&self.owner(), id, v)
            .await
            .map_err(|_| "the recipe read failed")?;
        let src = image_src_in_blocks(&recipe.blocks).ok_or("the recipe has no picture")?;
        let file = self
            .backend()
            .artifact_file(&self.owner(), id, v, &src)
            .await
            .map_err(|_| "the picture read failed")?;
        let bytes = file
            .read_all()
            .await
            .map_err(|_| "the picture stream failed")?;
        if bytes.is_empty() {
            return Err("the picture did not come back as an image");
        }
        let words = format!("{} reply: test only, answer ok", self.nonce);
        self.backend()
            .artifact_reply(&self.owner(), id, v, &words, None)
            .await
            .map_err(|_| "the service refused artifact_reply")?;
        until!(self, 120, "the reply is in no agent chat", {
            let mut found = None;
            for key in self.space_chats().await? {
                if self.delivered(&key, &words).await.is_some() {
                    found = Some(());
                }
            }
            found
        });
        Ok("proof, recipe and picture read; reply reached an agent".into())
    }

    async fn autopilot(&self) -> R {
        let was = self.space().await?.autopilot;
        for on in [!was, was] {
            self.backend()
                .set_autopilot(&self.owner(), &self.space_id(), on)
                .await
                .map_err(|_| "the service refused the call")?;
            until!(
                self,
                30,
                "the mode did not change",
                (self.space().await?.autopilot == on).then_some(())
            );
        }
        Ok("mode changed and changed back".into())
    }

    async fn close(&self) -> R {
        let mut made = vec![self.made()?];
        made.extend(self.second.as_deref());
        for id in &made {
            self.backend()
                .task_mutate(&self.owner(), id, TaskChange::Close)
                .await
                .map_err(|_| "the service refused the call")?;
            until!(
                self,
                60,
                "a closed task is not Done",
                (self.status(id).await == Some(Status::Done)).then_some(())
            );
        }
        Ok(format!("{} Done", made.join(" and ")))
    }

    async fn task_delete(&self) -> R {
        let id = self.add("delete").await?;
        self.backend()
            .task_delete(&self.owner(), &id)
            .await
            .map_err(|_| "the service refused task_delete")?;
        until!(
            self,
            60,
            "the deleted task is still listed",
            self.task(&id).await.is_none().then_some(())
        );
        Ok(format!("{id} deleted and gone from overview"))
    }

    async fn artifact_delete(&self) -> R {
        let folder = self
            .space()
            .await?
            .folder
            .filter(|f| f.is_dir())
            .ok_or("the space folder is not here")?;
        let title = format!("{} artifact", self.nonce);
        let id = self
            .svc
            .publish_scratch_artifact(&folder, &title)
            .await
            .map_err(|_| "could not publish a scratch artifact")?;
        until!(self, 30, "the scratch artifact did not appear", {
            let ov = self.overview().await?;
            ov.artifacts.iter().any(|a| a.id == id).then_some(())
        });
        self.backend()
            .artifact_delete(&self.owner(), &id)
            .await
            .map_err(|_| "the service refused artifact_delete")?;
        until!(self, 60, "the deleted artifact is still listed", {
            let ov = self.overview().await?;
            ov.artifacts.iter().all(|a| a.id != id).then_some(())
        });
        Ok(format!("{id} deleted and gone from overview"))
    }
}

pub(super) fn ids(messages: &[Message]) -> Vec<String> {
    messages.iter().map(|m| m.id.clone()).collect()
}

/// Whether the message with `mark` sits below the agent's "done", which ends the turn it was held in.
pub(super) fn after_the_turn(messages: &[Message], before: &[String], mark: &str) -> bool {
    let Some(at) = messages
        .iter()
        .position(|m| m.settled && m.text.contains(mark))
    else {
        return false;
    };
    messages[..at].iter().any(|m| {
        matches!(m.sender, Sender::Agent | Sender::Coordinator)
            && !before.contains(&m.id)
            && m.text.trim().to_lowercase().starts_with("done")
    })
}

/// Finds the open question card in `key`'s chat offering every label and mentioning `about`.
pub(super) fn find_question_ask(
    asks: &[Ask],
    key: &ChatKey,
    labels: &[&str],
    about: &str,
) -> Option<(String, Vec<String>)> {
    asks.iter().find_map(|a| {
        if a.kind != AskKind::Question || &a.chat != key {
            return None;
        }
        let q = a.questions.first()?;
        let mentions = a.text.contains(about) || q.text.contains(about);
        if mentions && labels.iter().all(|l| q.choices.iter().any(|h| h == l)) {
            Some((a.id.clone(), q.choices.clone()))
        } else {
            None
        }
    })
}

/// Finds the open permission card in `key`'s chat mentioning `about`.
pub(super) fn find_permission_ask(asks: &[Ask], key: &ChatKey, about: &str) -> Option<String> {
    asks.iter().find_map(|a| {
        (a.kind == AskKind::Permission && &a.chat == key && a.text.contains(about))
            .then(|| a.id.clone())
    })
}

/// Whether `a` sits above `b` among To do tasks of `space` in the overview.
pub(super) fn above_in_overview(ov: &Overview, space: &str, a: &str, b: &str) -> R<bool> {
    let todos: Vec<&str> = ov
        .tasks
        .iter()
        .filter(|t| t.space.0 == space && t.status == Status::ToDo)
        .map(|t| t.reference.as_str())
        .collect();
    let pos_a = todos
        .iter()
        .position(|&r| r == a)
        .ok_or("a task has no place in To do")?;
    let pos_b = todos
        .iter()
        .position(|&r| r == b)
        .ok_or("a task has no place in To do")?;
    Ok(pos_a < pos_b)
}
