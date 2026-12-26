#![allow(dead_code)]
//! An in-memory host that mimics the row rules the guest relies on. Every table is owner-only,
//! the unique rules of the real tables apply, and deletes return the rows removed. The
//! real-database tests in the host crate prove the same rules in Postgres.
use moss_module_sdk::{
    query::{Compare, Conflict, Filter, Kind, Query},
    Error, Host, Result, RouteRequest,
};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

pub const A: &str = "00000000-0000-4000-8000-00000000000a";
pub const B: &str = "00000000-0000-4000-8000-00000000000b";

pub struct Fake {
    pub actor: Cell<&'static str>,
    pub tables: RefCell<BTreeMap<String, Vec<Value>>>,
    /// Every host call as (port, operation, resource, parameters).
    pub calls: RefCell<Vec<(String, String, String, Value)>>,
    pub db_failure: RefCell<Option<String>>,
    /// Answers for the public-web read, by exact address. An address not listed fails as `network`.
    pub pages: RefCell<BTreeMap<String, Value>>,
    /// Replies the model gives, first in first out. An empty queue makes the model call fail.
    pub model: RefCell<Vec<Result<String>>>,
    /// The person's key-value files, by (person, name).
    pub files: RefCell<BTreeMap<(String, String), Value>>,
    /// The host clock in milliseconds since the epoch.
    pub clock: Cell<i64>,
    /// Memory entities by id (name, summary, status) and aliases by alias text.
    pub entities: RefCell<BTreeMap<String, Value>>,
    pub aliases: RefCell<BTreeMap<String, String>>,
    /// Set to make every Memory call fail.
    pub memory_down: Cell<bool>,
    ids: Cell<u32>,
}

impl Fake {
    pub fn new() -> Self {
        Self {
            actor: Cell::new(A),
            tables: RefCell::new(BTreeMap::new()),
            calls: RefCell::new(vec![]),
            db_failure: RefCell::new(None),
            pages: RefCell::new(BTreeMap::new()),
            model: RefCell::new(vec![]),
            files: RefCell::new(BTreeMap::new()),
            clock: Cell::new(1_794_000_000_000),
            entities: RefCell::new(BTreeMap::new()),
            aliases: RefCell::new(BTreeMap::new()),
            memory_down: Cell::new(false),
            ids: Cell::new(0),
        }
    }
    pub fn as_actor(&self, actor: &'static str) {
        self.actor.set(actor);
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
        let response = moss_goals_module::route(self, request);
        (response.status, response.body)
    }
    fn next_id(&self) -> String {
        let n = self.ids.get();
        self.ids.set(n + 1);
        format!("00000000-0000-4000-8000-{n:012x}")
    }
    /// Puts a row in a table for a person, filling the id and a rising creation time.
    pub fn seed(&self, table: &str, owner: &str, mut row: Value) -> String {
        let id = self.next_id();
        row["id"] = json!(id);
        row["owner_user_id"] = json!(owner);
        let n = self.ids.get();
        row["created_at"] = json!(format!(
            "2026-11-11T10:{:02}:{:02}.000+00:00",
            n / 60,
            n % 60
        ));
        self.tables
            .borrow_mut()
            .entry(table.into())
            .or_default()
            .push(row);
        id
    }
    pub fn page(&self, url: &str, status: u16, content_type: &str, body: &str) {
        self.pages.borrow_mut().insert(
            url.into(),
            json!({"ok":true,"status":status,"finalUrl":url,"contentType":content_type,"body":body,"truncated":false,"hopCount":0,"encoding":"utf-8"}),
        );
    }
    /// A page that answers from another address after a redirect.
    pub fn moved(&self, from: &str, to: &str, content_type: &str, body: &str) {
        self.pages.borrow_mut().insert(
            from.into(),
            json!({"ok":true,"status":200,"finalUrl":to,"contentType":content_type,"body":body,"truncated":false,"hopCount":1,"encoding":"utf-8"}),
        );
    }
    pub fn fails(&self, url: &str, reason: &str) {
        self.pages
            .borrow_mut()
            .insert(url.into(), json!({"ok":false,"reason":reason}));
    }
    pub fn model_says(&self, text: &str) {
        self.model.borrow_mut().push(Ok(text.into()));
    }
    pub fn model_calls(&self) -> usize {
        self.calls
            .borrow()
            .iter()
            .filter(|(p, _, _, _)| p == "ai")
            .count()
    }
    pub fn fetched(&self) -> Vec<String> {
        self.calls
            .borrow()
            .iter()
            .filter(|(p, _, _, _)| p == "fetch")
            .map(|(_, _, _, v)| v["url"].as_str().unwrap_or("").to_owned())
            .collect()
    }
    pub fn rows(&self, table: &str) -> Vec<Value> {
        self.tables.borrow().get(table).cloned().unwrap_or_default()
    }
}

