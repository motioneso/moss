//! Plain-word live steps and secret-cleaned streamed text for a running chat turn.
//!
//! Works across every agent kind (Claude, Codex, OpenCode) by mapping each reported tool name
//! back to the turn's offered `ToolDef` descriptions (or built-in agent tool names) and cleaning
//! every step label and streamed text snapshot through the secret cleaner.

use std::collections::HashMap;
use std::sync::OnceLock;

use moss_agents::gateway::ToolDef;
use moss_shell_contract::{ChatLiveProgress, ChatStep, StepStatus};

const MAX_STEPS: usize = 100;
const MAX_STREAM_BYTES: usize = 256 * 1024;
const MAX_LABEL_CHARS: usize = 72;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepLabels {
    pub active: String,
    pub done: String,
    pub failed: String,
}

/// Maps tool names emitted by any agent driver (`mcp__moss__foo`, `moss_foo`, `foo`, or
/// built-in agent tools) to plain-English active/done/failed step labels derived from each
/// tool's own description.
#[derive(Default)]
pub struct StepNamer {
    descriptions: HashMap<String, String>,
}

impl StepNamer {
    pub fn from_tools(tools: &[ToolDef]) -> Self {
        let mut descriptions = HashMap::new();
        for def in tools {
            descriptions.insert(def.name.clone(), def.description.clone());
            let underscored = def.name.replace('.', "_");
            descriptions
                .entry(underscored)
                .or_insert_with(|| def.description.clone());
            let dotted = def.name.replace('_', ".");
            descriptions
                .entry(dotted)
                .or_insert_with(|| def.description.clone());
        }
        Self { descriptions }
    }

    fn lookup_description(&self, raw_name: &str) -> Option<&str> {
        let trimmed = raw_name.trim();
        if let Some(d) = self.descriptions.get(trimmed) {
            return Some(d);
        }
        for candidate in stripped_candidates(trimmed) {
            if let Some(d) = self.descriptions.get(&candidate) {
                return Some(d);
            }
            let underscored = candidate.replace('.', "_");
            if let Some(d) = self.descriptions.get(&underscored) {
                return Some(d);
            }
        }
        None
    }

    pub fn labels_for(&self, raw_name: &str) -> StepLabels {
        if let Some(desc) = self.lookup_description(raw_name) {
            return labels_from_description(desc);
        }
        if let Some(builtin) = builtin_agent_labels(raw_name) {
            return builtin;
        }
        let bare = strip_server_prefix(raw_name);
        // Clean secrets BEFORE splitting/humanizing so key=value, URL credentials, and
        // provider tokens are redacted intact rather than fragmented.
        let redacted = clean_step_text(bare);
        let human = humanize_tool_name(&redacted);
        let cleaned = clean_step_text(&human);
        if cleaned.is_empty() {
            StepLabels {
                active: "Working".into(),
                done: "Finished step".into(),
                failed: "Step didn't finish".into(),
            }
        } else {
            StepLabels {
                active: clean_step_text(&format!("Using {cleaned}")),
                done: clean_step_text(&format!("Used {cleaned}")),
                failed: clean_step_text(&format!("Couldn't use {cleaned}")),
            }
        }
    }
}

fn stripped_candidates(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(rest) = raw.strip_prefix("mcp__moss__") {
        out.push(rest.to_owned());
    } else if let Some(rest) = raw.strip_prefix("mcp__") {
        if let Some((_, tool)) = rest.split_once("__") {
            out.push(tool.to_owned());
        }
    }
    if let Some(rest) = raw.strip_prefix("moss_") {
        out.push(rest.to_owned());
    }
    if let Some(rest) = raw.strip_prefix("moss.") {
        out.push(rest.to_owned());
    }
    out
}

fn strip_server_prefix(raw: &str) -> &str {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix("mcp__moss__") {
        return rest;
    }
    if let Some(rest) = raw.strip_prefix("mcp__") {
        if let Some((_, tool)) = rest.split_once("__") {
            return tool;
        }
    }
    if let Some(rest) = raw.strip_prefix("moss_") {
        return rest;
    }
    if let Some(rest) = raw.strip_prefix("moss.") {
        return rest;
    }
    raw
}

