//! JS-785 audit proofs. Each ignored test states the wanted behaviour and fails today.
mod common;

use moss_module_sdk::{Host, Result};
use serde_json::{json, Value};
use std::cell::RefCell;

const MUTATION: &str = "TRANSACTIONS_SYNC_MUTATION_DURING_PAGINATION";

/// A bank with three pages. Once its data changes, only a read from the first page works.
struct Bank {
    db: common::Fake,
    changed: RefCell<bool>,
    cursors: RefCell<Vec<Value>>,
}

impl Host for Bank {
    fn call(&self, port: &str, operation: &str, resource: &str, input: Value) -> Result<Value> {
        if (port, operation) != ("credentials", "request") {
            return self.db.call(port, operation, resource, input);
        }
        let url = input["url"].as_str().unwrap();
        if url.ends_with("/accounts/balance/get") {
            return Ok(json!({"status":200,"body":{"accounts":[]}}));
        }
        assert!(url.ends_with("/transactions/sync"), "unexpected {url}");
        let cursor = input["body"]["cursor"].clone();
        self.cursors.borrow_mut().push(cursor.clone());
        if cursor.is_null() {
            self.changed.replace(false);
        } else if *self.changed.borrow() {
            return Ok(json!({"status":400,"body":{"error_code":MUTATION}}));
        }
        let (next, more) = match cursor.as_str() {
            None => ("c1", true),
            Some("c1") => ("c2", true),
            Some("c2") => ("c3", false),
            other => panic!("unexpected cursor {other:?}"),
        };
        Ok(json!({"status":200,"body":{
            "added":[{"transaction_id":format!("t-{next}"),"account_id":"account",
                "date":"2026-11-01","amount":1,"name":"Shop"}],
            "modified":[],"removed":[],"next_cursor":next,"has_more":more}}))
    }
}

impl Bank {
    fn run(&self) -> Value {
        moss_finance_module::sync::run(self).unwrap()["items"][0].clone()
    }
}

#[test]
#[ignore = "JS-785: F-16-2 a bank change between two sync runs leaves the bank stuck in error"]
fn a_bank_change_between_two_runs_restarts_from_the_first_page() {
    let bank = Bank {
        db: common::Fake::new(),
        changed: RefCell::new(false),
        cursors: RefCell::new(vec![]),
    };
    bank.db.seed(
        "app.finance_items",
        common::A,
        json!({"item_id":"bank","status":"connected"}),
    );
    bank.db.seed(
        "app.finance_bank_links",
        common::A,
        json!({"item_id":"bank","slot":"slot","sync_cursor":null}),
    );

    // The first run stops after two of three pages and saves the middle cursor.
    assert_eq!(bank.run()["status"], "connected");
    assert_eq!(
        bank.db.rows("app.finance_bank_links")[0]["sync_cursor"],
        "c2"
    );

    bank.changed.replace(true);
    bank.cursors.borrow_mut().clear();
    let later: Vec<Value> = (0..3).map(|_| bank.run()["status"].clone()).collect();
    assert_eq!(
        later.last().unwrap(),
        "connected",
        "statuses {later:?}, cursors asked {:?}",
        bank.cursors.borrow()
    );
}