fn matches(row: &Value, filter: &Filter) -> bool {
    match filter {
        Filter::All | Filter::Owned => true,
        Filter::And { filters } => filters.iter().all(|f| matches(row, f)),
        Filter::Or { filters } => filters.iter().any(|f| matches(row, f)),
        Filter::Null { column, not } => row[column.as_str()].is_null() != *not,
        Filter::In { column, values } => values.contains(&row[column.as_str()]),
        Filter::Compare { column, op, value } => match op {
            Compare::Eq => &row[column.as_str()] == value,
            Compare::Ne => &row[column.as_str()] != value,
            Compare::Gt => {
                row[column.as_str()].as_str().unwrap_or("") > value.as_str().unwrap_or("")
            }
            _ => panic!("fake host does not model this comparison"),
        },
    }
}

/// The unique rules of the real tables.
fn clash(table: &str, a: &Value, b: &Value) -> bool {
    let same = |k: &str| a[k] == b[k];
    if !same("owner_user_id") {
        return false;
    }
    let _ = table;
    same("id")
}

impl Fake {
    /// A small stand-in for the Memory module's public calls.
    fn memory(&self, call: &Value) -> Result<Value> {
        self.memory_inner(call).map(|ok| {
            if ok.get("error").is_some() {
                ok
            } else {
                json!({"ok": ok})
            }
        })
    }

