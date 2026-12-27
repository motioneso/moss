#![allow(dead_code)]
//! An in-memory host that mimics the row rules the guest relies on. Definitions are visible to
//! their owner and to a person they are shared with. Runs are visible to the owner only. The
//! real-database tests in the host crate prove the same rules against Postgres.
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use moss_module_sdk::{
    query::{Compare, Filter, Kind, Query},
    Host, Result, RouteRequest,
};
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};

pub const A: &str = "00000000-0000-4000-8000-00000000000a";
pub const B: &str = "00000000-0000-4000-8000-00000000000b";
pub const NOW: &str = "2026-11-11T10:00:00.000Z";

type ApiAnswer = (String, String, String, Option<Value>);
type RatingId = (String, String, String, String, String);

pub struct Fake {
    pub actor: Cell<&'static str>,
    pub definitions: RefCell<Vec<Value>>,
    pub runs: RefCell<Vec<Value>>,
    /// (definition id, person, level) rows of the share table.
    pub shares: RefCell<Vec<(String, String, String)>>,
    /// Every job call as (operation, queue, parameters).
    pub jobs: RefCell<Vec<(String, String, Value)>>,
    /// The account's saved time zone per person. A missing entry makes the lookup fail.
    pub zones: RefCell<Vec<(String, String)>>,
    pub calls: RefCell<Vec<String>>,
    /// When set, every database call fails with this message.
    pub db_failure: RefCell<Option<String>>,
    /// The host clock. Tests move it with `advance`.
    pub clock: RefCell<String>,
    /// Every notification as posted, upserted by event key like the real host.
    pub notifications: RefCell<Vec<Value>>,
    /// Queued jobs as {id, queue, actor, key, state, params}.
    pub queue: RefCell<Vec<Value>>,
    /// Keyed schedules as (key, timezone, cron).
    pub schedules: RefCell<Vec<(String, String, String)>>,
    /// Canned public-API answers as (person, module, name, answer). A missing entry fails the
    /// call, like a module that is not installed. `None` makes the call fail.
    pub answers: RefCell<Vec<ApiAnswer>>,
    /// Every public-API call as (person, module, name, parameters).
    pub api_calls: RefCell<Vec<(String, String, String, Value)>>,
    /// A stand-in for Tasks. When `Some`, its own-account rules answer the task calls: a person
    /// reads and changes only tasks they own. Entries carry `ownerUserId` and the task fields.
    pub tasks: RefCell<Option<Vec<Value>>>,
    /// The router's answer: `Ok(text)` or `Err(message)`. Unset fails like a server with no model.
    pub ai_reply: RefCell<Option<std::result::Result<String, String>>>,
    /// Every router call as (resource, parameters).
    pub ai_calls: RefCell<Vec<(String, Value)>>,
    /// Active ratings as (person, target kind, rating kind, target ref). The feedback port
    /// answers from the caller's own rows only.
    pub ratings: RefCell<Vec<(String, String, String, String)>>,
    /// Rating ids as (id, person, target kind, rating kind, target ref), kept beside `ratings`.
    pub rating_ids: RefCell<Vec<RatingId>>,
    /// When true, recording a rating fails.
    pub record_fails: Cell<bool>,
    /// When true, archiving a task fails.
    pub archive_fails: Cell<bool>,
    ids: Cell<u32>,
}

