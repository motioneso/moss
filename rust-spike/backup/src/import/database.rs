//! The isolated destination cluster is stopped before publication and on error unwinding. Roles are rebuilt as
//! NOLOGIN without source OS privilege flags; source role SQL is retained as encrypted history.
use std::collections::BTreeMap;
use std::io::{self};
use std::path::Path;
use std::time::Duration;

use bundled_db::cluster::{self, Listen, Running};
use bundled_db::dump::{self, Target};
use bundled_db::layout::Layout;
use bundled_db::{secrets, APP_DATABASE, SUPERUSER};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::archive::{metadata, Opened, Scan};
use super::credentials::Audit;
use super::{Error, Plan};
use crate::archive::{self, ArchiveReader};
use crate::quote_ident;

pub(super) struct Cluster {
    pub layout: Layout,
    pub running: Option<Running>,
    _lock: cluster::InstallLock,
}
impl Drop for Cluster {
    fn drop(&mut self) {
        if let Some(mut running) = self.running.take() {
            let _ = cluster::stop(&self.layout, &mut running, Duration::from_secs(30));
        }
    }
}

// pg_dumpall emits one CREATE ROLE per role, with quoted SQL identifiers where needed.
// Do not execute ALTER ROLE (password verifiers, superuser, login, search paths) or psql commands.
fn role_name(line: &str) -> Result<String, Error> {
    let text = line
        .strip_prefix("CREATE ROLE ")
        .ok_or(Error::Database("role inventory"))?;
    let text = text
        .strip_suffix(';')
        .ok_or(Error::Database("role inventory"))?;
    if let Some(quoted) = text.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let name = quoted.replace("\"\"", "\"");
        if format!("\"{}\"", name.replace('"', "\"\"")) != text {
            return Err(Error::Database("role inventory"));
        }
        Ok(name)
    } else if text
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"_$".contains(&c))
        && !text.is_empty()
    {
        Ok(text.to_owned())
    } else {
        Err(Error::Database("role inventory"))
    }
}

// pg_dumpall records GRANTED BY, but the source grantor is deliberately no longer a
// superuser here. Preserve membership options while issuing the grant as the native admin.
// Find the clause outside quoted identifiers: a legal role name may contain these words.
fn native_membership(line: &str) -> Result<String, Error> {
    let bytes = line.as_bytes();
    let mut quoted = false;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'"' {
            if quoted && bytes.get(index + 1) == Some(&b'"') {
                index += 2;
                continue;
            }
            quoted = !quoted;
        } else if !quoted && bytes[index..].starts_with(b" GRANTED BY ") {
            let grantor = &line[index + " GRANTED BY ".len()..];
            role_name(&format!("CREATE ROLE {grantor}"))?;
            return Ok(format!(
                "{} GRANTED BY {};",
                &line[..index],
                quote_ident(SUPERUSER)
            ));
        }
        index += 1;
    }
    Ok(line.to_owned())
}

fn roles(client: &mut postgres::Client, text: &[u8]) -> Result<(), Error> {
    let sql = std::str::from_utf8(text).map_err(|_| Error::Database("role restore"))?;
    let mut count = 0;
    for line in sql.lines().filter(|line| line.starts_with("CREATE ROLE ")) {
        let name = role_name(line)?;
        if name == SUPERUSER || name.starts_with("pg_") {
            return Err(Error::Database("role restore"));
        }
        client
            .batch_execute(&format!(
                "CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOREPLICATION",
                quote_ident(&name)
            ))
            .map_err(|_| Error::Database("role restore"))?;
        count += 1;
    }
    if count == 0 {
        return Err(Error::Database("role restore"));
    }
    // Preserve source membership statements. As with pg_restore, importing a database dump
    // executes operator-authorized source SQL inside this isolated, unpublished cluster.
    for line in sql.lines().filter(|line| line.starts_with("GRANT ")) {
        client
            .batch_execute(&native_membership(line)?)
            .map_err(|_| Error::Database("membership restore"))?;
    }
    Ok(())
}

fn rows_query(schema: &str, table: &str) -> String {
    format!(
        "SELECT to_jsonb(t)::text FROM {}.{} t ORDER BY to_jsonb(t)::text COLLATE \"C\"",
        quote_ident(schema),
        quote_ident(table)
    )
}

