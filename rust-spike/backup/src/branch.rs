//! Rolling back after Rust accepted writes (phase 8, part 4a): freeze, branch and list.
//!
//! `freeze` stops Rust for good, lists every record written since the import, takes a backup of
//! the Rust data (which holds its side-effect receipts), proves the backup restores and shows the
//! same list, pins it, and writes the retired mark with `writes: true`. The original Docker data
//! is never touched here. Reconciling outside effects and restarting the old app is part 4b.
//!
//! The import records one hash per row in `moss_rollback.baseline_rows`. A row is written after
//! the watermark when its hash is not in that table. The list carries record IDs and counts,
//! never row content, and lives in the private `rollback-branch.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use bundled_db::cluster::{self, Bundle, Listen};
use bundled_db::layout::Layout;
use bundled_db::{secrets, APP_DATABASE, SUPERUSER};
use portability::update_fence;
use serde_json::{json, Value};

use crate::rollback::{self, refuse, LEDGERS};

/// The private record of the frozen branch, in the instance folder.
pub const BRANCH_FILE: &str = "rollback-branch.json";
const SCHEMA: &str = "moss_rollback";
/// Most record IDs kept per table and kind. Counts stay exact past this.
const ID_CAP: usize = 20_000;

fn session(client: &mut postgres::Client) -> Result<(), String> {
    client
        .batch_execute(
            "SET TIME ZONE 'UTC'; SET datestyle = 'ISO, YMD'; SET extra_float_digits = 3",
        )
        .map_err(|_| "session".into())
}

/// One row per record: its ID (primary key, or the row hash when there is none) and row hash.
fn row_view(client: &mut postgres::Client, key: &str) -> Result<String, String> {
    let (schema, name) = key.split_once('.').ok_or("table name")?;
    let qualified = format!(
        "{}.{}",
        crate::quote_ident(schema),
        crate::quote_ident(name)
    );
    let columns: Vec<String> = client
        .query(
            "SELECT a.attname::text FROM pg_index i \
             JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = ANY(i.indkey) \
             WHERE i.indrelid = $1::text::regclass AND i.indisprimary \
             ORDER BY array_position(i.indkey::int2[], a.attnum)",
            &[&qualified],
        )
        .map_err(|_| "key columns")?
        .iter()
        .map(|r| format!("t.{}::text", crate::quote_ident(&r.get::<_, String>(0))))
        .collect();
    let id = if columns.is_empty() {
        "'row:' || left(h.hash, 12)".to_owned()
    } else {
        format!("concat_ws('/', {})", columns.join(", "))
    };
    Ok(format!(
        "SELECT {id} AS record_id, h.hash AS row_sha256 FROM {qualified} t \
         CROSS JOIN LATERAL (SELECT encode(sha256(convert_to(to_jsonb(t)::text, 'UTF8')), 'hex') AS hash) h"
    ))
}

fn tracked(client: &mut postgres::Client) -> Result<Vec<String>, String> {
    let all = rollback::all_tables(client)?;
    Ok(all
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k.clone())
        .filter(|k| !LEDGERS.contains(&k.as_str()))
        .collect())
}

/// Called by the import at the end of its checks: one hash per imported row.
pub(crate) fn record_baseline(client: &mut postgres::Client) -> Result<u64, String> {
    session(client)?;
    client
        .batch_execute(&format!(
            "CREATE SCHEMA {SCHEMA}; \
             CREATE TABLE {SCHEMA}.baseline_rows (tbl text NOT NULL, record_id text NOT NULL, row_sha256 text NOT NULL); \
             REVOKE ALL ON SCHEMA {SCHEMA} FROM PUBLIC;"
        ))
        .map_err(|_| "baseline table")?;
    let mut rows = 0;
    for key in tracked(client)? {
        let view = row_view(client, &key)?;
        rows += client
            .execute(
                &format!(
                    "INSERT INTO {SCHEMA}.baseline_rows SELECT $1, record_id, row_sha256 FROM ({view}) v"
                ),
                &[&key],
            )
            .map_err(|_| "baseline rows")?;
    }
    client
        .batch_execute(&format!(
            "CREATE INDEX ON {SCHEMA}.baseline_rows (tbl, record_id); \
             CREATE INDEX ON {SCHEMA}.baseline_rows (tbl, row_sha256);"
        ))
        .map_err(|_| "baseline index")?;
    Ok(rows)
}

