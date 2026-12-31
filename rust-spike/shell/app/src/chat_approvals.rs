//! Approval records for one chat account, kept in memory beside its messages.
//!
//! The browser sees `ApprovalView`s only. Raw tool parameters stay here and never leave.

use moss_shell_contract::{
    ApprovalItem, ApprovalKind, ApprovalState, ApprovalView, CardField, ChatError, Decision,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use uuid::Uuid;

/// Records kept for the thread. The oldest answered ones drop first.
const MAX_RECORDS: usize = 50;
const FIELD_CAP: usize = 500;

#[derive(Clone, Debug)]
pub struct Action {
    pub module: String,
    pub tool: String,
    pub parameters: Value,
    pub version: Option<String>,
}

pub struct Record {
    pub batch: bool,
    pub id: Uuid,
    pub actor: String,
    pub turn: String,
    pub kind: ApprovalKind,
    /// The runner's own id. The browser never sees it.
    pub runner_id: u64,
    pub title: String,
    pub fields: Vec<CardField>,
    pub target: String,
    pub content: Option<String>,
    pub danger: bool,
    pub action: Option<Action>,
    pub expires: Instant,
    pub state: ApprovalState,
    /// Outside content was in the chat when this card was raised.
    pub tainted: bool,
    /// Asks about a tool Moss does not know. It stays on its own card.
    pub once: bool,
}

#[derive(Clone, Debug)]
struct BatchSettlement {
    batch_id: Uuid,
    title: String,
    total: usize,
    approved: usize,
}

type GroupKey = (String, ApprovalKind, String, String);

/// Actor, turn, module and tool a person approved "for the rest of this turn".
type GrantKey = (String, String, String, String);

#[derive(Default)]
pub struct Book {
    records: Vec<Record>,
    settled_batches: HashMap<Uuid, BatchSettlement>,
    /// Same-tool calls the person approved for the rest of one turn, with the record they
    /// answered.
    turn_grants: HashMap<GrantKey, Uuid>,
    /// Records approved by a turn grant, keyed to the record whose answer granted it.
    covered: HashMap<Uuid, Uuid>,
    /// How many calls each granting record has covered. Kept after those calls age out.
    covered_counts: HashMap<Uuid, usize>,
}

/// One wire tool fronts many unrelated app routes, so a grant on it would cover all of them.
fn grantable(a: &Action) -> bool {
    !(a.module == "_moss" || a.tool == "app.callAction")
}

impl Book {
    pub fn add(&mut self, record: Record) {
        self.records.push(record);
        while self.records.len() > MAX_RECORDS {
            match self.records.iter().position(|r| {
                !matches!(r.state, ApprovalState::Pending | ApprovalState::Approved)
                    && !self.turn_grants.values().any(|g| *g == r.id)
            }) {
                Some(i) => {
                    let removed = self.records.remove(i);
                    self.settled_batches.remove(&removed.id);
                    self.covered.remove(&removed.id);
                    self.covered_counts.remove(&removed.id);
                }
                None => break,
            };
        }
    }

    pub fn clear(&mut self) {
        self.records.clear();
        self.settled_batches.clear();
        self.turn_grants.clear();
        self.covered.clear();
        self.covered_counts.clear();
    }

    /// Adds a new approval request. When the person already approved this tool for the rest of
    /// the turn, the record goes in approved and the call returns true so the caller answers the
    /// runner. Danger, outbound-content and agent permission requests are never covered.
    pub fn add_or_cover(&mut self, mut record: Record) -> bool {
        let covered_by = match (&record.action, record.kind) {
            (Some(a), ApprovalKind::Action)
                if grantable(a)
                    && !record.danger
                    && !record.batch
                    && record.content.is_none()
                    && !record.tainted =>
            {
                self.turn_grants
                    .get(&(
                        record.actor.clone(),
                        record.turn.clone(),
                        a.module.clone(),
                        a.tool.clone(),
                    ))
                    .copied()
            }
            _ => None,
        };
        if let Some(grant) = covered_by {
            record.state = ApprovalState::Approved;
            self.covered.insert(record.id, grant);
            *self.covered_counts.entry(grant).or_default() += 1;
        }
        self.add(record);
        covered_by.is_some()
    }

    /// Approves one pending action record and every later call of the same tool in this turn.
    /// Only a plain action with no danger flag, preview content or batch can carry a grant.
    pub fn decide_for_turn(&mut self, actor: &str, id: &str) -> Result<u64, ChatError> {
        let record = self
            .records
            .iter_mut()
            .find(|r| r.id.to_string() == id && r.actor == actor)
            .ok_or(ChatError::NotFound)?;
        if record.state != ApprovalState::Pending {
            return Err(ChatError::Closed);
        }
        let key = match (&record.action, record.kind) {
            (Some(a), ApprovalKind::Action)
                if grantable(a)
                    && !record.danger
                    && !record.batch
                    && record.content.is_none()
                    && !record.tainted =>
            {
                (
                    record.actor.clone(),
                    record.turn.clone(),
                    a.module.clone(),
                    a.tool.clone(),
                )
            }
            _ => return Err(ChatError::Closed),
        };
        record.state = ApprovalState::Approved;
        let (granting, runner_id) = (record.id, record.runner_id);
        self.turn_grants.insert(key, granting);
        Ok(runner_id)
    }

    pub fn has_pending(&self) -> bool {
        self.records
            .iter()
            .any(|r| r.state == ApprovalState::Pending)
    }

    /// Moves every pending record past its deadline to `TimedOut`. Returns the runner ids the
    /// caller must now answer with a refusal.
    pub fn expire(&mut self, now: Instant) -> Vec<u64> {
        let mut refused = Vec::new();
        for r in &mut self.records {
            if r.state == ApprovalState::Pending && now >= r.expires {
                r.state = ApprovalState::TimedOut;
                refused.push(r.runner_id);
            }
        }
        refused
    }

    /// The module and tool of one of `actor`'s records, so a decline can reach the action log.
    pub fn action_of(&self, actor: &str, id: &str) -> Option<(String, String)> {
        let record = self
            .records
            .iter()
            .find(|r| r.id.to_string() == id && r.actor == actor)?;
        let action = record.action.as_ref()?;
        Some((action.module.clone(), action.tool.clone()))
    }

    /// Answers one pending record for `actor`. Returns the runner id and whether to allow.
    /// A record that is not this actor's is reported as unknown.
    pub fn decide(
        &mut self,
        actor: &str,
        id: &str,
        decision: Decision,
    ) -> Result<(u64, bool), ChatError> {
        let record = self
            .records
            .iter_mut()
            .find(|r| r.id.to_string() == id && r.actor == actor)
            .ok_or(ChatError::NotFound)?;
        if record.state != ApprovalState::Pending {
            return Err(ChatError::Closed);
        }
        let allow = decision == Decision::Approve;
        // An agent permission ask has no later call to match. The answer itself uses the
        // approval up, so an approved agent record goes straight to `Used`.
        record.state = match (allow, record.kind) {
            (false, _) => ApprovalState::Declined,
            (true, ApprovalKind::Permission) => ApprovalState::Used,
            (true, ApprovalKind::Action) => ApprovalState::Approved,
        };
        Ok((record.runner_id, allow))
    }

    /// Atomically answers an explicit batch of pending records for `actor`, approving only
    /// `approved_ids` and declining only `declined_ids`. Every id must belong to `actor`, be
    /// currently pending, and share the same turn and tool. Any pending record not listed here
    /// remains pending and is never authorised by this decision.
    pub fn decide_batch(
        &mut self,
        actor: &str,
        approved_ids: &[String],
        declined_ids: &[String],
    ) -> Result<Vec<(u64, bool)>, ChatError> {
        if approved_ids.is_empty() && declined_ids.is_empty() {
            return Err(ChatError::NotFound);
        }
        let mut seen = HashSet::with_capacity(approved_ids.len() + declined_ids.len());
        let mut plan: Vec<(usize, bool)> =
            Vec::with_capacity(approved_ids.len() + declined_ids.len());
        let mut expected_group: Option<GroupKey> = None;

        for (ids, allow) in [(approved_ids, true), (declined_ids, false)] {
            for id in ids {
                if !seen.insert(id.as_str()) {
                    return Err(ChatError::Closed);
                }
                let idx = self
                    .records
                    .iter()
                    .position(|r| r.actor == actor && r.id.to_string() == *id)
                    .ok_or(ChatError::NotFound)?;
                let record = &self.records[idx];
                if record.state != ApprovalState::Pending {
                    return Err(ChatError::Closed);
                }
                let key = group_key(record).ok_or(ChatError::Closed)?;
                if let Some(first) = &expected_group {
                    if *first != key {
                        return Err(ChatError::Closed);
                    }
                } else {
                    expected_group = Some(key);
                }
                plan.push((idx, allow));
            }
        }

        let total = plan.len();
        let settlement = BatchSettlement {
            batch_id: Uuid::new_v4(),
            title: batch_title(&self.records[plan[0].0], total),
            total,
            approved: approved_ids.len(),
        };
        let mut answers = Vec::with_capacity(total);
        for (idx, allow) in plan {
            let record = &mut self.records[idx];
            record.state = match (allow, record.kind) {
                (false, _) => ApprovalState::Declined,
                (true, ApprovalKind::Permission) => ApprovalState::Used,
                (true, ApprovalKind::Action) => ApprovalState::Approved,
            };
            if total >= 2 {
                self.settled_batches.insert(record.id, settlement.clone());
            }
            answers.push((record.runner_id, allow));
        }
        Ok(answers)
    }

    /// Ends every record of a finished turn that was not used. No approval outlives its turn.
    pub fn void_turn(&mut self, turn: &str) {
        self.turn_grants.retain(|k, _| k.1 != turn);
        for r in &mut self.records {
            if r.turn == turn && matches!(r.state, ApprovalState::Pending | ApprovalState::Approved)
            {
                r.state = ApprovalState::Voided;
            }
        }
    }

    /// Clears every pending or unused-approved record for `actor`'s stopped turn and returns
    /// the pending runner ids that must be answered with refusal.
    pub fn cancel_turn(&mut self, actor: &str, turn: &str) -> Vec<u64> {
        let mut refused = Vec::new();
        let mut dropped = Vec::new();
        self.turn_grants
            .retain(|k, _| !(k.0 == actor && k.1 == turn));
        self.records.retain(|r| {
            if r.turn.as_str() == turn
                && r.actor == actor
                && matches!(r.state, ApprovalState::Pending | ApprovalState::Approved)
            {
                if r.state == ApprovalState::Pending {
                    refused.push(r.runner_id);
                }
                dropped.push(r.id);
                false
            } else {
                true
            }
        });
        for id in dropped {
            self.settled_batches.remove(&id);
            self.covered.remove(&id);
            self.covered_counts.remove(&id);
        }
        refused
    }

    /// Only the exact approved action in the current actor's open turn can mint a host grant.
    pub fn consume(
        &mut self,
        actor: &str,
        turn: &str,
        module: &str,
        tool: &str,
        parameters: &Value,
    ) -> Option<Action> {
        let record = self.records.iter_mut().find(|r| {
            r.actor == actor
                && r.turn == turn
                && r.state == ApprovalState::Approved
                && r.action.as_ref().is_some_and(|a| {
                    a.module == module && a.tool == tool && a.parameters == *parameters
                })
        })?;
        record.state = ApprovalState::Used;
        record.action.clone()
    }

    pub fn views(&self, actor: &str) -> Vec<ApprovalView> {
        let mut pending_groups: HashMap<GroupKey, Vec<&Record>> = HashMap::new();
        for r in self
            .records
            .iter()
            .filter(|r| r.actor == actor && r.state == ApprovalState::Pending)
        {
            if let Some(key) = group_key(r) {
                pending_groups.entry(key).or_default().push(r);
            }
        }

        let mut emitted_groups: HashSet<GroupKey> = HashSet::new();
        let mut emitted_settled: HashSet<Uuid> = HashSet::new();
        let mut out = Vec::new();

        for r in self.records.iter().filter(|r| r.actor == actor) {
            // Calls covered by a turn grant fold into the card the person answered.
            if self.covered.contains_key(&r.id) {
                continue;
            }
            if r.state == ApprovalState::Pending {
                if let Some(key) = group_key(r) {
                    if let Some(group) = pending_groups.get(&key) {
                        if group.len() >= 2 {
                            if emitted_groups.insert(key) {
                                out.push(grouped_pending_view(group));
                            }
                            continue;
                        }
                    }
                }
                out.push(single_view(r));
                continue;
            }

            if let Some(settlement) = self.settled_batches.get(&r.id) {
                if emitted_settled.insert(settlement.batch_id) {
                    let members: Vec<&Record> = self
                        .records
                        .iter()
                        .filter(|other| {
                            other.actor == actor
                                && self
                                    .settled_batches
                                    .get(&other.id)
                                    .is_some_and(|s| s.batch_id == settlement.batch_id)
                        })
                        .collect();
                    out.push(settled_batch_view(settlement, &members, r.kind));
                }
                continue;
            }

            let mut view = single_view(r);
            let extra = self.covered_counts.get(&r.id).copied().unwrap_or(0);
            if extra > 0 {
                view.title = format!("{} (+{extra} more this turn)", view.title);
            }
            out.push(view);
        }

        out
    }
}

fn single_view(r: &Record) -> ApprovalView {
    ApprovalView {
        batch: r.batch,
        id: r.id.to_string(),
        kind: r.kind,
        state: r.state,
        title: r.title.clone(),
        fields: r.fields.clone(),
        danger: r.danger,
        allow_for_turn: r.state == ApprovalState::Pending
            && r.kind == ApprovalKind::Action
            && !r.danger
            && !r.batch
            && r.content.is_none()
            && !r.tainted
            && r.action.as_ref().is_some_and(grantable),
        once: r.once,
        target: r.target.clone(),
        content: r.content.clone(),
        items: Vec::new(),
    }
}

fn group_key(r: &Record) -> Option<GroupKey> {
    match r.kind {
        ApprovalKind::Action => {
            let a = r.action.as_ref()?;
            Some((r.turn.clone(), r.kind, a.module.clone(), a.tool.clone()))
        }
        ApprovalKind::Permission if r.once => None,
        ApprovalKind::Permission => {
            let tool = r
                .fields
                .iter()
                .find(|f| f.label == "Tool")
                .map(|f| f.value.clone())?;
            Some((r.turn.clone(), r.kind, "_agent".into(), tool))
        }
    }
}

fn grouped_pending_view(group: &[&Record]) -> ApprovalView {
    let first = group[0];
    // If every item carries the same static Action label, avoid repeating it on every row.
    let shared_action = first
        .fields
        .iter()
        .find(|f| f.label == "Action")
        .map(|f| f.value.as_str())
        .filter(|val| {
            group.iter().all(|r| {
                r.fields
                    .iter()
                    .any(|f| f.label == "Action" && f.value == *val)
            })
        });
    let target = if group.iter().any(|r| r.target.trim().is_empty()) {
        String::new()
    } else {
        first.target.clone()
    };
    let items = group.iter().map(|r| item_view(r, shared_action)).collect();
    ApprovalView {
        batch: true,
        id: first.id.to_string(),
        kind: first.kind,
        state: ApprovalState::Pending,
        title: batch_title(first, group.len()),
        fields: Vec::new(),
        danger: group.iter().any(|r| r.danger),
        allow_for_turn: false,
        once: false,
        target,
        content: None,
        items,
    }
}

fn item_view(r: &Record, shared_action: Option<&str>) -> ApprovalItem {
    let mut primary_index = r.fields.iter().position(|f| f.label == "Item");
    if primary_index.is_none() {
        primary_index = r
            .fields
            .iter()
            .position(|f| !matches!(f.label.as_str(), "Action" | "Tool"));
    }
    let label = primary_index
        .map(|idx| r.fields[idx].value.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if !r.target.trim().is_empty() {
                r.target.clone()
            } else {
                r.title.clone()
            }
        });
    let fields = r
        .fields
        .iter()
        .enumerate()
        .filter(|(idx, f)| {
            if Some(*idx) == primary_index {
                return false;
            }
            if shared_action.is_some_and(|shared| f.label == "Action" && f.value == shared) {
                return false;
            }
            if r.kind == ApprovalKind::Permission && f.label == "Tool" {
                return false;
            }
            true
        })
        .map(|(_, f)| f.clone())
        .collect();
    ApprovalItem {
        id: r.id.to_string(),
        label,
        fields,
        content: r.content.clone(),
    }
}