/// Per-table canonical row hashes cover every source table and every account. No row values
/// or credentials leave the private reconciliation path.
fn reconcile(
    client: &mut postgres::Client,
    manifest: &Value,
    audit: &mut Audit,
) -> Result<Value, Error> {
    client
        .batch_execute(
            "SET TIME ZONE 'UTC'; SET datestyle = 'ISO, YMD'; SET extra_float_digits = 3",
        )
        .map_err(|_| Error::Database("row inventory"))?;
    let mut tables = serde_json::Map::new();
    for table in manifest["catalog"]["tables"]
        .as_array()
        .ok_or(Error::Damaged)?
    {
        let schema = table["schema"].as_str().ok_or(Error::Damaged)?;
        let name = table["table"].as_str().ok_or(Error::Damaged)?;
        let mut hash = Sha256::new();
        let mut count = 0u64;
        let rows = client
            .query_raw(&rows_query(schema, name), std::iter::empty::<&str>())
            .map_err(|_| Error::Database("row inventory"))?;
        use postgres::fallible_iterator::FallibleIterator;
        let mut rows = rows;
        while let Some(row) = rows.next().map_err(|_| Error::Database("row inventory"))? {
            let text: String = row
                .try_get(0)
                .map_err(|_| Error::Database("row inventory"))?;
            if text.len() as u64 > super::archive::METADATA_LIMIT {
                return Err(Error::Database("row inventory"));
            }
            hash.update(text.as_bytes());
            hash.update(b"\n");
            let value =
                serde_json::from_str(&text).map_err(|_| Error::Database("row inventory"))?;
            audit.collect(&value)?;
            count += 1;
        }
        tables.insert(
            format!("{schema}.{name}"),
            json!({"rows":count,"sha256":hex::encode(hash.finalize())}),
        );
    }
    if Value::Object(tables.clone()) != manifest["catalog"]["rowDigests"] {
        return Err(Error::Reconciliation);
    }
    let accounts: i64 = client
        .query_one("SELECT count(*) FROM app.users", &[])
        .map_err(|_| Error::Database("row inventory"))?
        .get(0);
    if json!(accounts) != manifest["accountsCount"] {
        return Err(Error::Reconciliation);
    }
    for (query, expected) in [
        ("SELECT coalesce(json_agg(t ORDER BY t.version),'[]')::text FROM app.schema_migrations t", &manifest["catalog"]["coreLedger"]),
        ("SELECT coalesce(json_agg(t ORDER BY t.module_id,t.version),'[]')::text FROM app.module_schema_migrations t", &manifest["catalog"]["moduleLedger"]),
        ("SELECT coalesce(json_agg(t ORDER BY t.module_id),'[]')::text FROM app.module_installs t", &manifest["modules"]),
    ] {
        let text: String = client.query_one(query, &[]).map_err(|_| Error::Database("row inventory"))?.get(0);
        if serde_json::from_str::<Value>(&text).map_err(|_| Error::Database("row inventory"))? != *expected { return Err(Error::Reconciliation); }
    }
    audit.finish()?;
    Ok(json!({"accounts":accounts,"tables":tables,"credentialsOpened":audit.count}))
}