impl Fake {
    pub fn new() -> Self {
        Self {
            actor: Cell::new(A),
            definitions: RefCell::new(vec![]),
            runs: RefCell::new(vec![]),
            shares: RefCell::new(vec![]),
            jobs: RefCell::new(vec![]),
            zones: RefCell::new(vec![]),
            calls: RefCell::new(vec![]),
            db_failure: RefCell::new(None),
            clock: RefCell::new(NOW.into()),
            notifications: RefCell::new(vec![]),
            queue: RefCell::new(vec![]),
            schedules: RefCell::new(vec![]),
            answers: RefCell::new(vec![]),
            api_calls: RefCell::new(vec![]),
            tasks: RefCell::new(None),
            ai_reply: RefCell::new(None),
            ai_calls: RefCell::new(vec![]),
            ratings: RefCell::new(vec![]),
            rating_ids: RefCell::new(vec![]),
            record_fails: Cell::new(false),
            archive_fails: Cell::new(false),
            ids: Cell::new(0),
        }
    }
    /// Records an active rating for a person, as the feedback owner would store it.
    pub fn rate(&self, person: &str, target_kind: &str, kind: &str, target_ref: &str) {
        self.ratings.borrow_mut().push((
            person.into(),
            target_kind.into(),
            kind.into(),
            target_ref.into(),
        ));
    }
    /// Takes the rating back, as Undo does.
    pub fn unrate(&self, person: &str, target_kind: &str, kind: &str, target_ref: &str) {
        self.ratings.borrow_mut().retain(|r| {
            r != &(
                person.into(),
                target_kind.into(),
                kind.into(),
                target_ref.into(),
            )
        });
    }
    pub fn as_actor(&self, actor: &'static str) {
        self.actor.set(actor);
    }
    pub fn zone(&self, person: &str, zone: &str) {
        self.zones.borrow_mut().push((person.into(), zone.into()));
    }
    /// Teaches a person's public-API answer. `None` makes that call fail.
    pub fn answer(&self, person: &str, module: &str, name: &str, answer: Option<Value>) {
        self.answers
            .borrow_mut()
            .push((person.into(), module.into(), name.into(), answer));
    }
    /// The Tasks rules the real module applies to these two calls.
    fn tasks_answer(&self, actor: &str, name: &str, p: &Value) -> Result<Value> {
        let mut guard = self.tasks.borrow_mut();
        let tasks = guard.as_mut().unwrap();
        let mine = |t: &Value| t["ownerUserId"] == actor;
        match name {
            "listBriefingTasks" if p["ids"].is_array() => {
                let wanted: Vec<&Value> = p["ids"].as_array().unwrap().iter().collect();
                Ok(
                    json!({"items": tasks.iter().filter(|t| mine(t) && wanted.contains(&&t["id"])).cloned().collect::<Vec<_>>()}),
                )
            }
            "listBriefingTasks" => Ok(
                json!({"items": tasks.iter().filter(|t| mine(t) && t["status"] == p["status"]).cloned().collect::<Vec<_>>()}),
            ),
            "createFollowUpTask" => {
                let id = self.next_id();
                tasks.push(json!({"id": id, "ownerUserId": actor, "title": p["title"], "description": p["description"], "status": "todo"}));
                Ok(json!({"task": {"id": id, "status": "todo"}}))
            }
            "setBriefingTaskStatus" => {
                if self.archive_fails.get() {
                    return Err(moss_module_sdk::Error::new("Archive refused"));
                }
                let Some(task) = tasks.iter_mut().find(|t| mine(t) && t["id"] == p["taskId"])
                else {
                    return Ok(json!({"task": null}));
                };
                if task["status"] == "done" {
                    return Err(moss_module_sdk::Error::new(
                        "Task status change not allowed",
                    ));
                }
                task["status"] = p["status"].clone();
                Ok(json!({"task": {"id": task["id"], "status": task["status"]}}))
            }
            _ => Err(moss_module_sdk::Error::new("Public call unavailable")),
        }
    }
    pub fn share(&self, definition: &str, person: &str, level: &str) {
        self.shares
            .borrow_mut()
            .push((definition.into(), person.into(), level.into()));
    }
    pub fn route(
        &self,
        method: &str,
        path: &str,
        params: &[(&str, &str)],
        body: Value,
    ) -> (u16, Value) {
        let request = RouteRequest {
            method: method.into(),
            path: path.into(),
            params: params
                .iter()
                .map(|(k, v)| ((*k).into(), (*v).into()))
                .collect(),
            query: Default::default(),
            body,
        };
        let response = moss_briefings_module::route(self, request);
        (response.status, response.body)
    }
    pub fn seed_run(
        &self,
        definition: &str,
        owner: &str,
        id: &str,
        created: &str,
        metadata: Value,
    ) {
        self.runs.borrow_mut().push(json!({
            "id": id, "definition_id": definition, "owner_user_id": owner, "status": "succeeded",
            "run_kind": "manual", "briefing_type": "morning", "summary_text": "Today you have two meetings.",
            "source_metadata": metadata, "created_at": created
        }));
    }
    pub fn advance(&self, milliseconds: i64) {
        let now = DateTime::parse_from_rfc3339(&self.clock.borrow())
            .unwrap()
            .with_timezone(&Utc);
        *self.clock.borrow_mut() = (now + Duration::milliseconds(milliseconds))
            .to_rfc3339_opts(SecondsFormat::Millis, true);
    }
    pub fn set_clock(&self, at: &str) {
        *self.clock.borrow_mut() = at.into();
    }
    pub fn finish_job(&self, id: &str, state: &str) {
        for job in self.queue.borrow_mut().iter_mut().filter(|j| j["id"] == id) {
            job["state"] = json!(state);
        }
    }
    /// Delivers one queue payload the way the worker does. Like the real host, a failed delivery
    /// leaves nothing behind: rows, notifications, queue and schedules return to their start.
    pub fn deliver<C: moss_briefings_module::compose::Composer>(
        &self,
        composer: &C,
        queue: &str,
        parameters: Value,
    ) -> Result<String> {
        let payload = json!({"queue": queue, "parameters": parameters}).to_string();
        self.deliver_raw(composer, &payload)
    }
    pub fn deliver_raw<C: moss_briefings_module::compose::Composer>(
        &self,
        composer: &C,
        payload: &str,
    ) -> Result<String> {
        let saved = (
            self.definitions.borrow().clone(),
            self.runs.borrow().clone(),
            self.notifications.borrow().clone(),
            self.queue.borrow().clone(),
            self.schedules.borrow().clone(),
        );
        let out = moss_briefings_module::jobs::handle_with(self, composer, payload);
        if out.is_err() {
            *self.definitions.borrow_mut() = saved.0;
            *self.runs.borrow_mut() = saved.1;
            *self.notifications.borrow_mut() = saved.2;
            *self.queue.borrow_mut() = saved.3;
            *self.schedules.borrow_mut() = saved.4;
        }
        out
    }
    fn level(&self, row: &Value, level: &str) -> bool {
        let actor = self.actor.get();
        row["owner_user_id"] == actor
            || self.shares.borrow().iter().any(|(d, p, l)| {
                row["id"] == json!(d) && p == actor && (level == "view" || l == "manage")
            })
    }
    /// Open tasks of one person.
    pub fn open_tasks(&self, person: &str) -> usize {
        self.tasks
            .borrow()
            .iter()
            .flatten()
            .filter(|t| t["ownerUserId"] == person && t["status"] == "todo")
            .count()
    }
    fn next_id(&self) -> String {
        let n = self.ids.get();
        self.ids.set(n + 1);
        format!("00000000-0000-4000-8000-{n:012x}")
    }
}

