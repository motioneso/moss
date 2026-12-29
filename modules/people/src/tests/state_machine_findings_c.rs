//! Merge and match-review states, over an in-memory copy of the People tables.
use moss_module_sdk::{
    query::{Compare, Conflict, Filter, Kind, Query},
    Error, Host, Result,
};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::BTreeMap};

const ANITA: &str = "00000000-0000-4000-8000-0000000000a3";
const PEOPLE: &str = "app.person_context_people";
const LINKS: &str = "app.person_context_links";
const IDENTITIES: &str = "app.person_context_identities";
const CANDIDATES: &str = "app.person_context_match_candidates";
const EVENTS: &str = "app.person_context_events";
const ANN: &str = "00000000-0000-4000-8000-0000000000a1";
const ANNIE: &str = "00000000-0000-4000-8000-0000000000a2";

/// The People tables in memory, with the unique rule of the real links table.
#[derive(Default)]
struct Tables(RefCell<BTreeMap<String, Vec<Value>>>);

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
            _ => panic!("the fake does not model this comparison"),
        },
    }
}

fn links_clash(rows: &[Value]) -> bool {
    let key = |r: &Value| {
        ["person_id", "source_ref_hash", "link_kind"].map(|column| r[column].to_string())
    };
    rows.iter()
        .enumerate()
        .any(|(at, row)| rows[..at].iter().any(|other| key(other) == key(row)))
}

impl Host for Tables {
    fn call(&self, port: &str, operation: &str, table: &str, parameters: Value) -> Result<Value> {
        match (port, operation) {
            ("context", "read") => return Ok(json!({"now":"2026-11-11T10:00:00.000Z"})),
            ("db", "query") => {}
            _ => return Err(Error::new("Unexpected host call")),
        }
        let mut parameters = parameters;
        parameters.as_object_mut().unwrap().remove("nullsFirst");
        let query: Query = serde_json::from_value(parameters)?;
        let mut tables = self.0.borrow_mut();
        let rows = tables.entry(table.to_owned()).or_default();
        match query.kind {
            Kind::Select => Ok(json!(rows
                .iter()
                .filter(|r| matches(r, &query.filter))
                .skip(query.offset as usize)
                .take(query.limit.unwrap_or(1000) as usize)
                .collect::<Vec<_>>())),
            Kind::Insert => {
                assert_eq!(query.conflict, Conflict::Error);
                let mut row = json!({"id": format!("row-{}", rows.len())});
                for (column, value) in &query.values {
                    row[column.as_str()] = value.clone();
                }
                rows.push(row.clone());
                Ok(json!([row]))
            }
            Kind::Update => {
                let mut next = rows.clone();
                let mut changed = vec![];
                for row in next.iter_mut().filter(|r| matches(r, &query.filter)) {
                    for (column, value) in &query.values {
                        row[column.as_str()] = value.clone();
                    }
                    changed.push(row.clone());
                }
                if table == LINKS && links_clash(&next) {
                    return Err(Error::new("Database request failed"));
                }
                *rows = next;
                Ok(json!(changed))
            }
            Kind::Delete => panic!("the fake does not model deletes"),
        }
    }
}

fn two_people() -> Tables {
    let tables = Tables::default();
    tables.0.borrow_mut().insert(
        PEOPLE.into(),
        [(ANN, "Ann"), (ANNIE, "Annie")]
            .map(|(id, name)| {
                json!({"id":id,"display_name":name,"status":"active",
                    "merged_into_person_id":null,"merged_at":null})
            })
            .to_vec(),
    );
    tables
}

fn call(tables: &Tables, method: &str, path: &str, id: &str, body: Value) -> Result<Value> {
    let request = json!({"method":method,"path":path,"params":{"id":id},"query":{},"body":body});
    let reply = moss_people::guest::handle(tables, "route", &request.to_string())?;
    Ok(serde_json::from_str(&reply)?)
}

fn merge(tables: &Tables, into: &str, from: &str) -> Result<Value> {
    call(
        tables,
        "POST",
        "/people/:id/merge",
        into,
        json!({"secondaryPersonId":from}),
    )
}

fn active(tables: &Tables) -> usize {
    tables.0.borrow()[PEOPLE]
        .iter()
        .filter(|p| p["status"] == "active")
        .count()
}

#[test]
fn a_person_cannot_be_merged_into_themselves() {
    let tables = two_people();
    let reply = merge(&tables, ANN, ANN).unwrap();
    assert_eq!(active(&tables), 2, "Ann is hidden and points at Ann");
    assert_eq!(reply["status"], 409);
    assert_eq!(
        reply["body"]["error"],
        "A person cannot be merged into themselves."
    );
}