pub(super) fn restore(
    opened: &mut Opened,
    scan: &Scan,
    plan: &Plan,
    stage: &Path,
    target: &super::StageTarget<'_>,
    payload: &mut Value,
) -> Result<Value, Error> {
    let destination = target.destination;
    let bundle = target.bundle;
    let repo = target.repo;
    let layout = Layout::create(&stage.join("database")).map_err(|_| Error::Database("layout"))?;
    let lock = cluster::lock(&layout).map_err(|_| Error::Database("cluster lock"))?;
    cluster::initialize(&layout, bundle).map_err(|_| Error::Database("initialize cluster"))?;
    let listen = if cfg!(unix) {
        Listen::SocketOnly
    } else {
        Listen::Loopback(None)
    };
    let running = cluster::start(&layout, bundle, &listen, Duration::from_secs(60))
        .map_err(|_| Error::Database("start cluster"))?;
    let mut cluster = Cluster {
        layout,
        running: Some(running),
        _lock: lock,
    };
    let endpoint = cluster.running.as_ref().unwrap().endpoint.clone();
    let password = secrets::existing(&cluster.layout, SUPERUSER)
        .map_err(|_| Error::Database("bootstrap credential"))?;
    let mut reader = ArchiveReader::new(&mut opened.input, &opened.header, &opened.key);
    if reader.next_entry().map_err(|_| Error::Damaged)?.0 != archive::ENTRY_ROLES {
        return Err(Error::Damaged);
    }
    let role_sql = metadata(reader.content())?;
    let mut admin = endpoint
        .connect(SUPERUSER, &password, "postgres")
        .map_err(|_| Error::Database("maintenance connection"))?;
    roles(&mut admin, &role_sql)?;
    let owner = scan.manifest["catalog"]["databaseOwner"]
        .as_str()
        .ok_or(Error::Damaged)?;
    // Docker's libc locale names are not portable to Windows. Use the bundled cluster's
    // native ICU template, preserving logical owners and ACLs rather than CREATE DATABASE SQL.
    admin
        .batch_execute(&format!(
            "CREATE DATABASE {} WITH TEMPLATE template0 OWNER {}",
            quote_ident(APP_DATABASE),
            quote_ident(owner)
        ))
        .map_err(|_| Error::Database("create database"))?;
    admin
        .batch_execute(&format!(
            "REVOKE ALL PRIVILEGES ON DATABASE {} FROM PUBLIC, {}",
            quote_ident(APP_DATABASE),
            quote_ident(owner)
        ))
        .map_err(|_| Error::Database("create database"))?;
    for acl in scan.manifest["catalog"]["databaseAcl"]
        .as_array()
        .ok_or(Error::Damaged)?
    {
        let privilege = acl["privilege"]
            .as_str()
            .filter(|v| ["CONNECT", "CREATE", "TEMPORARY"].contains(v))
            .ok_or(Error::Damaged)?;
        let role = acl["role"].as_str().ok_or(Error::Damaged)?;
        let grantee = if acl["public"].as_bool().ok_or(Error::Damaged)? {
            "PUBLIC".to_owned()
        } else {
            quote_ident(role)
        };
        let option = if acl["grantable"].as_bool().ok_or(Error::Damaged)? {
            " WITH GRANT OPTION"
        } else {
            ""
        };
        admin
            .batch_execute(&format!(
                "GRANT {privilege} ON DATABASE {} TO {grantee}{option}",
                quote_ident(APP_DATABASE)
            ))
            .map_err(|_| Error::Database("restore files"))?;
    }
    if reader.next_entry().map_err(|_| Error::Damaged)?.0 != archive::ENTRY_DUMP {
        return Err(Error::Damaged);
    }
    let target = Target {
        layout: &cluster.layout,
        bundle,
        endpoint: &endpoint,
        role: SUPERUSER,
        password: &password,
    };
    {
        let mut content = reader.content();
        dump::restore_into(&target, APP_DATABASE, &mut content)
            .map_err(|_| Error::Database("restore dump"))?;
        // Keep this entry's framing state if pg_restore stops before its terminator.
        // A fresh content reader would interpret the next entry header as a segment length.
        io::copy(&mut content, &mut io::sink()).map_err(|_| Error::Damaged)?;
    }
    let mut audit = Audit::new(&opened.credentials)?;
    let mut hashes = BTreeMap::new();
    let mut manifest = Value::Null;
    loop {
        let (kind, name) = reader.next_entry().map_err(|_| Error::Damaged)?;
        match kind {
            archive::ENTRY_FILE => {
                let relative = scan.mapped.get(&name).ok_or(Error::Damaged)?;
                let path = crate::safe_join(stage, relative).map_err(|_| Error::Placement)?;
                crate::create_private_dir(path.parent().ok_or(Error::Placement)?)
                    .map_err(|_| Error::Placement)?;
                let mut out = crate::create_private_file(&path).map_err(|_| Error::Placement)?;
                let (size, hash) = archive::copy_hashed(&mut reader.content(), &mut out)
                    .map_err(|_| Error::Damaged)?;
                out.sync_all()
                    .map_err(|_| Error::Database("restore files"))?;
                drop(out);
                audit_file(&path, size, &mut audit)?;
                if hashes
                    .insert(name, json!({"size":size,"sha256":hash}))
                    .is_some()
                {
                    return Err(Error::Damaged);
                }
            }
            archive::ENTRY_MANIFEST => {
                manifest = serde_json::from_slice(&metadata(reader.content())?)
                    .map_err(|_| Error::Damaged)?;
            }
            archive::ENTRY_END => break,
            _ => return Err(Error::Damaged),
        }
    }
    if manifest != scan.manifest {
        return Err(Error::Damaged);
    }
    for file in manifest["files"].as_array().ok_or(Error::Damaged)? {
        if hashes.get(file["path"].as_str().ok_or(Error::Damaged)?)
            != Some(&json!({"size":file["size"],"sha256":file["sha256"]}))
        {
            return Err(Error::Reconciliation);
        }
    }
    let mut client = endpoint
        .connect(SUPERUSER, &password, APP_DATABASE)
        .map_err(|_| Error::Database("restored connection"))?;
    let mut report = reconcile(&mut client, &manifest, &mut audit)?;
    // Validate historical migration hashes, then run the existing offline migration engine.
    // This never starts a source pg-boss consumer or enqueues anything in the Rust queue.
    bundled_db::migrate::run(repo, &cluster.layout, &endpoint)
        .map_err(|_| Error::Database("offline migrations"))?;
    let installation = manifest["sourceIdentity"]["project"]
        .as_str()
        .ok_or(Error::Damaged)?
        .to_owned();
    report["pendingWork"] =
        super::pending::map(&mut client, &format!("docker-project:{installation}"))?;
    report["pathMappings"] = plan.remap_paths(&mut client, &manifest, destination)?;
    if plan.shared_os_user {
        // Each imported account sees the notice when it first signs in.
        report["sharedInstallNotices"] = json!(client
            .execute(
                "INSERT INTO app.notifications(id, recipient_user_id, title, body, event_key)
                 SELECT gen_random_uuid(), id, 'Shared computer account', $1, 'moss.shared-install'
                   FROM app.users",
                &[&super::SHARED_NOTICE],
            )
            .map_err(|_| Error::Database("shared-account notice"))?);
    }
    // Old browser sessions crossed the home network over plain http. Both tables decide
    // sign-in (cookie sessions and the legacy bearer id), so both are emptied here, in the
    // staged database that activation later starts. No server runs on it before then.
    // Nothing else is revoked: API keys, connector credentials and device tokens stay.
    report["endedSessions"] = json!(end_carried_sessions(&mut client)?);
    // The import's own steps (path remapping, notices) are part of the data Rust starts from.
    // Rollback compares against this record, so only later writes count.
    let every_table = crate::rollback::all_tables(&mut client)
        .map_err(|_| Error::Database("imported data record"))?;
    report["importedTables"] = crate::rollback::table_digests(&mut client, &every_table)
        .map_err(|_| Error::Database("imported data record"))?;
    crate::branch::record_baseline(&mut client)
        .map_err(|_| Error::Database("imported row record"))?;
    for role in bundled_db::RUNTIME_ROLES.into_iter().chain([SUPERUSER]) {
        let secret = secrets::existing(&cluster.layout, role)
            .map_err(|_| Error::Database("native role credential"))?;
        payload["database_secrets"][role] = json!(secret.expose());
    }
    for (key, field) in [
        ("session-signing-secret", "auth_secret"),
        ("connector-key", "connector_key"),
        ("ai-key", "ai_key"),
    ] {
        payload["database_secrets"][key] = payload[field].clone();
    }
    super::super::restore::rebind_database(stage, destination, payload)
        .map_err(|_| Error::Database("database rebind"))?;
    drop(client);
    drop(admin);
    cluster::stop(
        &cluster.layout,
        cluster.running.as_mut().unwrap(),
        Duration::from_secs(30),
    )
    .map_err(|_| Error::Database("stop cluster"))?;
    cluster.running.take();
    report["databaseLocale"] = json!({"source":manifest["catalog"]["databaseLocale"], "destination":"bundled native ICU und template", "note":"database defaults use the native template; source object collations must restore successfully"});
    report["files"] = json!(hashes.len());
    report["fileHashes"] = json!(hashes);
    Ok(report)
}

