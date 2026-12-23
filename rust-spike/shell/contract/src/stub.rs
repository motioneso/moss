use std::sync::Mutex;

use crate::*;

/// Sample messages kept before the oldest are dropped.
pub const STUB_HISTORY_LIMIT: usize = 200;

/// One sample conversation shared by every browser that reaches this server.
pub struct StubShellData {
    messages: Mutex<Vec<ChatMessage>>,
    next_id: Mutex<usize>,
    warned: std::sync::atomic::AtomicBool,
}

impl Default for StubShellData {
    fn default() -> Self {
        Self {
            messages: Mutex::new(vec![ChatMessage {
                id: "m1".into(),
                role: ChatRole::Assistant,
                attachments: Vec::new(),
                failed: false,
                mute: None,
                steps: Vec::new(),
                job: None,
                text: "Morning. Your day is light: one planning block and a call at two. \
                       I moved the grocery run to after the call so it doesn't clash."
                    .into(),
            }]),
            next_id: Mutex::new(1),
            warned: Default::default(),
        }
    }
}

fn link(path: &str, label: &str, icon: &str) -> NavLink {
    NavLink {
        path: path.into(),
        label: label.into(),
        icon: icon.into(),
        unread: 0,
    }
}

impl ShellData for StubShellData {
    fn shell(&self) -> ShellView {
        ShellView {
            assistant_name: "Moss".into(),
            account: Account {
                display_name: "Sam Rivera".into(),
                unread_notifications: 2,
                owner_id: String::new(),
                is_admin: false,
                twelve_hour_clock: false,
            },
            nav: vec![
                NavSection {
                    label: None,
                    links: vec![
                        link("/today", "Today", "house"),
                        link("/agents", "Agents", "bot"),
                        link("/workshop", "The Workshop", "wrench"),
                    ],
                },
                NavSection {
                    label: Some("Plan".into()),
                    links: vec![
                        link("/tasks", "Tasks", "square-check-big"),
                        link("/calendar", "Calendar", "calendar-days"),
                        link("/meetings", "Meetings", "mic"),
                    ],
                },
                NavSection {
                    label: Some("Your world".into()),
                    links: vec![
                        link("/news", "News", "newspaper"),
                        link("/sports", "Sports", "trophy"),
                        link("/wellness", "Wellness", "heart-pulse"),
                    ],
                },
            ],
            chat_unread: 1,
            sample_data: true,
            settings: crate::settings::settings_groups(false, Default::default()),
        }
    }

    fn chat_thread(&self) -> ChatThread {
        ChatThread {
            status: "Sample replies only".into(),
            model_label: "Sample model".into(),
            messages: self.messages.lock().expect("stub lock").clone(),
            running: false,
            approvals: Vec::new(),
            completed: Vec::new(),
            live: None,
            active_job: None,
            queued: Vec::new(),
        }
    }

    fn decide_approval(&self, _: &str, _: &str, _: Decision) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }

    fn send_message(&self, message: &SendMessage) -> Result<ChatThread, ChatError> {
        let mut messages = self.messages.lock().expect("stub lock");
        if message.fresh_conversation {
            messages.clear();
        }
        let mut next_id = self.next_id.lock().expect("stub lock");
        let n = *next_id;
        *next_id += 2;
        messages.push(ChatMessage {
            id: format!("m{}", n + 1),
            role: ChatRole::User,
            attachments: Vec::new(),
            failed: false,
            mute: None,
            steps: Vec::new(),
            job: None,
            text: message.text.clone(),
        });
        messages.push(ChatMessage {
            id: format!("m{}", n + 2),
            role: ChatRole::Assistant,
            attachments: Vec::new(),
            failed: false,
            mute: None,
            steps: Vec::new(),
            job: None,
            text: "This is a sample reply. Real answers arrive when the chat runner is ported."
                .into(),
        });
        if messages.len() > STUB_HISTORY_LIMIT {
            let excess = messages.len() - STUB_HISTORY_LIMIT;
            messages.drain(..excess);
            if !self.warned.swap(true, std::sync::atomic::Ordering::Relaxed) {
                eprintln!(
                    "moss-server: sample chat passed {STUB_HISTORY_LIMIT} messages; dropping the oldest"
                );
            }
        }
        drop(next_id);
        drop(messages);
        Ok(self.chat_thread())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_appends_both_turns() {
        let data = StubShellData::default();
        let before = data.chat_thread().messages.len();
        let thread = data
            .send_message(&SendMessage {
                text: "hello".into(),
                ..Default::default()
            })
            .unwrap();
        let reply = thread.messages.last().unwrap().clone();
        assert_eq!(thread.messages.len(), before + 2);
        assert_eq!(thread.messages[before].text, "hello");
        assert_eq!(thread.messages[before + 1], reply);
        assert_eq!(reply.role, ChatRole::Assistant);
    }

    #[test]
    fn history_keeps_the_newest_messages() {
        let data = StubShellData::default();
        for i in 0..STUB_HISTORY_LIMIT {
            data.send_message(&SendMessage {
                text: format!("note {i}"),
                ..Default::default()
            })
            .unwrap();
        }
        let messages = data.chat_thread().messages;
        assert_eq!(messages.len(), STUB_HISTORY_LIMIT);
        assert_eq!(
            messages[messages.len() - 2].text,
            format!("note {}", STUB_HISTORY_LIMIT - 1)
        );
        let mut ids: Vec<_> = messages.iter().map(|m| m.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), STUB_HISTORY_LIMIT);
    }

    #[test]
    fn shell_says_it_is_sample_data() {
        assert!(StubShellData::default().shell().sample_data);
    }
}