fn settled_batch_view(
    settlement: &BatchSettlement,
    members: &[&Record],
    kind: ApprovalKind,
) -> ApprovalView {
    let state = if settlement.approved == 0 {
        ApprovalState::Declined
    } else if members
        .iter()
        .any(|r| matches!(r.state, ApprovalState::Approved))
    {
        ApprovalState::Approved
    } else if members
        .iter()
        .all(|r| matches!(r.state, ApprovalState::Voided | ApprovalState::Declined))
    {
        ApprovalState::Voided
    } else {
        ApprovalState::Used
    };
    let title = if settlement.approved > 0 && settlement.approved < settlement.total {
        format!(
            "{} ({} of {} approved)",
            settlement.title, settlement.approved, settlement.total
        )
    } else {
        settlement.title.clone()
    };
    ApprovalView {
        batch: true,
        id: settlement.batch_id.to_string(),
        kind,
        state,
        title,
        fields: Vec::new(),
        danger: false,
        allow_for_turn: false,
        once: false,
        target: String::new(),
        content: None,
        items: Vec::new(),
    }
}

/// Fixed server-generated heading for a grouped approval card. Uses only the static module and
/// tool identity, never untrusted model-supplied text.
fn batch_title(sample: &Record, count: usize) -> String {
    if sample.kind == ApprovalKind::Permission {
        return format!("{PERMISSION_TITLE} ({count} items)");
    }
    let Some(action) = &sample.action else {
        return format!("{} ({count} items)", sample.title);
    };
    match (action.module.as_str(), action.tool.as_str()) {
        ("commitments", "commitments.reject") => format!("Clear {count} commitments"),
        ("commitments", "commitments.accept") => format!("Accept {count} commitments"),
        ("commitments", "commitments.snooze") => format!("Snooze {count} commitments"),
        (module, tool) => {
            let segment = tool.rsplit('.').next().unwrap_or(tool);
            let words = split_identifier(segment);
            if words.len() == 1 {
                let verb = capitalize(&words[0]);
                let noun = module_plural_noun(module);
                format!("{verb} {count} {noun}")
            } else if !words.is_empty() {
                let mut phrase = capitalize(&words[0]);
                for w in &words[1..] {
                    phrase.push(' ');
                    phrase.push_str(w);
                }
                format!("{phrase} ({count})")
            } else {
                format!("Run {count} {module} actions")
            }
        }
    }
}