fn has_baseline(client: &mut postgres::Client) -> Result<bool, String> {
    Ok(client
        .query_one(
            "SELECT to_regclass('moss_rollback.baseline_rows') IS NOT NULL",
            &[],
        )
        .map_err(|_| "baseline check")?
        .get(0))
}

/// Longest `table_prefix` of an installed module wins. Other `app` tables are core. A table in
/// another schema belongs to that schema.
fn module_of(key: &str, prefixes: &[(String, String)]) -> String {
    let Some((schema, table)) = key.split_once('.') else {
        return "core".into();
    };
    if schema != "app" {
        return schema.to_owned();
    }
    prefixes
        .iter()
        .filter(|(prefix, _)| !prefix.is_empty() && table.starts_with(prefix.as_str()))
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(_, module)| module.clone())
        .unwrap_or_else(|| "core".into())
}

fn ids(client: &mut postgres::Client, sql: &str, key: &str) -> Result<(Vec<String>, u64), String> {
    let rows = client
        .query(&format!("{sql} ORDER BY 1 LIMIT {}", ID_CAP + 1), &[&key])
        .map_err(|_| "record list")?;
    let mut list: Vec<String> = rows.iter().map(|r| r.get(0)).collect();
    if list.len() <= ID_CAP {
        let n = list.len() as u64;
        return Ok((list, n));
    }
    list.truncate(ID_CAP);
    let total: i64 = client
        .query_one(&format!("SELECT count(*) FROM ({sql}) c"), &[&key])
        .map_err(|_| "record count")?
        .get(0);
    Ok((list, total as u64))
}