fn matches(row: &Value, filter: &Filter) -> bool {
    match filter {
        Filter::All => true,
        Filter::Owned => true,
        Filter::And { filters } => filters.iter().all(|f| matches(row, f)),
        Filter::Or { filters } => filters.iter().any(|f| matches(row, f)),
        Filter::Null { column, not } => row[column.as_str()].is_null() != *not,
        Filter::In { column, values } => values.contains(&row[column.as_str()]),
        Filter::Compare { column, op, value } => {
            let left = &row[column.as_str()];
            match op {
                Compare::Eq => left == value,
                Compare::Ne => left != value,
                _ => panic!("fake host does not model this comparison"),
            }
        }
    }
}

fn order_by(rows: &mut [Value], query: &Query) {
    for order in query.order.iter().rev() {
        rows.sort_by(|a, b| {
            let (x, y) = (
                a[order.column.as_str()].as_str().unwrap_or(""),
                b[order.column.as_str()].as_str().unwrap_or(""),
            );
            if order.descending {
                y.cmp(x)
            } else {
                x.cmp(y)
            }
        });
    }
}

impl Fake {
    fn query(&self, table: &str, query: Query) -> Vec<Value> {
        let actor = self.actor.get();
        match (table, query.kind.clone()) {
            ("app.briefing_definitions", Kind::Select) => {
                let mut rows: Vec<Value> = self
                    .definitions
                    .borrow()
                    .iter()
                    .filter(|r| self.level(r, "view") && matches(r, &query.filter))
                    .cloned()
                    .collect();
                order_by(&mut rows, &query);
                rows.into_iter()
                    .take(query.limit.unwrap_or(1000) as usize)
                    .collect()
            }
            ("app.briefing_definitions", Kind::Insert) => {
                let mut row = Map::new();
                row.insert("owner_user_id".into(), json!(actor));
                for (k, v) in &query.values {
                    row.insert(k.clone(), v.clone());
                }
                let row = Value::Object(row);
                self.definitions.borrow_mut().push(row.clone());
                vec![row]
            }
            ("app.briefing_definitions", Kind::Update) => {
                let mut out = vec![];
                for row in self.definitions.borrow_mut().iter_mut() {
                    if self.level(row, "manage") && matches(row, &query.filter) {
                        for (k, v) in &query.values {
                            row[k.as_str()] = v.clone();
                        }
                        out.push(row.clone());
                    }
                }
                out
            }
            ("app.briefing_runs", Kind::Insert) => {
                let mut row = Map::new();
                row.insert("owner_user_id".into(), json!(actor));
                for (k, v) in &query.values {
                    row.insert(k.clone(), v.clone());
                }
                let row = Value::Object(row);
                assert!(
                    !self.runs.borrow().iter().any(|r| r["id"] == row["id"]),
                    "duplicate run id"
                );
                self.runs.borrow_mut().push(row.clone());
                vec![row]
            }
            // The database role may insert and read runs but holds no UPDATE grant on them.
            ("app.briefing_runs", Kind::Update) => {
                panic!("permission denied for table briefing_runs")
            }
            ("app.briefing_runs", Kind::Select) => {
                let mut rows: Vec<Value> = self
                    .runs
                    .borrow()
                    .iter()
                    .filter(|r| r["owner_user_id"] == actor && matches(r, &query.filter))
                    .cloned()
                    .collect();
                order_by(&mut rows, &query);
                rows.into_iter()
                    .skip(query.offset as usize)
                    .take(query.limit.unwrap_or(1000) as usize)
                    .collect()
            }
            other => panic!("unexpected query {other:?}"),
        }
    }
}

