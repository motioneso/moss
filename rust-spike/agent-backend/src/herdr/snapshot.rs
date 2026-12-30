//! Pure parsing of the service's snapshot into seam types.

use crate::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

pub(crate) fn time_ms(v: &Value) -> Option<SystemTime> {
    // The service sends 0 for a time it does not know.
    v.as_u64()
        .filter(|ms| *ms > 0)
        .map(|ms| UNIX_EPOCH + Duration::from_millis(ms))
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(String::from)
}

/// One word per status, one to one. An unknown word is an error.
pub fn status_from_word(w: &str) -> Result<Status, BackendError> {
    Ok(match w {
        "todo" => Status::ToDo,
        "queued" => Status::Queued,
        "hold" => Status::OnHold,
        "work" => Status::Working,
        "need" => Status::NeedsYou,
        "ready" => Status::Ready,
        "merging" => Status::Merging,
        "done" => Status::Done,
        other => {
            return Err(BackendError::Refused(format!(
                "unknown status word '{other}'"
            )))
        }
    })
}

/// Coordinator status word on a space (`place.status`).
pub fn coordinator_status_from_word(w: Option<&str>) -> CoordinatorStatus {
    match w {
        Some("work") => CoordinatorStatus::Working,
        Some("need") => CoordinatorStatus::NeedsYou,
        Some("off") => CoordinatorStatus::Offline,
        _ => CoordinatorStatus::Idle,
    }
}

/// The machine key the snapshot marks as this one.
pub fn local_machine(snap: &Value) -> Option<String> {
    snap.get("machines")?
        .as_array()?
        .iter()
        .find(|m| m.get("here").and_then(Value::as_bool) == Some(true))
        .and_then(|m| s(m, "machine"))
}

/// Home-relative ("~/x") to absolute. Anything else absolute stays; the rest is unset.
pub fn absolute_folder(raw: &str, home: &Path) -> Option<PathBuf> {
    if raw == "~" {
        return Some(home.to_path_buf());
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return Some(home.join(rest));
    }
    raw.starts_with('/').then(|| PathBuf::from(raw))
}

pub fn parse_snapshot(snap: &Value, home: &Path) -> Result<Overview, BackendError> {
    let local = local_machine(snap);
    let arr = |k: &str| {
        snap.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };

    let machines = arr("machines")
        .iter()
        .map(|m| Machine {
            id: s(m, "machine").unwrap_or_default(),
            label: s(m, "name").unwrap_or_default(),
            online: s(m, "status").as_deref() != Some("off"),
        })
        .collect();

    let spaces = arr("places")
        .iter()
        .map(|p| {
            let machine = s(p, "machine").unwrap_or_default();
            let here = local.as_deref() == Some(machine.as_str());
            let raw = s(p, "where").or_else(|| s(p, "cwd"));
            let mode = s(p, "mode");
            let status_word = s(p, "status");
            Space {
                id: SpaceId(s(p, "id").unwrap_or_default()),
                name: s(p, "name").unwrap_or_default(),
                folder: if here {
                    raw.and_then(|r| absolute_folder(&r, home))
                } else {
                    None
                },
                machine,
                coordinator: s(p, "chat").map(ChatKey),
                coordinator_running: p
                    .pointer("/assistantTab/live")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                autopilot: mode.as_deref() == Some("autopilot"),
                status: coordinator_status_from_word(status_word.as_deref()),
            }
        })
        .collect();

    let mut tasks = vec![];
    let mut todo_slots: HashMap<SpaceId, Vec<(usize, u64)>> = HashMap::new();
    for t in arr("tasks") {
        let status = status_from_word(&s(&t, "status").unwrap_or_default())?;
        let sub = s(&t, "sub");
        let space = SpaceId(s(&t, "place").unwrap_or_default());
        let idx = tasks.len();
        if status == Status::ToDo {
            if let Some(at) = t.pointer("/slot/at").and_then(Value::as_u64) {
                todo_slots.entry(space.clone()).or_default().push((idx, at));
            }
        }
        tasks.push(Task {
            reference: s(&t, "id").unwrap_or_default(),
            title: s(&t, "name").unwrap_or_default(),
            space,
            needs: if status == Status::NeedsYou {
                sub.clone()
            } else {
                None
            },
            status,
            status_line: sub,
            progress: t
                .pointer("/report/progress")
                .and_then(Value::as_u64)
                .map(|p| p.min(100) as u8),
            chat: t
                .pointer("/agent/chat")
                .and_then(Value::as_str)
                .map(|c| ChatKey(c.into())),
            agent_running: t
                .pointer("/agent/running")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            updated_at: t.get("at").and_then(time_ms),
            done_at: t.get("doneAt").and_then(time_ms),
            // The only served text that sums a task up is its facts line (O5).
            summary: s(&t, "facts"),
        });
    }

    // Reorder each space's To do tasks in place by their `slot.at` number so `Overview.tasks`
    // reflects the service's To do order rather than raw file order.
    for slots in todo_slots.values() {
        if slots.len() < 2 {
            continue;
        }
        let mut indices: Vec<usize> = slots.iter().map(|(i, _)| *i).collect();
        indices.sort_unstable();
        let mut ordered: Vec<(u64, Task)> = slots
            .iter()
            .map(|(i, at)| (*at, tasks[*i].clone()))
            .collect();
        ordered.sort_by_key(|(at, _)| *at);
        for (pos, (_, task)) in indices.into_iter().zip(ordered) {
            tasks[pos] = task;
        }
    }

    let artifacts = arr("artifacts")
        .iter()
        .map(|a| Artifact {
            id: s(a, "id").unwrap_or_default(),
            title: s(a, "title").unwrap_or_default(),
            space: SpaceId(s(a, "place").unwrap_or_default()),
            at: a.get("at").and_then(time_ms).unwrap_or(UNIX_EPOCH),
            by: s(a, "by").unwrap_or_default(),
            version: a
                .get("v")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0),
            machine: s(a, "machine"),
        })
        .collect();

    Ok(Overview {
        machines,
        spaces,
        tasks,
        artifacts,
    })
}