/// Every record written since the import, grouped by module and table. Rows added, rows whose
/// hash changed, and rows removed. Reads only; IDs and counts leave this function, never content.
pub(crate) fn list_written(client: &mut postgres::Client) -> Result<Value, String> {
    session(client)?;
    if !has_baseline(client)? {
        return Err(refuse(
            "rollback_no_record_baseline",
            "This import kept no record of its rows, so writes cannot be listed.",
        ));
    }
    let prefixes: Vec<(String, String)> = if client
        .query_one("SELECT to_regclass('app.module_installs') IS NOT NULL", &[])
        .map_err(|_| "module list")?
        .get::<_, bool>(0)
    {
        client
            .query(
                "SELECT table_prefix, module_id FROM app.module_installs",
                &[],
            )
            .map_err(|_| "module list")?
            .iter()
            .map(|r| (r.get(0), r.get(1)))
            .collect()
    } else {
        Vec::new()
    };
    let now: BTreeSet<String> = tracked(client)?.into_iter().collect();
    let was: BTreeSet<String> = client
        .query(
            &format!("SELECT DISTINCT tbl FROM {SCHEMA}.baseline_rows"),
            &[],
        )
        .map_err(|_| "baseline tables")?
        .iter()
        .map(|r| r.get(0))
        .collect();
    let mut modules: BTreeMap<String, (u64, u64, u64, serde_json::Map<String, Value>)> =
        BTreeMap::new();
    for key in now.union(&was) {
        let missing = !now.contains(key);
        let view = if missing {
            "SELECT NULL::text AS record_id, NULL::text AS row_sha256 WHERE false".to_owned()
        } else {
            row_view(client, key)?
        };
        let base = format!("FROM ({view}) c");
        let b = format!("FROM {SCHEMA}.baseline_rows b WHERE b.tbl = $1");
        let (added, n_added) = ids(
            client,
            &format!(
                "SELECT c.record_id {base} WHERE NOT EXISTS (SELECT 1 {b} AND b.row_sha256 = c.row_sha256) \
                 AND NOT EXISTS (SELECT 1 {b} AND b.record_id = c.record_id)"
            ),
            key,
        )?;
        let (changed, n_changed) = ids(
            client,
            &format!(
                "SELECT c.record_id {base} WHERE NOT EXISTS (SELECT 1 {b} AND b.row_sha256 = c.row_sha256) \
                 AND EXISTS (SELECT 1 {b} AND b.record_id = c.record_id)"
            ),
            key,
        )?;
        let (removed, n_removed) = ids(
            client,
            &format!(
                "SELECT b.record_id {b} AND NOT EXISTS (SELECT 1 {base} WHERE c.record_id = b.record_id)"
            ),
            key,
        )?;
        if n_added + n_changed + n_removed == 0 {
            continue;
        }
        let entry = modules.entry(module_of(key, &prefixes)).or_default();
        entry.0 += n_added;
        entry.1 += n_changed;
        entry.2 += n_removed;
        entry.3.insert(
            key.clone(),
            json!({"added":added,"addedCount":n_added,"changed":changed,"changedCount":n_changed,
                   "removed":removed,"removedCount":n_removed,
                   "truncated": n_added.max(n_changed).max(n_removed) > ID_CAP as u64,
                   "tableDropped": missing}),
        );
    }
    let total = modules
        .values()
        .fold([0u64; 3], |a, m| [a[0] + m.0, a[1] + m.1, a[2] + m.2]);
    Ok(json!({
        "total": {"added": total[0], "changed": total[1], "removed": total[2]},
        "modules": modules.into_iter().map(|(name, m)| json!({
            "module": name, "added": m.0, "changed": m.1, "removed": m.2, "tables": m.3,
        })).collect::<Vec<_>>(),
    }))
}

/// The list without any record IDs, safe to print.
pub fn summary(list: &Value) -> Value {
    json!({
        "total": list["total"],
        "modules": list["modules"].as_array().into_iter().flatten().map(|m| json!({
            "module": m["module"], "added": m["added"], "changed": m["changed"], "removed": m["removed"],
        })).collect::<Vec<_>>(),
    })
}

/// Tables whose digest moved from the import baseline must be exactly the tables the list names.
fn cross_check(
    client: &mut postgres::Client,
    baseline: &Value,
    list: &Value,
) -> Result<(), String> {
    // A table Rust dropped has no digest and counts as moved.
    let present: BTreeSet<String> = tracked(client)?.into_iter().collect();
    let existing: serde_json::Map<String, Value> = baseline
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| present.contains(k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let digests = rollback::table_digests(client, &Value::Object(existing))?;
    let moved: BTreeSet<String> = baseline
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| {
            let empty_and_gone = !present.contains(k.as_str()) && v["rows"] == 0;
            !LEDGERS.contains(&k.as_str()) && !empty_and_gone && digests.get(k.as_str()) != Some(*v)
        })
        .map(|(k, _)| k.clone())
        .collect();
    let listed: BTreeSet<String> = list["modules"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|m| {
            m["tables"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, _)| k.clone())
        })
        .filter(|k| baseline.get(k.as_str()).is_some())
        .collect();
    // Tables Rust created have no import digest, so each one's row count must equal what the
    // list says was added.
    let mut counted = true;
    for key in tracked(client)? {
        if baseline.get(key.as_str()).is_some() || LEDGERS.contains(&key.as_str()) {
            continue;
        }
        let (schema, name) = key.split_once('.').ok_or("table name")?;
        let rows: i64 = client
            .query_one(
                &format!(
                    "SELECT count(*) FROM {}.{}",
                    crate::quote_ident(schema),
                    crate::quote_ident(name)
                ),
                &[],
            )
            .map_err(|_| "row count")?
            .get(0);
        let listed_rows: u64 = list["modules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["tables"].get(key.as_str()))
            .map(|t| t["addedCount"].as_u64().unwrap_or(0))
            .sum();
        counted &= rows as u64 == listed_rows;
    }
    if moved != listed || !counted {
        return Err(refuse(
            "rollback_list_mismatch",
            "The record list and the table check disagree, so the list cannot be trusted.",
        ));
    }
    Ok(())
}

