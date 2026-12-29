//! One function per case. A write counts only once a second call shows it.

use super::{Opts, Svc};
use moss_agent_backend::herdr::snapshot::absolute_folder;
use serde_json::{json, Value};
use std::path::PathBuf;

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

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn by_id<'a>(snap: &'a Value, key: &str, id: &str) -> Option<&'a Value> {
    list(snap, key).find(|x| text(x, "id") == id)
}

/// The first image file a recipe names, at any depth.
fn image_src(v: &Value) -> Option<String> {
    match v {
        Value::Object(o) => match (o.get("type").and_then(Value::as_str), o.get("src")) {
            (Some("image"), Some(Value::String(s))) => Some(s.clone()),
            (Some("pair"), _) => v
                .pointer("/before/src")
                .and_then(Value::as_str)
                .map(String::from),
            _ => o.values().find_map(image_src),
        },
        Value::Array(a) => a.iter().find_map(image_src),
        _ => None,
    }
}

fn is_image(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG")
        || b.starts_with(&[0xff, 0xd8, 0xff])
        || b.starts_with(b"GIF8")
        || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"))
}

fn url_path(src: &str) -> String {
    src.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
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

    fn coordinator(&self) -> String {
        format!("p:{}", self.opts.space)
    }

    fn selected(&self, case: &str) -> bool {
        self.opts.only.is_empty() || self.opts.only.iter().any(|o| o == case)
    }

    async fn snap(&self) -> R<Value> {
        self.svc
            .snapshot()
            .await
            .map_err(|_| "no snapshot from the service")
    }

    async fn place(&self) -> R<Value> {
        by_id(&self.snap().await?, "places", &self.opts.space)
            .cloned()
            .ok_or("the space is gone")
    }

    async fn task(&self, id: &str) -> Option<Value> {
        by_id(&self.svc.snapshot().await.ok()?, "tasks", id).cloned()
    }

    async fn status(&self, id: &str) -> String {
        self.task(id)
            .await
            .map(|t| text(&t, "status").to_string())
            .unwrap_or_default()
    }

    /// Every named thing must sit in the scratch space before anything is changed.
    pub async fn check_scope(&self) -> R<()> {
        let o = self.opts;
        let snap = self.snap().await?;
        let place = by_id(&snap, "places", &o.space).ok_or("--space names no space")?;
        let here = list(&snap, "machines")
            .find(|m| m["here"] == json!(true))
            .ok_or("no local machine")?;
        if place["machine"] != here["machine"] {
            return Err("the space is on another machine");
        }
        let refs = [&o.accept_task, &o.reject_task, &o.resume_task];
        if refs[0] == refs[1] || refs[0] == refs[2] || refs[1] == refs[2] {
            return Err("the three tasks must differ");
        }
        for r in refs {
            let t = by_id(&snap, "tasks", r).ok_or("a named task does not exist")?;
            if text(t, "place") != o.space {
                return Err("a named task is outside the space");
            }
        }
        let ready =
            |r: &str| by_id(&snap, "tasks", r).is_some_and(|t| text(t, "status") == "ready");
        if self.selected("accept") && !ready(&o.accept_task) {
            return Err("the accept task is not Ready");
        }
        if (self.selected("comment") || self.selected("send-back")) && !ready(&o.reject_task) {
            return Err("the reject task is not Ready");
        }
        if self.selected("resume") {
            let t = by_id(&snap, "tasks", &o.resume_task).ok_or("a named task does not exist")?;
            if t.pointer("/agent/running") == Some(&json!(true)) {
                return Err("the resume task's agent is still running");
            }
        }
        let a = by_id(&snap, "artifacts", &o.artifact).ok_or("--artifact names no artifact")?;
        if text(a, "place") != o.space {
            return Err("the artifact is outside the space");
        }
        if text(a, "kind") != "recipe" {
            return Err("the artifact is not a recipe");
        }
        if let Some(t) = a["task"].as_str() {
            if by_id(&snap, "tasks", t).is_none_or(|t| text(t, "place") != o.space) {
                return Err("the artifact's task is outside the space");
            }
        }
        // A reply goes to whichever agent published the artifact, wherever that agent works.
        let folder = place
            .get("where")
            .or_else(|| place.get("cwd"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if self.selected("proof") && self.svc.kept_in(&o.artifact, folder).await != Ok(true) {
            return Err("the artifact was not published by a scratch task's agent");
        }
        if self.selected("start-coordinator")
            && place.pointer("/assistantTab/live") == Some(&json!(true))
        {
            return Err("the coordinator is already running");
        }
        Ok(())
    }

    pub async fn has_linked_machines(&self) -> R<bool> {
        Ok(list(&self.snap().await?, "machines").any(|m| m["here"] != json!(true)))
    }

    async fn act(&self, body: Value) -> R<Value> {
        let v = self
            .svc
            .action(body)
            .await
            .map_err(|_| "the service refused the call")?;
        if v.get("ok") == Some(&json!(false)) {
            return Err("the service answered ok: false");
        }
        Ok(v)
    }

    async fn show(&self, id: &str) -> R<Value> {
        self.act(json!({"type": "task-show", "task": id})).await
    }

    async fn noted(&self, id: &str, words: &str) -> R<bool> {
        Ok(list(&self.show(id).await?, "notes").any(|n| text(n, "text").contains(words)))
    }

    async fn messages(&self, key: &str) -> Option<Vec<Value>> {
        let c = self.svc.chat(key).await.ok()?;
        Some(list(&c, "messages").cloned().collect())
    }

    async fn working(&self, key: &str) -> Option<bool> {
        self.svc
            .chat(key)
            .await
            .ok()
            .map(|c| c["working"] == json!(true))
    }

    /// The message with `words` that is past any queue.
    async fn delivered(&self, key: &str, words: &str) -> Option<()> {
        let m = self.messages(key).await?;
        m.iter()
            .any(|m| text(m, "text").contains(words) && m["waiting"] != json!(true))
            .then_some(())
    }

    async fn idle(&self, key: &str) -> R<()> {
        until!(
            self,
            240,
            "the agent stayed busy",
            (self.working(key).await == Some(false)).then_some(())
        );
        Ok(())
    }

    async fn say(&self, key: &str, words: String) -> R<Value> {
        self.act(json!({"type": "send", "chat": key, "text": words}))
            .await
    }

    fn made(&self) -> R<&str> {
        self.first.as_deref().ok_or("needs the new-task case")
    }

    async fn card(&self, key: &str, labels: &[&str], about: &str) -> Option<(String, Vec<String>)> {
        card_in(&self.svc.snapshot().await.ok()?, key, labels, about)
    }

    async fn card_gone(&self, id: &str) -> Option<()> {
        let snap = self.svc.snapshot().await.ok()?;
        by_id(&snap, "needs", id).is_none().then_some(())
    }

    async fn add(&self, which: &str) -> R {
        let title = format!("{} {which}", self.nonce);
        self.act(
            json!({"type": "task-add", "place": self.opts.space, "title": title, "prompt": PROMPT}),
        )
        .await?;
        let id = until!(self, 30, "the new task did not appear", {
            let snap = self.snap().await?;
            let found = list(&snap, "tasks")
                .find(|t| text(t, "place") == self.opts.space && text(t, "name") == title)
                .map(|t| text(t, "id").to_string());
            found
        });
        let shown = self.show(&id).await?;
        if text(&shown, "title") != title || !text(&shown, "prompt").contains("sleep 90") {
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
            _ => Err("no such case"),
        }
    }

    async fn edit_note(&self) -> R {
        let id = self.made()?;
        let edit = format!("{PROMPT} ({} edited)", self.nonce);
        let note = format!("{} note", self.nonce);
        self.act(json!({"type": "task-edit", "task": id, "text": edit}))
            .await?;
        if text(&self.show(id).await?, "prompt") != edit {
            return Err("the edit does not read back");
        }
        self.act(json!({"type": "task-note", "task": id, "text": note}))
            .await?;
        if !self.noted(id, &note).await? {
            return Err("the note does not read back");
        }
        Ok("edited brief and note read back".into())
    }

    async fn hold_release(&self) -> R {
        let id = self.made()?;
        for on in [true, false] {
            self.act(json!({"type": "task-hold", "task": id, "on": on}))
                .await?;
            until!(
                self,
                30,
                "the hold flag did not change",
                (self.show(id).await?["held"] == json!(on)).then_some(())
            );
        }
        Ok("held, then released".into())
    }

    async fn order(&self, a: &str, b: &str) -> R<bool> {
        above(&self.snap().await?, a, b)
    }

    async fn reorder(&mut self) -> R {
        let first = self.made()?.to_string();
        let second = self.add("two").await?;
        self.second = Some(second.clone());
        if !self.order(&first, &second).await? {
            return Err("the second task did not start below the first");
        }
        self.act(json!({"type": "task-move", "task": second, "to": "first"}))
            .await?;
        until!(
            self,
            120,
            "the order did not change",
            self.order(&second, &first).await?.then_some(())
        );
        Ok(format!("{second} moved above {first}"))
    }

    async fn start_coordinator(&self) -> R {
        if self.place().await?.pointer("/assistantTab/live") == Some(&json!(true)) {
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
            (self.place().await?.pointer("/assistantTab/live") == Some(&json!(true))).then_some(())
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
            (self.status(id).await == "work").then_some(())
        );
        Ok(format!("{id} is Working"))
    }

    fn worker(&self) -> R<String> {
        Ok(format!("{}/worker", self.made()?))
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
            .messages(&key)
            .await
            .ok_or("the chat could not be read")?);
        let sent = self
            .act(json!({"type": "send", "chat": key, "text": words, "hold": true}))
            .await?;
        if sent["waiting"] != json!(true) {
            return Err("the message was not held");
        }
        until!(
            self,
            300,
            "the held message never arrived",
            self.delivered(&key, &mark).await
        );
        if !after_the_turn(
            &self
                .messages(&key)
                .await
                .ok_or("the chat could not be read")?,
            &before,
            &mark,
        ) {
            return Err("the held message went in during the turn");
        }
        Ok("held while working, delivered after the turn".into())
    }

    async fn stop(&self) -> R {
        let key = self.worker()?;
        // Without the held message the first sleep could end by itself and read as stopped.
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
        self.act(json!({"type": "stop", "chat": key})).await?;
        // Well inside the worker's 300 s sleep, so the turn cannot just have ended.
        until!(
            self,
            45,
            "the worker kept working",
            (self.working(&key).await == Some(false)).then_some(())
        );
        Ok("stopped while working".into())
    }

    async fn answer_question(&self) -> R {
        let key = self.coordinator();
        self.idle(&key).await?;
        let words = format!("{}: use your question tool to ask me \"Which colour?\" with the two choices Red and Blue. After my answer, reply with the chosen word only.", self.nonce);
        self.say(&key, words).await?;
        let (card, choices) = until!(
            self,
            120,
            "no question card appeared",
            self.card(&key, &["Red", "Blue"], "colour").await
        );
        let before: Vec<Value> = self
            .messages(&key)
            .await
            .unwrap_or_default()
            .iter()
            .map(|m| m["id"].clone())
            .collect();
        let blue = choices
            .iter()
            .position(|c| c == "Blue")
            .ok_or("no Blue choice")?;
        self.act(json!({"type": "answer", "question": card, "choices": [blue]}))
            .await?;
        until!(
            self,
            60,
            "the question card stayed",
            self.card_gone(&card).await
        );
        until!(self, 120, "the chat does not show the choice", {
            let m = self.messages(&key).await.unwrap_or_default();
            m.iter()
                .any(|m| {
                    text(m, "who") == "agent"
                        && m["question"].is_null()
                        && !before.contains(&m["id"])
                        && text(m, "text").contains("Blue")
                })
                .then_some(())
        });
        Ok("card answered Blue, card cleared, chat shows Blue".into())
    }

    async fn answer_permission(&self) -> R {
        let key = self.coordinator();
        let place = self.place().await?;
        let raw = place
            .get("where")
            .or_else(|| place.get("cwd"))
            .and_then(Value::as_str)
            .ok_or("the space has no folder")?;
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("no home folder")?;
        let folder = absolute_folder(raw, &home)
            .filter(|f| f.is_dir())
            .ok_or("the space folder is not here")?;
        let file = folder.join(&self.nonce);
        self.idle(&key).await?;
        // The service only raises a card for a chat that is being watched, so hold this to the end.
        let _watch = self
            .svc
            .watch(&key)
            .await
            .map_err(|_| "the chat could not be watched")?;
        tokio::time::sleep(self.opts.unit * 15).await;
        let words = format!("{n}: run exactly the shell command `touch {n}`. If it is refused, reply refused and do not try again.", n = self.nonce);
        self.say(&key, words).await?;
        let (card, _) = until!(
            self,
            120,
            "no permission card appeared",
            self.card(&key, &["Allow", "Deny"], &self.nonce).await
        );
        if file.exists() {
            return Err("the command ran before the answer");
        }
        let before = ids(&self
            .messages(&key)
            .await
            .ok_or("the chat could not be read")?);
        self.act(json!({"type": "answer", "question": card, "choice": 1}))
            .await?;
        until!(
            self,
            60,
            "the permission card stayed",
            self.card_gone(&card).await
        );
        until!(self, 120, "the agent never said it was refused", {
            let m = self.messages(&key).await.unwrap_or_default();
            m.iter()
                .any(|m| {
                    text(m, "who") == "agent"
                        && !before.contains(&m["id"])
                        && text(m, "text").to_lowercase().contains("refused")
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
        self.act(json!({"type": "task-comment", "task": id, "text": words}))
            .await?;
        if !self.noted(id, &words).await? {
            return Err("the comment does not read back");
        }
        if self.status(id).await != "ready" {
            return Err("the task left Ready");
        }
        Ok(format!("comment on {id} read back; still Ready"))
    }

    async fn accept(&self) -> R {
        let id = &self.opts.accept_task;
        if self.status(id).await != "ready" {
            return Err("the task was not Ready");
        }
        self.act(json!({"type": "accept", "task": id})).await?;
        let now = until!(self, 90, "the task stayed Ready", {
            let s = self.status(id).await;
            matches!(s.as_str(), "done" | "merging").then_some(s)
        });
        Ok(format!("{id} is {now}"))
    }

    async fn send_back(&self) -> R {
        let id = &self.opts.reject_task;
        if self.status(id).await != "ready" {
            return Err("the task was not Ready");
        }
        let words = format!("{} send back: change nothing, reply ok", self.nonce);
        self.act(json!({"type": "task-reject", "task": id, "text": words}))
            .await?;
        until!(self, 90, "the task stayed Ready", {
            let s = self.status(id).await;
            (!s.is_empty() && s != "ready").then_some(())
        });
        if !self.noted(id, &words).await? {
            return Err("the reason does not read back");
        }
        Ok(format!("{id} left Ready with the reason"))
    }

    async fn running(&self, id: &str) -> bool {
        self.task(id)
            .await
            .is_some_and(|t| t.pointer("/agent/running") == Some(&json!(true)))
    }

    async fn resume(&self) -> R {
        let id = &self.opts.resume_task;
        if self.running(id).await {
            return Err("the agent was already running");
        }
        self.act(json!({"type": "task-resume", "chat": format!("{id}/worker")}))
            .await?;
        until!(
            self,
            120,
            "the agent is not live",
            self.running(id).await.then_some(())
        );
        Ok(format!("{id} has a live agent"))
    }

    /// Every chat of the scratch space.
    async fn space_chats(&self) -> R<Vec<String>> {
        let snap = self.snap().await?;
        let mut keys = vec![self.coordinator()];
        keys.extend(
            list(&snap, "tasks")
                .filter(|t| text(t, "place") == self.opts.space)
                .filter_map(|t| {
                    t.pointer("/agent/chat")
                        .and_then(Value::as_str)
                        .map(String::from)
                }),
        );
        Ok(keys)
    }

    async fn proof(&self) -> R {
        let evidence = self
            .act(json!({"type": "evidence", "task": self.opts.accept_task}))
            .await?;
        if evidence
            .pointer("/evidence/summary")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            return Err("the proof read back empty");
        }
        let id = &self.opts.artifact;
        let v = by_id(&self.snap().await?, "artifacts", id)
            .and_then(|a| a["v"].as_u64())
            .ok_or("no artifact version")?;
        let (code, body) = self
            .svc
            .get(&format!("/api/artifacts/{id}/recipe?v={v}"))
            .await
            .map_err(|_| "the recipe read failed")?;
        let recipe: Value =
            serde_json::from_slice(&body).map_err(|_| "the recipe is not readable")?;
        if code != 200 {
            return Err("the recipe read was refused");
        }
        let src = image_src(&recipe).ok_or("the recipe has no picture")?;
        let path = format!("/api/artifacts/{id}/file/{}?v={v}", url_path(&src));
        let (code, bytes) = self
            .svc
            .get(&path)
            .await
            .map_err(|_| "the picture read failed")?;
        if code != 200 || !is_image(&bytes) {
            return Err("the picture did not come back as an image");
        }
        let words = format!("{} reply: test only, answer ok", self.nonce);
        self.act(json!({"type": "artifact-say", "artifact": id, "v": v, "text": words}))
            .await?;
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
        let was = text(&self.place().await?, "mode").to_string();
        let other = match was.as_str() {
            "regular" => "autopilot",
            "autopilot" => "regular",
            _ => return Err("the space shows no mode"),
        };
        for mode in [other, was.as_str()] {
            self.act(json!({"type": "mode", "place": self.opts.space, "mode": mode}))
                .await?;
            until!(
                self,
                30,
                "the mode did not change",
                (text(&self.place().await?, "mode") == mode).then_some(())
            );
        }
        Ok("mode changed and changed back".into())
    }

    async fn close(&self) -> R {
        let mut made = vec![self.made()?];
        made.extend(self.second.as_deref());
        for id in &made {
            self.act(json!({"type": "close", "chat": format!("{id}/worker")}))
                .await?;
            until!(
                self,
                60,
                "a closed task is not Done",
                (self.status(id).await == "done").then_some(())
            );
        }
        Ok(format!("{} Done", made.join(" and ")))
    }
}

pub(super) fn ids(messages: &[Value]) -> Vec<Value> {
    messages.iter().map(|m| m["id"].clone()).collect()
}

/// Whether the message with `mark` sits below the agent's "done", which ends the turn it was held in.
pub(super) fn after_the_turn(messages: &[Value], before: &[Value], mark: &str) -> bool {
    let Some(at) = messages
        .iter()
        .position(|m| text(m, "text").contains(mark) && m["waiting"] != json!(true))
    else {
        return false;
    };
    messages[..at].iter().any(|m| {
        text(m, "who") == "agent"
            && !before.contains(&m["id"])
            && text(m, "text").trim().to_lowercase().starts_with("done")
    })
}

/// The open card in `key`'s chat that offers every label and mentions `about`. An agent can hold
/// other cards at the same time, and answering one of those proves nothing.
pub(super) fn card_in(
    snap: &Value,
    key: &str,
    labels: &[&str],
    about: &str,
) -> Option<(String, Vec<String>)> {
    list(snap, "needs").find_map(|n| {
        let have: Vec<String> = n
            .pointer("/question/choices")
            .and_then(Value::as_array)?
            .iter()
            .map(|c| text(c, "label").to_string())
            .collect();
        let mine = text(n, "chat") == key && n.to_string().contains(about);
        (mine && labels.iter().all(|l| have.iter().any(|h| h == l)))
            .then(|| (text(n, "id").to_string(), have))
    })
}

/// Whether `a` sits above `b` in To do. The snapshot keeps its list order and numbers each place.
pub(super) fn above(snap: &Value, a: &str, b: &str) -> R<bool> {
    let at = |id| {
        by_id(snap, "tasks", id)
            .and_then(|t| t.pointer("/slot/at"))
            .and_then(Value::as_u64)
            .ok_or("a task has no place in To do")
    };
    Ok(at(a)? < at(b)?)
}