/// The service's own words for a request too long to show whole.
const CUT_NOTE: &str = "Some of it is too long for the chat; the terminal shows it all.";

fn is_cut(q: &Value) -> bool {
    s(q, "plan").is_some_and(|p| p.ends_with(CUT_NOTE))
}

/// Removes the code fence the service puts around a permission's detail, since Moss shows the
/// words as written. Anything that is not exactly that wrapper is kept whole.
fn unfenced(detail: String) -> String {
    let ticks = detail.bytes().take_while(|b| *b == b'`').count();
    let (fence, rest) = detail.split_at(ticks);
    let inner = rest
        .strip_prefix("text\n")
        .filter(|_| ticks >= 3)
        .and_then(|body| body.split_once(&format!("\n{fence}")))
        .and_then(|(body, tail)| match tail {
            "" => Some(body.to_string()),
            _ if tail.strip_prefix("\n\n") == Some(CUT_NOTE) => Some(format!("{body}{tail}")),
            _ => None,
        });
    inner.unwrap_or(detail)
}

fn has_need(v: &Value) -> bool {
    v.get("choices").and_then(Value::as_array).is_some_and(|a| {
        a.iter()
            .any(|c| c.get("need").is_some_and(|n| !n.is_null()))
    })
}

/// The position of the choice labelled `label` on the pending request `id`.
pub fn offered_position(snap: &Value, id: &str, label: &str) -> Option<usize> {
    snap.get("needs")?
        .as_array()?
        .iter()
        .find(|n| s(n, "id").as_deref() == Some(id))?
        .pointer("/question/choices")?
        .as_array()?
        .iter()
        .position(|c| s(c, "label").as_deref() == Some(label))
}

fn choice_labels(v: &Value) -> Vec<String> {
    v.get("choices")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| s(c, "label"))
                .collect::<Vec<String>>()
        })
        .unwrap_or_default()
}