fn builtin_agent_labels(raw_name: &str) -> Option<StepLabels> {
    let key = raw_name.trim().to_ascii_lowercase();
    let (active, done, failed) = match key.as_str() {
        "read" | "read_file" => ("Reading a file", "Read a file", "Couldn't read a file"),
        "grep" | "search" => ("Searching files", "Searched files", "Couldn't search files"),
        "glob" | "find_files" => ("Finding files", "Found files", "Couldn't find files"),
        "websearch" | "web_search" => (
            "Searching the web",
            "Searched the web",
            "Couldn't search the web",
        ),
        "webfetch" | "web_fetch" => (
            "Reading a web page",
            "Read a web page",
            "Couldn't read a web page",
        ),
        "write" | "write_file" => ("Writing a file", "Wrote a file", "Couldn't write a file"),
        "edit" | "edit_file" => ("Editing a file", "Edited a file", "Couldn't edit a file"),
        "bash" | "shell" | "terminal" => (
            "Running a command",
            "Ran a command",
            "Couldn't run a command",
        ),
        _ => return None,
    };
    Some(StepLabels {
        active: active.into(),
        done: done.into(),
        failed: failed.into(),
    })
}

fn humanize_tool_name(bare: &str) -> String {
    let mut parts = Vec::new();
    for word in bare.split_whitespace() {
        if word == safety_core::redact::REDACTED || word == "[hidden]" {
            parts.push(word.to_owned());
            continue;
        }
        let mut out = String::new();
        let mut prev_lower = false;
        for ch in word.chars() {
            if matches!(ch, '_' | '.' | '-' | '/' | ':') {
                if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ');
                }
                prev_lower = false;
                continue;
            }
            if ch.is_ascii_uppercase() && prev_lower && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push(ch.to_ascii_lowercase());
            prev_lower = ch.is_ascii_lowercase();
        }
        let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
        if !cleaned.is_empty() {
            parts.push(cleaned);
        }
    }
    parts.join(" ")
}

/// Converts a tool's manifest/builtin description into concise, plain-English active, done, and
/// failed step labels.
pub fn labels_from_description(description: &str) -> StepLabels {
    let base = concise_sentence(description);
    let cleaned = clean_step_text(&base);
    if cleaned.is_empty() {
        return StepLabels {
            active: "Working".into(),
            done: "Finished step".into(),
            failed: "Step didn't finish".into(),
        };
    }

    let (first, rest) = match cleaned.split_once(' ') {
        Some((w, r)) => (w, r.trim()),
        None => (cleaned.as_str(), ""),
    };
    let lower_first = first.to_ascii_lowercase();

    // Noun phrases like "The current date and time" -> "Checking ..." / "Checked ...".
    if matches!(lower_first.as_str(), "the" | "a" | "an") && !rest.is_empty() {
        let lower_phrase = lowercase_first(&cleaned);
        return StepLabels {
            active: clean_step_text(&format!("Checking {lower_phrase}")),
            done: clean_step_text(&format!("Checked {lower_phrase}")),
            failed: clean_step_text(&format!("Couldn't check {lower_phrase}")),
        };
    }

    if let Some((ing, past, inf)) = conjugate_verb(&lower_first) {
        let join = |verb: &str| {
            if rest.is_empty() {
                verb.to_owned()
            } else {
                format!("{verb} {rest}")
            }
        };
        return StepLabels {
            active: clean_step_text(&join(ing)),
            done: clean_step_text(&join(past)),
            failed: clean_step_text(&format!("Couldn't {}", join(inf))),
        };
    }

    StepLabels {
        active: cleaned.clone(),
        done: cleaned.clone(),
        failed: clean_step_text(&format!("Couldn't complete: {cleaned}")),
    }
}