#[test]
fn merging_back_the_other_way_leaves_one_person_visible() {
    let tables = two_people();
    let first = merge(&tables, ANN, ANNIE).unwrap();
    assert_eq!(first["status"], 200, "{first}");
    assert_eq!(active(&tables), 1);
    let back = merge(&tables, ANNIE, ANN).unwrap();
    assert_eq!(active(&tables), 1, "both people are merged into each other");
    let again = merge(&tables, ANN, ANNIE).unwrap();
    for refused in [back, again] {
        assert_eq!(refused["status"], 409);
        assert_eq!(
            refused["body"]["error"],
            "One of these people was already merged into someone else."
        );
    }
    assert_eq!(rows(&tables, EVENTS), 1);
}

#[test]
fn a_merged_person_follows_the_person_they_were_merged_into() {
    let tables = two_people();
    tables.0.borrow_mut().get_mut(PEOPLE).unwrap().push(json!({
        "id":ANITA,"display_name":"Anita","status":"active",
        "merged_into_person_id":null,"merged_at":null}));
    assert_eq!(merge(&tables, ANNIE, ANITA).unwrap()["status"], 200);
    assert_eq!(merge(&tables, ANN, ANNIE).unwrap()["status"], 200);
    for merged in &tables.0.borrow()[PEOPLE][1..] {
        assert_eq!(merged["merged_into_person_id"], ANN, "{merged}");
    }
}

#[test]
fn two_people_who_share_a_source_can_be_merged() {
    let tables = two_people();
    tables.0.borrow_mut().insert(
        LINKS.into(),
        vec![
            json!({"id":"l1","person_id":ANN,"source_ref_hash":"mail-1","link_kind":"email"}),
            json!({"id":"l2","person_id":ANNIE,"source_ref_hash":"mail-1","link_kind":"email"}),
            json!({"id":"l3","person_id":ANNIE,"source_ref_hash":"mail-1","link_kind":"sender"}),
            json!({"id":"l4","person_id":ANNIE,"source_ref_hash":"mail-2","link_kind":"email"}),
        ],
    );
    let reply = merge(&tables, ANN, ANNIE);
    assert!(
        reply.as_ref().is_ok_and(|r| r["status"] == 200),
        "the merge fails with {reply:?}"
    );
    let owners: Vec<_> = tables.0.borrow()[LINKS]
        .iter()
        .map(|link| link["person_id"].clone())
        .collect();
    assert_eq!(owners, [ANN, ANNIE, ANN, ANN], "only the repeat stays");
}

fn suggestion() -> Tables {
    let tables = two_people();
    tables.0.borrow_mut().insert(
        CANDIDATES.into(),
        vec![
            json!({"id":"c1","candidate_kind":"link_identity","status":"pending",
            "primary_person_id":ANN,"identity_id":"i1","confidence":0.9}),
        ],
    );
    tables
}

fn decide(tables: &Tables, action: &str) -> Value {
    let path = format!("/people/match-candidates/:id/{action}");
    call(tables, "POST", &path, "c1", Value::Null).unwrap()
}

fn rows(tables: &Tables, table: &str) -> usize {
    tables.0.borrow().get(table).map_or(0, Vec::len)
}

#[test]
fn accepting_a_suggestion_twice_adds_one_alias() {
    let tables = suggestion();
    assert_eq!(decide(&tables, "accept")["status"], 200);
    assert_eq!(decide(&tables, "accept")["status"], 200);
    assert_eq!(rows(&tables, IDENTITIES), 1, "the alias is stored twice");
    assert_eq!(rows(&tables, EVENTS), 1);
}

#[test]
fn an_accepted_suggestion_is_final() {
    let tables = suggestion();
    assert_eq!(decide(&tables, "accept")["status"], 200);
    for action in ["reject", "suppress"] {
        let reply = decide(&tables, action);
        assert_eq!(reply["status"], 409);
        assert_eq!(reply["body"]["error"], "This match was already accepted.");
    }
    assert_eq!(tables.0.borrow()[CANDIDATES][0]["status"], "accepted");
}

#[test]
fn a_rejected_suggestion_can_still_be_accepted_once() {
    let tables = suggestion();
    for action in ["reject", "reject", "accept", "accept"] {
        assert_eq!(decide(&tables, action)["status"], 200);
    }
    assert_eq!(rows(&tables, IDENTITIES), 1);
    assert_eq!(rows(&tables, EVENTS), 2, "one rejection and one acceptance");
}