/// What the service says about each labelled choice, in the order of `choice_labels`.
fn choice_notes(v: &Value) -> Vec<ChoiceNote> {
    v.get("choices")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|c| s(c, "label").is_some())
                .map(|c| ChoiceNote {
                    description: s(c, "description").unwrap_or_default(),
                    recommended: c.get("recommended").and_then(Value::as_bool) == Some(true),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn join_title_and_detail(title: Option<String>, detail: Option<String>) -> String {
    match (
        title.filter(|t| !t.trim().is_empty()),
        detail.filter(|d| !d.trim().is_empty()),
    ) {
        (Some(t), Some(d)) => format!("{t}\n\n{d}"),
        (Some(t), None) => t,
        (None, Some(d)) => d,
        (None, None) => String::new(),
    }
}

/// Parses pending requests (`needs`) from a snapshot into typed `Ask` items.
/// Plain `"attention"` entries (agents waiting in a terminal with no card) are skipped.
pub fn parse_asks(snap: &Value) -> Vec<Ask> {
    let Some(needs) = snap.get("needs").and_then(Value::as_array) else {
        return vec![];
    };
    let mut out = Vec::new();
    for n in needs {
        let Some(id) = s(n, "id").filter(|id| !id.is_empty() && id != "attention") else {
            continue;
        };
        let Some(chat) = s(n, "chat").filter(|c| !c.is_empty()) else {
            continue;
        };
        let task = s(n, "task").filter(|t| !t.is_empty());
        let at = n.get("at").and_then(time_ms);

        if let Some(secret) = n.get("secret").filter(|v| v.is_object()) {
            let name = s(secret, "name").unwrap_or_default();
            let why = s(secret, "why").filter(|w| !w.trim().is_empty());
            let text = match why {
                Some(w) if !name.is_empty() => format!("{name}: {w}"),
                Some(w) => w,
                None => name,
            };
            out.push(Ask {
                id,
                chat: ChatKey(chat),
                task,
                at,
                kind: AskKind::Secret,
                text,
                questions: vec![],
                cut: false,
                window_only: false,
            });
            continue;
        }

        let Some(q) = n.get("question").filter(|v| v.is_object()) else {
            continue;
        };
        let q_kind = s(q, "kind");
        let is_other = q.get("other").and_then(Value::as_bool) == Some(true);

        if q_kind.as_deref() == Some("Plan") {
            let text = join_title_and_detail(s(q, "title"), s(q, "plan"));
            out.push(Ask {
                id,
                chat: ChatKey(chat),
                task,
                at,
                kind: AskKind::Plan,
                text,
                questions: vec![],
                cut: is_cut(q),
                window_only: false,
            });
        } else if is_other {
            let title = s(q, "title").unwrap_or_default();
            let questions = if let Some(parts) = q
                .get("parts")
                .and_then(Value::as_array)
                .filter(|p| !p.is_empty())
            {
                parts
                    .iter()
                    .map(|p| AskQuestion {
                        text: s(p, "title").unwrap_or_default(),
                        choices: choice_labels(p),
                        notes: choice_notes(p),
                        many: p.get("multi").and_then(Value::as_bool).unwrap_or(false),
                    })
                    .collect()
            } else {
                vec![AskQuestion {
                    text: title.clone(),
                    choices: choice_labels(q),
                    notes: choice_notes(q),
                    many: q.get("multi").and_then(Value::as_bool).unwrap_or(false),
                }]
            };
            let window_only = has_need(q)
                || q.get("parts")
                    .and_then(Value::as_array)
                    .is_some_and(|p| p.iter().any(has_need));
            let text = join_title_and_detail(Some(title), s(q, "plan"));
            out.push(Ask {
                id,
                chat: ChatKey(chat),
                task,
                at,
                kind: AskKind::Question,
                text,
                questions,
                cut: false,
                window_only,
            });
        } else {
            // The service labels permission cards and questions alike; anything without
            // `other: true` (and not `kind: "Plan"`) is treated as a Permission request.
            let text = join_title_and_detail(s(q, "title"), s(q, "plan").map(unfenced));
            out.push(Ask {
                id,
                chat: ChatKey(chat),
                task,
                at,
                kind: AskKind::Permission,
                text,
                questions: vec![],
                cut: is_cut(q),
                window_only: false,
            });
        }
    }
    out
}