fn split_identifier(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for ch in s.chars() {
        if ch == '_' || ch == '-' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else if ch.is_ascii_uppercase() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            current.push(ch.to_ascii_lowercase());
        } else {
            current.push(ch.to_ascii_lowercase());
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn module_plural_noun(module: &str) -> String {
    match module {
        "commitments" | "tasks" | "notes" | "goals" | "meetings" | "reminders" | "meals"
        | "briefings" => module.to_owned(),
        "email" => "emails".into(),
        "memory" => "memories".into(),
        other => format!("{other} items"),
    }
}

/// Title of an agent permission card. Fixed text, never the agent's own `title`.
pub const PERMISSION_TITLE: &str = "Permission request";

/// Labelled values for an agent permission card. Everything here came from the agent, so it
/// only ever appears as a field value, hidden where it looks like a secret and capped in size.
pub fn permission_fields(tool: &str, input: &Value) -> Vec<CardField> {
    let mut fields = vec![field("Tool", tool)];
    let mut shown = false;
    for (label, keys) in [
        ("Command", &["command", "cmd"][..]),
        ("Path", &["path", "file_path", "filePath"][..]),
        ("Deletes", &["deletes"][..]),
    ] {
        for key in keys {
            if let Some(text) = text_of(&input[*key]) {
                fields.push(field(label, &text));
                shown = true;
            }
        }
    }
    if !shown && !input.is_null() {
        fields.push(field("Details", &input.to_string()));
    }
    fields
}

/// Heading and labelled values for a tool Moss does not know. The agent's name comes from its
/// launch record. The rest came from the agent and is redacted and capped like any field.
pub fn unknown_tool_card(
    tool: &str,
    title: &str,
    input: &Value,
    unknown: &Value,
) -> (String, Vec<CardField>) {
    let agent = field("Agent", unknown["agent"].as_str().unwrap_or("Your agent")).value;
    let name = if tool == "unknown" && !title.trim().is_empty() {
        title
    } else {
        tool
    };
    let mut fields = vec![field("Tool", name)];
    if let Some(kind) = unknown["kind"].as_str() {
        fields.push(field("Type", &capitalize(kind)));
    }
    let command = unknown["command"].as_str();
    fields.extend(files_field(&unknown["files"]));
    if let Some(command) = command {
        fields.push(field("Command", command));
    }
    let deletes = text_of(&input["deletes"]);
    let all_deletes_shown = whole_text(&input["deletes"]).is_some();
    if let Some(deletes) = deletes {
        fields.push(field("Deletes", &deletes));
    }
    // The person never answers without seeing the rest of what the tool was given.
    let paths = match unknown["files"].as_array() {
        Some(files) if !files.is_empty() => moss_agents::policy::paths_in(input),
        _ => Vec::new(),
    };
    let mut rest = input.clone();
    if let Some(object) = rest.as_object_mut() {
        object.retain(|key, value| {
            let listed = value.as_str().is_some_and(|v| paths.iter().any(|p| p == v));
            let repeated = command.is_some() && whole_text(value).as_deref() == command;
            !(listed || repeated || key == "deletes" && all_deletes_shown)
        });
    }
    // Each input has its own field, so a long one cannot push another off the card.
    match masked(&rest) {
        Value::Null => {}
        Value::Object(map) => fields.extend(map.into_iter().map(|(key, value)| {
            let shown = match value {
                Value::String(text) => text,
                other => other.to_string(),
            };
            capped("Details", format!("{key}: {shown}"))
        })),
        other => fields.push(capped("Details", other.to_string())),
    }
    (
        format!("{agent} wants to use a tool Moss doesn\u{2019}t know"),
        fields,
    )
}

/// The text of a value only when none of it is left out.
fn whole_text(v: &Value) -> Option<String> {
    match v {
        Value::Array(items) if !items.iter().all(Value::is_string) => None,
        _ => text_of(v),
    }
}

/// Tool input with secrets masked value by value, because compact JSON reads as one word.
fn masked(v: &Value) -> Value {
    let mask = moss_agents::redact::redact_line;
    match v {
        Value::String(text) => Value::String(mask(text)),
        Value::Array(items) => items.iter().map(masked).collect(),
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| {
                // A colon keeps a long plain key from reading as a token.
                let probe = format!("{key}:");
                let value = if mask(&probe) == probe {
                    masked(value)
                } else {
                    json!("[hidden]")
                };
                (key.clone(), value)
            })
            .collect::<serde_json::Map<_, _>>()
            .into(),
        _ => v.clone(),
    }
}

fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(items) => {
            let parts: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        }
        _ => None,
    }
}

fn field(label: &str, value: &str) -> CardField {
    capped(label, moss_agents::redact::redact_line(value))
}

/// The files a tool names. Each part of a path is masked on its own, because
/// a whole path reads as one long token.
fn files_field(files: &Value) -> Option<CardField> {
    let shown: Vec<String> = files
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .map(|file| {
            let parts: Vec<String> = file
                .split('/')
                .map(moss_agents::redact::redact_line)
                .collect();
            parts.join("/")
        })
        .collect();
    (!shown.is_empty()).then(|| capped("File", shown.join(" ")))
}

fn capped(label: &str, value: String) -> CardField {
    let value = if value.chars().count() > FIELD_CAP {
        let cut: String = value.chars().take(FIELD_CAP).collect();
        format!("{cut}…")
    } else {
        value
    };
    CardField {
        label: label.into(),
        value,
    }
}

#[cfg(test)]
#[path = "chat_approvals_tests.rs"]
mod tests;