/// Starts the Rust database alone and runs `work` on it, then stops it.
fn with_database<T>(
    instance: &Path,
    install: &Path,
    work: impl FnOnce(&mut postgres::Client, &Bundle) -> Result<T, String>,
) -> Result<T, String> {
    let bundle = Bundle::new(&install.join("postgres"))?;
    let layout =
        Layout::open(&instance.join("database")).map_err(|_| "Cannot open the database folder")?;
    let _lock = cluster::lock(&layout)?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    let mut running = cluster::start(&layout, &bundle, &listen, Duration::from_secs(60))?;
    let done = (|| {
        let state = cluster::read_state(&layout)?;
        let endpoint =
            cluster::Endpoint::from_json(&state["endpoint"], &layout.run).ok_or("endpoint")?;
        let password = secrets::existing(&layout, SUPERUSER).map_err(|_| "credential")?;
        let mut client = endpoint
            .connect(SUPERUSER, &password, APP_DATABASE)
            .map_err(|_| "connection")?;
        work(&mut client, &bundle)
    })();
    let stopped = cluster::stop(&layout, &mut running, Duration::from_secs(30));
    let value = done?;
    stopped?;
    Ok(value)
}

/// The recorded branch, when this instance was frozen after writes.
pub fn record(instance: &Path) -> Option<Value> {
    let value = rollback::read_json(&instance.join(BRANCH_FILE)).ok()?;
    (value["kind"] == "moss-rollback-branch").then_some(value)
}

/// Freezes the Rust instance after writes. Refuses, leaving Rust stopped and unfrozen, when it has
/// no writes, no row record, or a list the backup does not reproduce.
pub fn freeze(instance: &Path, install: &Path) -> Result<Value, String> {
    let state = crate::import::reconciliation(instance).map_err(|e| e.to_string())?;
    if let Some(existing) = record(instance) {
        if instance.join(update_fence::RETIRED).exists() {
            return Ok(
                json!({"frozen":true,"alreadyFrozen":true,"backup":existing["backup"],
                "list":summary(&existing["list"])}),
            );
        }
    } else if instance.join(update_fence::RETIRED).exists() {
        return Err(refuse(
            "rollback_not_after_writes",
            "This instance was retired before any write. Release it with release-fence.",
        ));
    }
    if state["state"] != "active" {
        return Err(refuse(
            "rollback_not_active",
            "Only an activated import can be rolled back.",
        ));
    }
    let baseline = state["reconciliation"]["verified"]["importedTables"].clone();
    if !baseline.is_object() {
        return Err(refuse(
            "rollback_no_baseline",
            "The import left no verified data record, so writes cannot be ruled out.",
        ));
    }
    let _locks = rollback::stop_and_lock(instance, install)?;
    let (list, backup) = with_database(instance, install, |client, bundle| {
        // An earlier attempt that stopped after the read-only setting would make this backup
        // unrestorable, so the setting is cleared before the backup and set again after it.
        client
            .batch_execute(&format!(
                "SET default_transaction_read_only = off; \
                 ALTER DATABASE {} RESET default_transaction_read_only",
                crate::quote_ident(APP_DATABASE)
            ))
            .map_err(|_| "clear the read-only setting")?;
        let list = list_written(client)?;
        if list["total"]["added"] == 0
            && list["total"]["changed"] == 0
            && list["total"]["removed"] == 0
        {
            return Err(refuse(
                "rollback_no_writes",
                "Rust has no writes since the import. Use retire-instance instead.",
            ));
        }
        cross_check(client, &baseline, &list)?;
        let done = crate::capture::backup(instance, bundle, None)?;
        // The pinned copy must restore on its own and show the same list.
        let mut restored = None;
        crate::drill::verify_inspecting(
            instance,
            bundle,
            &done.id,
            &crate::drill::default_scratch(),
            None,
            &mut |copy| {
                restored = Some(list_written(copy)?);
                Ok(())
            },
        )?;
        if restored.as_ref() != Some(&list) {
            return Err(refuse(
                "rollback_branch_differs",
                "The restored backup does not show the same records as the live data.",
            ));
        }
        crate::ledger::set_pinned(instance, &done.id, true)?;
        // New sessions start read-only. This is a second guard. The service removal, the held
        // locks and the retired marker are what keep Rust from starting. This session turns
        // its own setting off before the ALTER.
        client
            .batch_execute(&format!(
                "SET default_transaction_read_only = off; \
                 ALTER DATABASE {} SET default_transaction_read_only = on",
                crate::quote_ident(APP_DATABASE)
            ))
            .map_err(|_| "freeze the database")?;
        Ok((list, done))
    })?;
    let at = crate::now_seconds();
    let branch = json!({"kind":"moss-rollback-branch","version":1,"frozenAt":at,
        "watermark":{"tablesAtImport":baseline.as_object().map(|o| o.len()).unwrap_or(0)},
        "backup":{"id":backup.id,"sha256":backup.sha256,"size":backup.size,"pinned":true,"restoreShowsList":true},
        "sideEffectReceipts":"held in the pinned backup's database",
        "list":list});
    rollback::write_json(&instance.join(BRANCH_FILE), &branch)?;
    let marker = json!({"kind":"moss-instance-retired","version":1,"service":rollback::service_name(instance)?,
        "writes":true,"branchBackup":branch["backup"]["id"],"retiredAt":at});
    rollback::write_json(&instance.join(update_fence::RETIRED), &marker)?;
    Ok(json!({"frozen":true,"backup":branch["backup"],"list":summary(&branch["list"])}))
}

