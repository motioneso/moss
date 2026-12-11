//! Host-generated policies. Guests declare the sharing model, never SQL policy bodies.
use crate::{
    database::runtime_role,
    manifest::{Manifest, TableAccess},
};
use anyhow::Result;
pub async fn emit(
    tx: &tokio_postgres::Transaction<'_>,
    manifest: &Manifest,
    table: &str,
) -> Result<()> {
    let role = runtime_role(&manifest.id);
    let owner = "owner_user_id=app.current_actor_user_id()";
    let (view, manage) = match manifest.database.access.get(table) {
        Some(TableAccess::OwnerOrShare {
            resource_type,
            share_key,
        }) => (
            format!("({owner} OR app.has_share('{resource_type}',{share_key},'view'))"),
            format!("({owner} OR app.has_share('{resource_type}',{share_key},'manage'))"),
        ),
        Some(TableAccess::HouseholdRead) => (
            "app.current_actor_user_id() IS NOT NULL".into(),
            owner.into(),
        ),
        _ => (owner.into(), owner.into()),
    };
    tx.batch_execute(&format!("ALTER TABLE {table} ENABLE ROW LEVEL SECURITY; ALTER TABLE {table} FORCE ROW LEVEL SECURITY; DROP POLICY IF EXISTS moss_module_actor ON {table}; GRANT SELECT,INSERT,UPDATE,DELETE ON {table} TO {role}; GRANT EXECUTE ON FUNCTION app.has_share(text,uuid,text) TO {role}")).await?;
    for (name, command, using, check) in [
        ("select", "SELECT", Some(view.as_str()), None),
        ("insert", "INSERT", None, Some(owner)),
        (
            "update",
            "UPDATE",
            Some(manage.as_str()),
            Some(manage.as_str()),
        ),
        ("delete", "DELETE", Some(owner), None),
    ] {
        let using = using.map(|s| format!("USING ({s})")).unwrap_or_default();
        let check = check
            .map(|s| format!("WITH CHECK ({s})"))
            .unwrap_or_default();
        tx.batch_execute(&format!("DROP POLICY IF EXISTS moss_module_{name} ON {table}; CREATE POLICY moss_module_{name} ON {table} FOR {command} TO {role} {using} {check}")).await?;
    }
    Ok(())
}

/// Lets the owner delete rows of a legacy table. A share never grants delete.
pub async fn emit_owner_delete(tx: &tokio_postgres::Transaction<'_>, table: &str) -> Result<()> {
    tx.batch_execute(&format!(
        "SET LOCAL ROLE jarvis_migration_owner; \
         GRANT DELETE ON {table} TO jarvis_app_runtime, jarvis_worker_runtime; \
         DROP POLICY IF EXISTS moss_module_delete ON {table}; \
         CREATE POLICY moss_module_delete ON {table} FOR DELETE TO jarvis_app_runtime, jarvis_worker_runtime \
           USING (app.current_actor_user_id() IS NOT NULL AND owner_user_id = app.current_actor_user_id()); \
         RESET ROLE"
    ))
    .await?;
    Ok(())
}

/// Reconcile legacy grants and policy roles without changing existing predicates.
/// A fresh legacy installation receives the same parent-runtime grants and owner rules.
pub async fn emit_legacy_owner_only(
    tx: &tokio_postgres::Transaction<'_>,
    table: &str,
    table_owner: &str,
    old_runtime: &str,
) -> Result<()> {
    let (schema, name) = table.split_once('.').unwrap_or(("public", table));
    let has_rules: bool = tx
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_policies WHERE schemaname=$1 AND tablename=$2)",
            &[&schema, &name],
        )
        .await?
        .get(0);
    let has_owner: bool = tx
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM information_schema.columns WHERE table_schema=$1 AND table_name=$2 AND column_name='owner_user_id')",
            &[&schema, &name],
        )
        .await?
        .get(0);
    let roles = "jarvis_app_runtime, jarvis_worker_runtime";
    tx.batch_execute(&format!(
        "SET LOCAL ROLE {table_owner}; \
         ALTER TABLE {table} ENABLE ROW LEVEL SECURITY; ALTER TABLE {table} FORCE ROW LEVEL SECURITY; \
         GRANT SELECT,INSERT,UPDATE,DELETE ON {table} TO {roles}; RESET ROLE"
    )).await?;
    if has_rules {
        // The old broker used INHERIT FALSE membership, so its policy roles do not
        // apply to the parent runtime. Retain every policy body, command and mode;
        // extend only targets that name this frozen module's old runtime role.
        for policy in tx.query(
            "SELECT policyname,roles::text[] FROM pg_policies WHERE schemaname=$1 AND tablename=$2 AND $3=ANY(roles)",
            &[&schema,&name,&old_runtime],
        ).await? {
            let name: String = policy.get(0);
            let mut targets: Vec<String> = policy.get(1);
            if targets.iter().any(|target|target=="public") { continue; }
            for role in ["jarvis_app_runtime", "jarvis_worker_runtime"] {
                if !targets.iter().any(|target|target==role) { targets.push(role.into()); }
            }
            let quote = |s: &str| format!("\"{}\"",s.replace('"',"\"\""));
            let targets=targets.iter().map(|s|quote(s)).collect::<Vec<_>>().join(",");
            tx.batch_execute(&format!("SET LOCAL ROLE {table_owner}; ALTER POLICY {} ON {table} TO {targets}; RESET ROLE",quote(&name))).await?;
        }
        return Ok(());
    }
    anyhow::ensure!(
        has_owner,
        "Legacy table {table} has no owner_user_id column, so it cannot be made owner-only"
    );
    let owner = "owner_user_id=app.current_actor_user_id()";
    let mut sql = format!("SET LOCAL ROLE {table_owner}; ");
    for (policy, command, using, check) in [
        ("select", "SELECT", Some(owner), None),
        ("insert", "INSERT", None, Some(owner)),
        ("update", "UPDATE", Some(owner), Some(owner)),
        ("delete", "DELETE", Some(owner), None),
    ] {
        let using = using.map(|c| format!("USING ({c})")).unwrap_or_default();
        let check = check
            .map(|c| format!("WITH CHECK ({c})"))
            .unwrap_or_default();
        sql += &format!("CREATE POLICY moss_legacy_{policy} ON {table} FOR {command} TO {roles} {using} {check}; ");
    }
    sql += "RESET ROLE";
    tx.batch_execute(&sql).await?;
    Ok(())
}