fn concise_sentence(raw: &str) -> String {
    let normalized = raw.replace('\u{2019}', "'").replace('\u{2018}', "'");
    let collapsed = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    // Take only the first sentence.
    let first = collapsed
        .split(". ")
        .next()
        .unwrap_or(&collapsed)
        .trim()
        .trim_end_matches('.');

    // Soften internal actor phrasing into plain second-person language.
    let mut text = first.to_owned();
    for (from, to) in [
        ("Background cache-only read of ", "Read "),
        ("Background read of ", "Read "),
        ("the signed-in person's own ", "your "),
        ("the signed-in person's ", "your "),
        ("the active actor's own ", "your "),
        ("the active actor's ", "your "),
        ("the actor's own ", "your "),
        ("the actor's ", "your "),
        ("the person's own ", "your "),
        ("the person's ", "your "),
        ("the account's own ", "your "),
        ("the account's ", "your "),
        ("the user's own ", "your "),
        ("the user's ", "your "),
        ("the owner's own ", "your "),
        ("the owner's ", "your "),
    ] {
        text = text.replace(from, to);
    }

    // Drop trailing internal/parameter clauses so the step reads cleanly on one line.
    for cut in [
        ", or null ",
        " and return ",
        ", each with ",
        ", up to ",
        ", optionally ",
        " using exactly one of ",
        " using runId",
        " for a local window ",
        " with a short summary ",
        " with a change revision",
        " with bounded results",
        " as short lines ",
        " on the Moss server",
        ", in UTC",
        ": ",
        "; ",
    ] {
        if let Some(pos) = text.find(cut) {
            if pos >= 8 {
                text.truncate(pos);
            }
        }
    }

    for suffix in [
        " for the signed-in person",
        " for the active actor",
        " owned by the active actor",
        " for the user",
        " for this account",
        " in the linked notes source",
    ] {
        if let Some(stripped) = text.strip_suffix(suffix) {
            text = stripped.to_owned();
        }
    }

    text = text
        .trim()
        .trim_end_matches([',', ':', ';', '.'])
        .to_owned();
    truncate_words(&text, MAX_LABEL_CHARS)
}

fn truncate_words(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut cut = String::new();
    for word in text.split_whitespace() {
        let next_len = cut.chars().count() + usize::from(!cut.is_empty()) + word.chars().count();
        if next_len > max_chars.saturating_sub(1) {
            break;
        }
        if !cut.is_empty() {
            cut.push(' ');
        }
        cut.push_str(word);
    }
    if cut.is_empty() {
        text.chars().take(max_chars).collect()
    } else {
        format!("{cut}…")
    }
}

fn lowercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