/// Restores the pinned branch on its own and checks it shows exactly the recorded list.
pub fn verify_branch(instance: &Path, install: &Path) -> Result<Value, String> {
    let branch = record(instance).ok_or_else(|| {
        refuse(
            "branch_missing",
            "This instance has no after-writes rollback record.",
        )
    })?;
    let id = branch["backup"]["id"]
        .as_str()
        .ok_or("branch record")?
        .to_owned();
    let bundle = Bundle::new(&install.join("postgres"))?;
    let mut shown = None;
    crate::drill::verify_inspecting(
        instance,
        &bundle,
        &id,
        &crate::drill::default_scratch(),
        None,
        &mut |copy| {
            shown = Some(list_written(copy)?);
            Ok(())
        },
    )?;
    if shown.as_ref() != Some(&branch["list"]) {
        return Err(refuse(
            "branch_list_differs",
            "The restored branch does not show the recorded records.",
        ));
    }
    Ok(json!({"verified":true,"backup":id,"list":summary(&branch["list"])}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_prefix_names_the_module() {
        let prefixes = vec![
            ("notes_".to_owned(), "notes".to_owned()),
            ("notes_archive_".to_owned(), "archive".to_owned()),
        ];
        assert_eq!(module_of("app.notes_item", &prefixes), "notes");
        assert_eq!(module_of("app.notes_archive_item", &prefixes), "archive");
        assert_eq!(module_of("app.users", &prefixes), "core");
        assert_eq!(module_of("rw_goals.items", &prefixes), "rw_goals");
    }

    #[test]
    fn summary_drops_record_ids() {
        let list = json!({"total":{"added":1,"changed":0,"removed":0},
            "modules":[{"module":"m","added":1,"changed":0,"removed":0,
                "tables":{"m.t":{"added":["secret-id"]}}}]});
        assert!(!summary(&list).to_string().contains("secret-id"));
    }
}