    fn memory_inner(&self, call: &Value) -> Result<Value> {
        if self.memory_down.get() {
            return Ok(json!({"error": {"statusCode": 503, "error": "Memory is down"}}));
        }
        let p = &call["parameters"];
        let mut entities = self.entities.borrow_mut();
        match call["name"].as_str().unwrap_or("") {
            "findEntityByAlias" => {
                let found = self
                    .aliases
                    .borrow()
                    .get(p["alias"].as_str().unwrap_or(""))
                    .cloned();
                Ok(json!({"entityId": found}))
            }
            "createEntity" => {
                let id = self.next_id();
                let entity = json!({"id":id,"kind":p["kind"],"name":p["name"],"summary":p["summary"],
                    "importance":p["importance"],"pinned":p["pinned"],"status":"active"});
                entities.insert(id, entity.clone());
                Ok(json!({"entity": entity}))
            }
            "updateEntity" => {
                let e = entities
                    .get_mut(p["id"].as_str().unwrap_or(""))
                    .ok_or_else(|| Error::new("No entity"))?;
                e["name"] = p["name"].clone();
                e["summary"] = p["summary"].clone();
                Ok(json!({}))
            }
            "addAlias" => {
                self.aliases.borrow_mut().insert(
                    p["alias"].as_str().unwrap_or("").into(),
                    p["entityId"].as_str().unwrap_or("").into(),
                );
                Ok(json!({"id": "alias"}))
            }
            "forgetEntity" => {
                if let Some(e) = entities.get_mut(p["id"].as_str().unwrap_or("")) {
                    e["status"] = json!("archived");
                }
                Ok(json!({}))
            }
            _ => Err(Error::new("Unknown memory call")),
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
        self.calls.borrow_mut().push((
            port.into(),
            operation.into(),
            resource.into(),
            parameters.clone(),
        ));
        let actor = self.actor.get();
        match (port, operation) {
            ("db", "query") => {}
            ("context", "read") => {
                let at = chrono::DateTime::from_timestamp_millis(self.clock.get()).unwrap();
                return Ok(
                    json!({"actorUserId": actor, "now": at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)}),
                );
            }
            ("jobs", "enqueue-after-commit") => return Ok(json!({})),
            ("api", "call") => return self.memory(&parameters),
            ("context", "uuid") => return Ok(json!({"id": self.next_id()})),
            ("kv", "get") => {
                return Ok(self
                    .files
                    .borrow()
                    .get(&(actor.to_owned(), resource.to_owned()))
                    .cloned()
                    .unwrap_or(Value::Null))
            }
            ("kv", "set") => {
                self.files
                    .borrow_mut()
                    .insert((actor.to_owned(), resource.to_owned()), parameters);
                return Ok(json!({}));
            }
            ("fetch", "get") => {
                let url = parameters["url"].as_str().unwrap_or("");
                return Ok(self
                    .pages
                    .borrow()
                    .get(url)
                    .cloned()
                    .unwrap_or_else(|| json!({"ok":false,"reason":"network"})));
            }
            ("ai", "generate") => {
                let mut queue = self.model.borrow_mut();
                if queue.is_empty() {
                    return Err(Error::new("No model"));
                }
                return queue.remove(0).map(|text| json!({"text": text}));
            }
            _ => return Err(Error::new("Unexpected host call")),
        }
        if let Some(message) = self.db_failure.borrow().clone() {
            return Err(Error::new(message));
        }
        let query: Query = serde_json::from_value(parameters)?;
        let mut tables = self.tables.borrow_mut();
        let rows = tables.entry(resource.to_owned()).or_default();
        match query.kind {
            Kind::Select => {
                let mut found: Vec<Value> = rows
                    .iter()
                    .filter(|r| r["owner_user_id"] == actor && matches(r, &query.filter))
                    .cloned()
                    .collect();
                for order in query.order.iter().rev() {
                    found.sort_by(|a, b| {
                        let (x, y) = (&a[order.column.as_str()], &b[order.column.as_str()]);
                        let ord = match (x.as_i64(), y.as_i64()) {
                            (Some(x), Some(y)) => x.cmp(&y),
                            _ => x.as_str().unwrap_or("").cmp(y.as_str().unwrap_or("")),
                        };
                        if order.descending {
                            ord.reverse()
                        } else {
                            ord
                        }
                    });
                }
                Ok(json!(found
                    .into_iter()
                    .take(query.limit.unwrap_or(1000) as usize)
                    .collect::<Vec<_>>()))
            }
            Kind::Insert => {
                drop(tables);
                let id = self.next_id();
                let n = self.ids.get();
                let mut row = json!({"id": id, "owner_user_id": actor,
                    "created_at": format!("2026-11-11T10:{:02}:{:02}.000+00:00", n / 60, n % 60)});
                for (k, v) in &query.values {
                    row[k.as_str()] = v.clone();
                }
                if resource == "app.moss_goals" {
                    for (k, v) in [
                        ("status", json!("active")),
                        ("next_review_at", Value::Null),
                        ("last_progress_summary", Value::Null),
                        ("last_progress_at", Value::Null),
                        ("blocker_summary", Value::Null),
                        ("next_suggested_action", Value::Null),
                        ("completed_at", Value::Null),
                        ("archived_at", Value::Null),
                    ] {
                        if row.get(k).is_none() {
                            row[k] = v;
                        }
                    }
                    row["updated_at"] = row["created_at"].clone();
                }
                if resource == "app.moss_goal_evidence" && row.get("occurred_at").is_none() {
                    row["occurred_at"] = Value::Null;
                }
                let mut tables = self.tables.borrow_mut();
                let rows = tables.entry(resource.to_owned()).or_default();
                if let Some(at) = rows.iter().position(|r| clash(resource, r, &row)) {
                    if let Conflict::Update { values, .. } = &query.conflict {
                        for (k, v) in values {
                            rows[at][k.as_str()] = v.clone();
                        }
                        return Ok(json!([rows[at].clone()]));
                    }
                    assert_eq!(
                        query.conflict,
                        Conflict::Ignore,
                        "a clash needs the ignore or update rule"
                    );
                    return Ok(json!([]));
                }
                rows.push(row.clone());
                Ok(json!([row]))
            }
            Kind::Update => {
                let mut changed = vec![];
                for row in rows
                    .iter_mut()
                    .filter(|r| r["owner_user_id"] == actor && matches(r, &query.filter))
                {
                    for (k, v) in &query.values {
                        row[k.as_str()] = v.clone();
                    }
                    changed.push(row.clone());
                }
                Ok(json!(changed))
            }
            Kind::Delete => {
                let (gone, kept): (Vec<Value>, Vec<Value>) = rows
                    .drain(..)
                    .partition(|r| r["owner_user_id"] == actor && matches(r, &query.filter));
                *rows = kept;
                Ok(json!(gone))
            }
        }
    }
}
