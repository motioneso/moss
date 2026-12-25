//! Reproductions for the state machine audit, part C. Each test fails until its finding is fixed.
use moss_module_sdk::{
    query::{Compare, Conflict, Filter, Kind, Query},
    Error, Host, Result,
};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::BTreeMap};

const PEOPLE: &str = "app.person_context_people";
const LINKS: &str = "app.person_context_links";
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
#[ignore = "JS-785: F-14-3 a person can be merged into themselves"]
fn a_person_cannot_be_merged_into_themselves() {
    let tables = two_people();
    let _ = merge(&tables, ANN, ANN);
    assert_eq!(active(&tables), 2, "Ann is hidden and points at Ann");
}

#[test]
#[ignore = "JS-785: F-14-3 two merges in opposite directions hide both people"]
fn merging_back_the_other_way_leaves_one_person_visible() {
    let tables = two_people();
    let first = merge(&tables, ANN, ANNIE).unwrap();
    assert_eq!(first["status"], 200, "{first}");
    assert_eq!(active(&tables), 1);
    let _ = merge(&tables, ANNIE, ANN);
    assert_eq!(active(&tables), 1, "both people are merged into each other");
}

#[test]
#[ignore = "JS-785: F-14-4 two people who share a source cannot be merged"]
fn two_people_who_share_a_source_can_be_merged() {
    let tables = two_people();
    tables.0.borrow_mut().insert(
        LINKS.into(),
        vec![
            json!({"id":"l1","person_id":ANN,"source_ref_hash":"mail-1","link_kind":"email"}),
            json!({"id":"l2","person_id":ANNIE,"source_ref_hash":"mail-1","link_kind":"email"}),
        ],
    );
    let reply = merge(&tables, ANN, ANNIE);
    assert!(
        reply.as_ref().is_ok_and(|r| r["status"] == 200),
        "the merge fails with {reply:?}"
    );
}