fn conjugate_verb(lower: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match lower {
        "read" => ("Reading", "Read", "read"),
        "list" => ("Listing", "Listed", "list"),
        "get" => ("Getting", "Got", "get"),
        "search" => ("Searching", "Searched", "search"),
        "find" => ("Finding", "Found", "find"),
        "create" => ("Creating", "Created", "create"),
        "add" => ("Adding", "Added", "add"),
        "update" => ("Updating", "Updated", "update"),
        "change" => ("Changing", "Changed", "change"),
        "edit" => ("Editing", "Edited", "edit"),
        "delete" => ("Deleting", "Deleted", "delete"),
        "remove" => ("Removing", "Removed", "remove"),
        "move" => ("Moving", "Moved", "move"),
        "save" => ("Saving", "Saved", "save"),
        "send" => ("Sending", "Sent", "send"),
        "draft" => ("Drafting", "Drafted", "draft"),
        "check" => ("Checking", "Checked", "check"),
        "run" => ("Running", "Ran", "run"),
        "re-run" => ("Re-running", "Re-ran", "re-run"),
        "recall" => ("Recalling", "Recalled", "recall"),
        "remember" => ("Remembering", "Remembered", "remember"),
        "forget" => ("Forgetting", "Forgot", "forget"),
        "stop" => ("Stopping", "Stopped", "stop"),
        "show" => ("Showing", "Showed", "show"),
        "explain" => ("Explaining", "Explained", "explain"),
        "preview" => ("Previewing", "Previewed", "preview"),
        "rebuild" => ("Rebuilding", "Rebuilt", "rebuild"),
        "summarize" => ("Summarizing", "Summarized", "summarize"),
        "fetch" => ("Fetching", "Fetched", "fetch"),
        "write" => ("Writing", "Wrote", "write"),
        "set" => ("Setting", "Set", "set"),
        "clear" => ("Clearing", "Cleared", "clear"),
        "mark" => ("Marking", "Marked", "mark"),
        "complete" => ("Completing", "Completed", "complete"),
        "archive" => ("Archiving", "Archived", "archive"),
        "cancel" => ("Cancelling", "Cancelled", "cancel"),
        "close" => ("Closing", "Closed", "close"),
        "open" => ("Opening", "Opened", "open"),
        "start" => ("Starting", "Started", "start"),
        "schedule" => ("Scheduling", "Scheduled", "schedule"),
        "sync" => ("Syncing", "Synced", "sync"),
        "import" => ("Importing", "Imported", "import"),
        "export" => ("Exporting", "Exported", "export"),
        "log" => ("Logging", "Logged", "log"),
        "record" => ("Recording", "Recorded", "record"),
        "plan" => ("Planning", "Planned", "plan"),
        "assign" => ("Assigning", "Assigned", "assign"),
        "rename" => ("Renaming", "Renamed", "rename"),
        "toggle" => ("Toggling", "Toggled", "toggle"),
        "enable" => ("Enabling", "Enabled", "enable"),
        "disable" => ("Disabling", "Disabled", "disable"),
        "approve" => ("Approving", "Approved", "approve"),
        "reject" => ("Rejecting", "Rejected", "reject"),
        "match" => ("Matching", "Matched", "match"),
        "tag" => ("Tagging", "Tagged", "tag"),
        "say" => ("Checking", "Checked", "check"),
        "build" => ("Building", "Built", "build"),
        "load" => ("Loading", "Loaded", "load"),
        "inspect" => ("Inspecting", "Inspected", "inspect"),
        "verify" => ("Verifying", "Verified", "verify"),
        "refresh" => ("Refreshing", "Refreshed", "refresh"),
        "prepare" => ("Preparing", "Prepared", "prepare"),
        "count" => ("Counting", "Counted", "count"),
        "filter" => ("Filtering", "Filtered", "filter"),
        "sort" => ("Sorting", "Sorted", "sort"),
        "merge" => ("Merging", "Merged", "merge"),
        "copy" => ("Copying", "Copied", "copy"),
        "upload" => ("Uploading", "Uploaded", "upload"),
        "download" => ("Downloading", "Downloaded", "download"),
        "install" => ("Installing", "Installed", "install"),
        "uninstall" => ("Uninstalling", "Uninstalled", "uninstall"),
        "connect" => ("Connecting", "Connected", "connect"),
        "disconnect" => ("Disconnecting", "Disconnected", "disconnect"),
        "pause" => ("Pausing", "Paused", "pause"),
        "resume" => ("Resuming", "Resumed", "resume"),
        "retry" => ("Retrying", "Retried", "retry"),
        "reset" => ("Resetting", "Reset", "reset"),
        "restore" => ("Restoring", "Restored", "restore"),
        "review" => ("Reviewing", "Reviewed", "review"),
        "reply" => ("Replying", "Replied", "reply"),
        "mute" => ("Muting", "Muted", "mute"),
        "unmute" => ("Unmuting", "Unmuted", "unmute"),
        "link" => ("Linking", "Linked", "link"),
        "unlink" => ("Unlinking", "Unlinked", "unlink"),
        "book" => ("Booking", "Booked", "book"),
        _ => return None,
    })
}