/// Deletes every session carried from the old install and returns how many were removed.
pub(super) fn end_carried_sessions(client: &mut postgres::Client) -> Result<u64, Error> {
    let mut ended = 0;
    for table in ["better_auth_sessions", "auth_sessions"] {
        ended += client
            .execute(&format!("DELETE FROM app.{table}"), &[])
            .map_err(|_| Error::Database("end old sessions"))?;
    }
    Ok(ended)
}

/// Audits one carried file for credential envelopes. Small files are read whole. Larger JSON
/// files are read as a stream so the size never makes them look like credentials.
pub(super) fn audit_file(path: &Path, size: u64, audit: &mut Audit) -> Result<(), Error> {
    if size <= super::archive::METADATA_LIMIT {
        let bytes = std::fs::read(path).map_err(|_| Error::Database("restore files"))?;
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            audit.collect(&value)?;
        }
    } else if path.extension().is_some_and(|e| e == "json") {
        let file = std::fs::File::open(path).map_err(|_| Error::Database("restore files"))?;
        audit.collect_reader(file)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::native_membership;

    #[test]
    fn native_grantor_preserves_membership_options_and_quoted_names() {
        assert_eq!(native_membership("GRANT jarvis_auth_runtime TO jarvis_migration_owner WITH INHERIT FALSE GRANTED BY postgres;").unwrap(),
            "GRANT jarvis_auth_runtime TO jarvis_migration_owner WITH INHERIT FALSE GRANTED BY \"moss_admin\";");
        assert_eq!(native_membership("GRANT \"réader GRANTED BY old\" TO \"a\"\"b\" WITH ADMIN TRUE, INHERIT FALSE, SET TRUE GRANTED BY \"old GRANTED BY admin\";").unwrap(),
            "GRANT \"réader GRANTED BY old\" TO \"a\"\"b\" WITH ADMIN TRUE, INHERIT FALSE, SET TRUE GRANTED BY \"moss_admin\";");
        assert_eq!(
            native_membership("GRANT reader TO member;").unwrap(),
            "GRANT reader TO member;"
        );
    }
}
