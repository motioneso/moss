// Memory is recalled for every message, searching with that message's own words.
use super::*;
use crate::chat_saved::{ChatStore, Memory, Outcome, Replay, View};
use moss_shell_contract::{ChatThreadSummary, StepStatus};
use crate::chat_provenance::ProvenancePort;
use uuid::Uuid;

/// Remembers what the person said, and recalls it when a later message asks about it.
struct Remembers {
    inner: Memory,
    saved: Mutex<Vec<String>>,
    searched: Mutex<Vec<String>>,
}
impl ChatStore for Remembers {
    fn view(&self) -> Result<View, String> {
        self.inner.view()
    }
    fn current(&self) -> Result<Uuid, String> {
        Ok(Uuid::from_u128(7))
    }
    fn begin_turn(&self, text: &str, turn: &str) -> Result<Uuid, String> {
        self.inner.begin_turn(text, turn)?;
        if let Some(fact) = text.strip_prefix("Remember: ") {
            self.saved.lock().unwrap().push(fact.to_owned());
        }
        self.current()
    }
    fn finish_turn(&self, thread: Uuid, turn: &str, outcome: Outcome<'_>) -> Result<(), String> {
        self.inner.finish_turn(thread, turn, outcome)
    }
    fn finish_turn_with_steps(
        &self,
        thread: Uuid,
        turn: &str,
        outcome: Outcome<'_>,
        steps: &[moss_shell_contract::ChatStep],
    ) -> Result<(), String> {
        self.inner.finish_turn_with_steps(thread, turn, outcome, steps)
    }
    fn record_mute(&self, _: Uuid, _: &moss_shell_contract::MuteResult) -> Result<(), String> {
        unreachable!()
    }
    fn recall_for_turn(&self, question: &str) -> Result<moss_chat_store::Recall, String> {
        self.searched.lock().unwrap().push(question.to_owned());
        let saved = self.saved.lock().unwrap();
        let hits: Vec<String> = saved
            .iter()
            .filter(|f| {
                f.split_whitespace()
                    .any(|w| w.len() > 3 && question.contains(w))
            })
            .cloned()
            .collect();
        Ok(moss_chat_store::Recall {
            text: if hits.is_empty() {
                String::new()
            } else {
                crate::chat_replay::memory_seed(&[], &hits)
            },
            count: hits.len(),
            // A fact that says "imported" stands for a passage from a chat with no record.
            unknown_history: hits.iter().any(|h| h.contains("imported")),
        })
    }
    fn replay(&self, _: Uuid) -> Result<Replay, String> {
        Ok(Replay::Nothing)
    }
    fn rollover(&self, _: Uuid) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn threads(&self) -> Result<Vec<ChatThreadSummary>, String> {
        Ok(vec![])
    }
    fn open_side_chat(&self) -> Result<View, String> {
        Err("unused".into())
    }
    fn select(&self, _: Uuid) -> Result<Option<View>, String> {
        Ok(None)
    }
}

/// Sends one message and returns the text the agent was handed.
fn ask_once(rig: &Rig, data: &RunnerShellData, text: &str) -> (String, Vec<moss_shell_contract::ChatStep>) {
    let listener = rig.listener.try_clone().unwrap();
    let task = std::thread::spawn(move || {
        let mut runner = Runner::accept(&listener);
        let prompt = runner.chat["text"].as_str().unwrap().to_owned();
        runner.send(json!({"event":"done","text":"ok"}));
        prompt
    });
    data.send_message(&SendMessage {
        text: text.into(),
        ..Default::default()
    })
    .unwrap();
    let prompt = task.join().unwrap();
    let thread = wait_for(data, "the answer", |t| !t.running);
    let steps = thread
        .messages
        .last()
        .map(|m| m.steps.clone())
        .unwrap_or_default();
    (prompt, steps)
}

#[test]
fn a_saved_fact_is_recalled_on_a_later_message_and_shown_as_a_step() {
    let rig = Rig::new();
    let store = Arc::new(Remembers {
        inner: Memory::default(),
        saved: Mutex::new(Vec::new()),
        searched: Mutex::new(Vec::new()),
    });
    let data = RunnerShellData::with_store(
        rig.root.clone(),
        ME.into(),
        Arc::new(Tools(Default::default())),
        Limits::default(),
        store.clone(),
    );
    let (first, steps) = ask_once(&rig, &data, "Remember: my dog is called Biscuit");
    assert!(!first.contains("<memory>"));
    assert!(steps.is_empty(), "nothing found shows no step");

    let (later, steps) = ask_once(&rig, &data, "What is my dog called?");
    assert!(later.contains("<memory>") && later.contains("my dog is called Biscuit"));
    assert!(later.ends_with("What is my dog called?"));
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].text, "Recalled 1 memory");
    assert_eq!(steps[0].status, StepStatus::Done);

    let (unrelated, steps) = ask_once(&rig, &data, "Tell me a joke");
    assert!(!unrelated.contains("Biscuit") && steps.is_empty());
    // Each message searched with its own words.
    assert_eq!(
        store.searched.lock().unwrap().as_slice(),
        [
            "Remember: my dog is called Biscuit",
            "What is my dog called?",
            "Tell me a joke"
        ]
    );
}

#[test]
fn only_a_passage_from_a_chat_of_unknown_history_marks_the_conversation() {
    let rig = Rig::new();
    let store = Arc::new(Remembers {
        inner: Memory::default(),
        saved: Mutex::new(Vec::new()),
        searched: Mutex::new(Vec::new()),
    });
    let provenance = crate::chat_provenance::MemoryProvenance::clean();
    let data = RunnerShellData::with_store(
        rig.root.clone(),
        ME.into(),
        Arc::new(Tools(Default::default())),
        Limits::default(),
        store.clone(),
    )
    .with_provenance(provenance.clone());
    let thread = Uuid::from_u128(7);
    ask_once(&rig, &data, "Remember: my dog is called Biscuit");
    let (known, _) = ask_once(&rig, &data, "What is my dog called?");
    assert!(known.contains("Biscuit"));
    assert!(!provenance.is_tainted(thread), "a known-clean chat never marks");

    ask_once(&rig, &data, "Remember: my cat is called Mittens (imported)");
    let (old, _) = ask_once(&rig, &data, "What is my cat called, Mittens?");
    assert!(old.contains("Mittens"));
    assert!(provenance.is_tainted(thread), "unknown history marks the chat");
}