impl Host for Fake {
    fn call(
        &self,
        port: &str,
        operation: &str,
        resource: &str,
        parameters: Value,
    ) -> Result<Value> {
        self.calls
            .borrow_mut()
            .push(format!("{port}.{operation}.{resource}"));
        match (port, operation) {
            ("context", "read") => {
                Ok(json!({"now": self.clock.borrow().clone(), "actorUserId": self.actor.get()}))
            }
            ("context", "uuid") => Ok(json!({"id": self.next_id()})),
            ("context", "local-date") => {
                let actor = self.actor.get();
                // The date is the instant's calendar date in UTC, which is enough for the fixed
                // clocks the tests use.
                let date = parameters["instant"].as_str().map(|at| at[..10].to_owned());
                match self.zones.borrow().iter().find(|(p, _)| p == actor) {
                    Some((_, zone)) => Ok(json!({"timezone": zone, "date": date})),
                    None => Err(moss_module_sdk::Error::new("No saved time zone")),
                }
            }
            ("jobs", "schedule") => {
                let key = parameters["key"].as_str().unwrap_or("").to_owned();
                self.schedules.borrow_mut().retain(|(k, _, _)| *k != key);
                self.schedules.borrow_mut().push((
                    key.clone(),
                    parameters["timezone"].as_str().unwrap_or("").into(),
                    parameters["cron"].as_str().unwrap_or("").into(),
                ));
                self.jobs
                    .borrow_mut()
                    .push(("schedule".into(), resource.into(), parameters));
                Ok(json!({"id": format!("job-{key}")}))
            }
            ("jobs", "enqueue-options") => {
                let actor = self.actor.get();
                let key = parameters["idempotencyKey"].clone();
                let taken = self
                    .queue
                    .borrow()
                    .iter()
                    .any(|j| j["actor"] == actor && j["queue"] == resource && j["key"] == key);
                if taken {
                    return Ok(json!({"id": null}));
                }
                let id = self.next_id();
                self.queue.borrow_mut().push(json!({
                    "id": id, "queue": resource, "actor": actor, "key": key,
                    "state": "pending", "params": parameters["params"].clone(),
                }));
                Ok(json!({"id": id}))
            }
            ("jobs", "read") => {
                let actor = self.actor.get();
                let found = self
                    .queue
                    .borrow()
                    .iter()
                    .find(|j| {
                        j["actor"] == actor
                            && j["queue"] == resource
                            && (j["id"] == parameters["id"]
                                || (!parameters["idempotencyKey"].is_null()
                                    && j["key"] == parameters["idempotencyKey"]))
                    })
                    .cloned();
                Ok(
                    json!({"job": found.map(|j| json!({"id": j["id"], "state": j["state"], "params": j["params"]}))}),
                )
            }
            ("jobs", "list-open") => {
                let actor = self.actor.get();
                let jobs: Vec<Value> = self
                    .queue
                    .borrow()
                    .iter()
                    .filter(|j| {
                        j["actor"] == actor && j["queue"] == resource && j["state"] == "pending"
                    })
                    .map(|j| json!({"id": j["id"], "state": j["state"], "params": j["params"]}))
                    .collect();
                Ok(json!({"jobs": jobs}))
            }
            ("jobs", "read-schedule") => {
                let key = parameters["key"].as_str().unwrap_or("");
                let found = self
                    .schedules
                    .borrow()
                    .iter()
                    .find(|(k, _, _)| k == key)
                    .cloned();
                Ok(
                    json!({"schedule": found.map(|(_, zone, cron)| json!({"timezone": zone, "cron": cron}))}),
                )
            }
            ("api", "call") => {
                let actor = self.actor.get();
                let name = parameters["name"].as_str().unwrap_or("").to_owned();
                self.api_calls.borrow_mut().push((
                    actor.into(),
                    resource.into(),
                    name.clone(),
                    parameters["parameters"].clone(),
                ));
                if resource == "tasks" && self.tasks.borrow().is_some() {
                    return self.tasks_answer(actor, &name, &parameters["parameters"]);
                }
                let found = self
                    .answers
                    .borrow()
                    .iter()
                    .rev()
                    .find(|(p, m, n, _)| p == actor && m == resource && *n == name)
                    .cloned();
                match found {
                    Some((_, _, _, Some(answer))) => Ok(answer),
                    // Calendar always reports the switches, on unless the person turned one off.
                    None if resource == "calendar" && name == "getSourceSwitches" => {
                        Ok(json!({"briefings": true, "planning": true}))
                    }
                    None if resource == "calendar" && name == "dispatchDayPlanApply" => {
                        Ok(json!({"queued": true}))
                    }
                    _ => Err(moss_module_sdk::Error::new("Public call unavailable")),
                }
            }
            ("feedback", "active") => {
                let actor = self.actor.get();
                let (surface, kind) = (
                    parameters["surface"].as_str().unwrap_or(""),
                    parameters["kind"].as_str().unwrap_or(""),
                );
                assert_eq!(surface, "briefing");
                let refs: Vec<String> = self
                    .ratings
                    .borrow()
                    .iter()
                    .filter(|(p, t, k, _)| p == actor && t == resource && k == kind)
                    .map(|(_, _, _, r)| r.clone())
                    .collect();
                Ok(json!({"refs": refs}))
            }
            ("feedback", "record") => {
                let actor = self.actor.get();
                if self.record_fails.get() {
                    return Err(moss_module_sdk::Error::new("Rating refused"));
                }
                let id = self.next_id();
                let (kind, target) = (
                    parameters["kind"].as_str().unwrap().to_owned(),
                    parameters["targetRef"].as_str().unwrap().to_owned(),
                );
                self.rate(actor, resource, &kind, &target);
                self.rating_ids.borrow_mut().push((
                    id.clone(),
                    actor.into(),
                    resource.into(),
                    kind,
                    target,
                ));
                Ok(json!({"id": id}))
            }
            ("feedback", "undo") => {
                let actor = self.actor.get();
                let found = self
                    .rating_ids
                    .borrow()
                    .iter()
                    .find(|r| {
                        r.0 == parameters["id"].as_str().unwrap_or("")
                            && r.1 == actor
                            && r.2 == resource
                    })
                    .cloned();
                let Some((id, _, kind, rating, target)) = found else {
                    return Err(moss_module_sdk::Error::new("Feedback not found"));
                };
                self.rating_ids.borrow_mut().retain(|r| r.0 != id);
                self.unrate(actor, &kind, &rating, &target);
                Ok(json!({"undone": true}))
            }
            ("ai", "generate") => {
                self.ai_calls
                    .borrow_mut()
                    .push((resource.into(), parameters));
                match self.ai_reply.borrow().clone() {
                    Some(Ok(text)) => Ok(json!({"text": text})),
                    Some(Err(message)) => Err(moss_module_sdk::Error::new(&message)),
                    None => Err(moss_module_sdk::Error::new(
                        "Text generation is not set up on this server",
                    )),
                }
            }
            ("notify", "post") => {
                let mut sent = self.notifications.borrow_mut();
                let key = parameters["eventKey"].clone();
                match sent
                    .iter_mut()
                    .find(|n| !key.is_null() && n["eventKey"] == key)
                {
                    Some(existing) => *existing = parameters,
                    None => sent.push(parameters),
                }
                Ok(json!({}))
            }
            ("jobs", "unschedule") => {
                if let Some(key) = parameters["id"]
                    .as_str()
                    .and_then(|id| id.strip_prefix("job-"))
                {
                    self.schedules.borrow_mut().retain(|(k, _, _)| k != key);
                }
                self.jobs
                    .borrow_mut()
                    .push(("unschedule".into(), resource.into(), parameters));
                Ok(json!({}))
            }
            ("db", "query") => {
                if let Some(message) = self.db_failure.borrow().as_ref() {
                    return Err(moss_module_sdk::Error::new(message));
                }
                let query: Query = serde_json::from_value(parameters)?;
                Ok(Value::Array(self.query(resource, query)))
            }
            _ => panic!("unexpected host call {port}.{operation}"),
        }
    }
}