/// Cleans a single-line step label through the existing secret cleaners (`safety-core`,
/// known credential patterns, and `moss-agents`), collapsing line breaks.
pub fn clean_step_text(raw: &str) -> String {
    let single_line: String = raw
        .chars()
        .map(|c| {
            if matches!(c, '\n' | '\r' | '\t' | '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let stage1 = clean_streamed_text(&single_line);
    let stage2 = moss_agents::redact::redact_line(&stage1);
    stage2.trim().to_owned()
}

/// Cleans multi-line streamed reply text and final replies through the existing `safety-core`
/// secret cleaner plus PEM private-key and known credential-prefix/JWT redaction, preserving
/// markdown newlines, Unicode whitespace, and ordinary paths/filenames.
pub fn clean_streamed_text(raw: &str) -> String {
    let without_pem = redact_pem_blocks(raw);
    let stage1 = safety_core::redact::redact_text(&without_pem);
    redact_known_credentials(&stage1)
}

fn redact_pem_blocks(text: &str) -> String {
    static PEM: OnceLock<regex::Regex> = OnceLock::new();
    let pem = PEM.get_or_init(|| {
        regex::Regex::new(
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?:.*?-----END [A-Z0-9 ]*PRIVATE KEY-----|.*$)",
        )
        .expect("constant pem regex")
    });
    pem.replace_all(text, safety_core::redact::REDACTED)
        .into_owned()
}

/// Redacts standalone provider keys, tokens, and JWTs even when adjacent to punctuation (`!`,
/// `?`, `:`, quotes), anchored at word boundaries with required provider delimiters so ordinary
/// English words (`sketchbook`, `desktop-app`, `tasks_create`) are never corrupted.
fn redact_known_credentials(text: &str) -> String {
    static CRED: OnceLock<regex::Regex> = OnceLock::new();
    let cred = CRED.get_or_init(|| {
        regex::Regex::new(
            r"\b(?:(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{8,}|sk-(?:ant|proj|live|test|svcacct)[-_A-Za-z0-9]{8,}|sk-[A-Za-z0-9]{20,}|(?:ghp|gho|github_pat)_[A-Za-z0-9_]{8,}|xox[baprs]-[A-Za-z0-9-]{8,}|AKIA[0-9A-Z]{16}|eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,})\b",
        )
        .expect("constant credential regex")
    });
    cred.replace_all(text, safety_core::redact::REDACTED)
        .into_owned()
}

struct LiveStep {
    id: String,
    done_label: String,
    failed_label: String,
    step: ChatStep,
}

/// Mutable in-memory progress for one open chat turn.
#[derive(Default)]
pub struct LiveTurn {
    steps: Vec<LiveStep>,
    raw_text: String,
    cleaned_text: Option<String>,
    next_synthetic_id: u64,
}

impl LiveTurn {
    pub fn start_tool(&mut self, raw_id: &str, raw_name: &str, namer: &StepNamer) {
        if self.steps.len() >= MAX_STEPS {
            return;
        }
        let id = if raw_id.trim().is_empty() {
            self.next_synthetic_id += 1;
            format!("step-{}", self.next_synthetic_id)
        } else {
            raw_id.trim().to_owned()
        };
        if self.steps.iter().any(|s| s.id == id) {
            return;
        }
        // If narration streamed before a tool call, clear it so the live steps view stays clean
        // and the final reply streams below once tools finish.
        if !self.raw_text.is_empty() {
            self.raw_text.clear();
            self.cleaned_text = None;
        }
        let labels = namer.labels_for(raw_name);
        self.steps.push(LiveStep {
            id: id.clone(),
            done_label: labels.done,
            failed_label: labels.failed,
            step: ChatStep {
                id,
                text: labels.active,
                status: StepStatus::Now,
                meta: None,
            },
        });
    }

    /// Adds a step that is already finished, such as the recall that ran before the agent did.
    pub fn push_done(&mut self, text: &str) {
        if self.steps.len() >= MAX_STEPS {
            return;
        }
        self.next_synthetic_id += 1;
        let id = format!("step-{}", self.next_synthetic_id);
        let text = clean_step_text(text);
        self.steps.push(LiveStep {
            id: id.clone(),
            done_label: text.clone(),
            failed_label: text.clone(),
            step: ChatStep {
                id,
                text,
                status: StepStatus::Done,
                meta: None,
            },
        });
    }

    pub fn finish_tool(&mut self, raw_id: &str, ok: bool) {
        let target = if raw_id.trim().is_empty() {
            self.steps
                .iter_mut()
                .rev()
                .find(|s| s.step.status == StepStatus::Now)
        } else {
            let trimmed = raw_id.trim();
            self.steps.iter_mut().find(|s| s.id == trimmed)
        };
        if let Some(entry) = target {
            if ok {
                entry.step.status = StepStatus::Done;
                entry.step.text = entry.done_label.clone();
            } else {
                entry.step.status = StepStatus::Failed;
                entry.step.text = entry.failed_label.clone();
            }
        }
    }

    pub fn push_text(&mut self, delta: &str) {
        if delta.is_empty() || self.raw_text.len() >= MAX_STREAM_BYTES {
            return;
        }
        let remaining = MAX_STREAM_BYTES - self.raw_text.len();
        if delta.len() <= remaining {
            self.raw_text.push_str(delta);
        } else {
            let mut end = remaining;
            while end > 0 && !delta.is_char_boundary(end) {
                end -= 1;
            }
            self.raw_text.push_str(&delta[..end]);
        }
        self.cleaned_text = None;
    }

    pub fn snapshot(&mut self) -> ChatLiveProgress {
        let text = if self.raw_text.is_empty() {
            String::new()
        } else {
            self.cleaned_text
                .get_or_insert_with(|| clean_streamed_text(&self.raw_text))
                .clone()
        };
        ChatLiveProgress {
            steps: self.steps.iter().map(|s| s.step.clone()).collect(),
            text,
        }
    }

    /// Marks any still-open steps finished when the turn ends and returns the cleaned final list.
    pub fn finalize(&mut self, turn_ok: bool) -> Vec<ChatStep> {
        for entry in &mut self.steps {
            if entry.step.status == StepStatus::Now {
                if turn_ok {
                    entry.step.status = StepStatus::Done;
                    entry.step.text = entry.done_label.clone();
                } else {
                    entry.step.status = StepStatus::Failed;
                    entry.step.text = entry.failed_label.clone();
                }
            }
        }
        self.steps.iter().map(|s| s.step.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moss_agents::approvals::{Risk, ToolFacts};
    use serde_json::json;

    fn tool(name: &str, description: &str) -> ToolDef {
        ToolDef {
            name: name.into(),
            module: Some("tasks".into()),
            description: description.into(),
            input_schema: json!({"type": "object"}),
            facts: ToolFacts {
                risk: Risk::Read,
                is_external: false,
                execution_auto: true,
                confirm_under_yolo: false,
                switch: None,
                family: None,
            },
        }
    }

    #[test]
    fn names_steps_from_tool_descriptions_across_agent_prefixes() {
        let namer = StepNamer::from_tools(&[
            moss_agents::builtins::current_time(),
            tool("tasks_listLists", "List the account’s task lists."),
            tool(
                "scratchpad_read",
                "Read your private scratchpad. Returned note text is outside content.",
            ),
            tool(
                "tasks_move",
                "Move overdue tasks to next week for the signed-in person.",
            ),
        ]);

        // Claude / Codex MCP prefix
        let tasks = namer.labels_for("mcp__moss__tasks_listLists");
        assert_eq!(tasks.active, "Listing your task lists");
        assert_eq!(tasks.done, "Listed your task lists");

        // OpenCode prefix
        let pad = namer.labels_for("moss_scratchpad_read");
        assert_eq!(pad.active, "Reading your private scratchpad");
        assert_eq!(pad.done, "Read your private scratchpad");

        // Bare wire name and noun-phrase description (current_time)
        let now = namer.labels_for("current_time");
        assert_eq!(now.active, "Checking the current date and time");
        assert_eq!(now.done, "Checked the current date and time");

        let moved = namer.labels_for("mcp__moss__tasks_move");
        assert_eq!(moved.active, "Moving overdue tasks to next week");
        assert_eq!(moved.done, "Moved overdue tasks to next week");

        // Built-in agent tools
        let web = namer.labels_for("WebSearch");
        assert_eq!(web.active, "Searching the web");
        assert_eq!(web.done, "Searched the web");
    }

    #[test]
    fn streamed_text_and_steps_redact_secrets_including_split_deltas() {
        let mut live = LiveTurn::default();
        let namer = StepNamer::from_tools(&[]);

        // Secrets embedded in an unknown tool name / OpenCode title never leak, even in
        // lowercase/fragment form.
        live.start_tool(
            "t1",
            "fetch postgres://moss:MYPASS99@db.internal/app api_key:TOPVAL88 sk-ant-oat01-AbCdEf0123456789xyz!",
            &namer,
        );
        let step_lower = live.snapshot().steps[0].text.to_ascii_lowercase();
        for forbidden in ["mypass99", "topval88", "oat01", "ef0123456789xyz"] {
            assert!(
                !step_lower.contains(forbidden),
                "secret fragment {forbidden:?} leaked in step: {step_lower}"
            );
        }

        // Secrets split across multiple streaming text deltas (including punctuation-adjacent
        // keys and Unicode whitespace like NBSP / narrow no-break space) are redacted cleanly
        // while normal paths and markdown survive.
        live.push_text("Done\u{00A0}at\u{202F}15:30.\n\nAuthorization: Bea");
        live.push_text("rer MOSS-SPLIT-SECRET-42\n");
        live.push_text("postgres://moss:SUP3R_S3CR3T@db.internal/app\n");
        live.push_text("Key:sk-ant-oat01-");
        live.push_text("AbCdEf0123456789xyzXYZ!\n");
        live.push_text(
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----\n",
        );
        live.push_text("Updated docs/2026-12-16-design.md and invoice-2026-12-16-paid.pdf\n");
        live.push_text("- **Moved 5 tasks** to Mon 22 Dec");

        let text = live.snapshot().text;
        for forbidden in [
            "MOSS-SPLIT-SECRET-42",
            "SUP3R_S3CR3T",
            "AbCdEf0123456789xyzXYZ",
            "MIIEowIBAAKCAQEA",
        ] {
            assert!(!text.contains(forbidden), "leaked {forbidden}: {text}");
        }
        // Ordinary markdown, paths, filenames, prose containing "sk"/"gho" substrings, and
        // Unicode whitespace survive intact.
        assert!(text.contains("Done\u{00A0}at\u{202F}15:30.\n\n"), "{text}");
        assert!(text.contains("docs/2026-12-16-design.md"), "{text}");
        assert!(text.contains("invoice-2026-12-16-paid.pdf"), "{text}");
        assert!(text.contains("- **Moved 5 tasks** to Mon 22 Dec"), "{text}");

        // Regression check: ordinary English words & hyphenated identifiers survive untouched,
        // while real provider credentials and JWTs are redacted.
        let safe = "Checked sketchbook, skepticism, ghostwriter, desktop-app, task-management, and tasks_create.";
        assert_eq!(clean_streamed_text(safe), safe);
        for secret in [
            "sk-proj-AbCdEf0123456789xyz",
            "ghp_AbCdEf0123456789xyz",
            "xoxb-1234567890-abcdef",
            "AKIAIOSFODNN7EXAMPLE",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
        ] {
            let cleaned = clean_streamed_text(&format!("Value:{secret}!"));
            assert!(!cleaned.contains(secret), "secret leaked: {cleaned}");
            assert!(cleaned.contains("[redacted]"), "{cleaned}");
        }
    }

    #[test]
    fn rewrites_actor_jargon_in_tool_descriptions() {
        let labels = labels_from_description(
            "Background cache-only read of the actor's own upcoming events.",
        );
        assert_eq!(labels.active, "Reading your upcoming events");
        assert_eq!(labels.done, "Read your upcoming events");
    }

    #[test]
    fn live_turn_transitions_steps_from_now_to_done_and_failed() {
        let namer = StepNamer::from_tools(&[
            tool("tasks_read", "Read your open tasks."),
            tool("tasks_move", "Move 4 tasks."),
        ]);
        let mut live = LiveTurn::default();
        live.start_tool("1", "mcp__moss__tasks_read", &namer);
        assert_eq!(live.snapshot().steps[0].status, StepStatus::Now);
        assert_eq!(live.snapshot().steps[0].text, "Reading your open tasks");

        live.finish_tool("1", true);
        assert_eq!(live.snapshot().steps[0].status, StepStatus::Done);
        assert_eq!(live.snapshot().steps[0].text, "Read your open tasks");

        live.start_tool("2", "moss_tasks_move", &namer);
        live.finish_tool("2", false);
        assert_eq!(live.snapshot().steps[1].status, StepStatus::Failed);
        assert_eq!(live.snapshot().steps[1].text, "Couldn't move 4 tasks");
    }
}
