//! Synthetic copy of the old app's Finance table ownership and shape.
mod permissions;
use moss_module_host::{
    archive::Package, manifest::Ledger, migrations::PostgresLifecycle, store::Lifecycle,
};
use safety_core::{
    db::{Database, RuntimeRole},
    secret::Secret,
};
use tokio_postgres::NoTls;

#[test]
#[ignore = "Only through verify-gate and tools/gate.sh; run serially"]
fn old_install_owner_survives_adoption_and_failed_migration() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let url = std::env::var("JS43_BOOTSTRAP_URL").unwrap();
    let actor = uuid::Uuid::new_v4();
    let db = rt.block_on(async {
        let (db, connection) = tokio_postgres::connect(&url, NoTls).await.unwrap();
        tokio::spawn(async move { let _ = connection.await; });
        db.execute("INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,'moved-finance@example.test','Synthetic owner',true)", &[&actor]).await.unwrap();
        db.batch_execute("CREATE ROLE jarvis_mod_finance_install NOLOGIN NOSUPERUSER NOBYPASSRLS; GRANT USAGE,CREATE ON SCHEMA app TO jarvis_mod_finance_install; GRANT REFERENCES(id) ON app.users TO jarvis_mod_finance_install; SET ROLE jarvis_mod_finance_install").await.unwrap();
        // Exactly the columns/types in the copied table, from the three frozen files.
        for sql in [
            include_str!("../../../../external-modules/finance/sql/0001_create_finance_items.sql"),
            include_str!("../../../../external-modules/finance/sql/0009_add_finance_items_last_error_detail.sql"),
            include_str!("../../../../external-modules/finance/sql/0015_add_finance_items_institution_name.sql"),
        ] { db.batch_execute(sql).await.unwrap(); }
        db.batch_execute("RESET ROLE").await.unwrap();
        db.execute("INSERT INTO app.finance_items(owner_user_id,item_id,connected_at,status) VALUES($1,'synthetic-item','2030-01-01','connected')", &[&actor]).await.unwrap();
        db.batch_execute("ALTER TABLE app.finance_items ENABLE ROW LEVEL SECURITY; ALTER TABLE app.finance_items FORCE ROW LEVEL SECURITY; GRANT SELECT ON app.finance_items TO jarvis_app_runtime; CREATE POLICY moved_owner ON app.finance_items FOR SELECT TO jarvis_app_runtime USING (owner_user_id=app.current_actor_user_id())").await.unwrap();
        db
    });
    let app = rt
        .block_on(Database::connect(
            &std::env::var("JS43_APP_URL").unwrap(),
            4,
            RuntimeRole::App,
        ))
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let lifecycle = PostgresLifecycle::new(Secret::new(url), app, data.path()).unwrap();
    let mut manifest = super::common::manifest("1.0.0");
    manifest.id = "finance".into();
    manifest.database.ledger = Ledger::ModuleLegacy;
    manifest.database.owned_tables = vec!["app.finance_items".into()];
    let mut package = Package {
        files: super::common::files(&manifest),
        manifest,
        digest: String::new(),
    };
    let snapshot = lifecycle.snapshot("finance").unwrap();
    let metadata: serde_json::Value = serde_json::from_slice(
        &std::fs::read(data.path().join(format!(
            "modules/snapshots/finance/{snapshot}/database.json"
        )))
        .unwrap(),
    )
    .unwrap();
    let schema = metadata["schema"].as_str().unwrap();
    let shadow_indexes: i64 = rt.block_on(async {
        db.query_one(
            "SELECT count(*) FROM pg_indexes WHERE schemaname=$1",
            &[&schema],
        )
        .await
        .unwrap()
        .get(0)
    });
    let adoption = lifecycle.migrate(&package, None);
    // An older installation may still need a frozen ALTER TABLE migration. Its
    // original install role owns the table, not the shared migration owner.
    rt.block_on(async {
        db.batch_execute("ALTER TABLE app.finance_items DROP COLUMN institution_name")
            .await
            .unwrap();
    });
    package
        .manifest
        .database
        .owned_tables
        .push("app.finance_accounts".into());
    for (path, sql) in [
        ("sql/0002_create_finance_accounts.sql", include_bytes!("../../../../external-modules/finance/sql/0002_create_finance_accounts.sql").as_slice()),
        ("sql/0015_add_finance_items_institution_name.sql", include_bytes!("../../../../external-modules/finance/sql/0015_add_finance_items_institution_name.sql").as_slice()),
    ] {
        package.manifest.database.migrations.push(path.into());
        package.files.insert(path.into(), sql.to_vec());
    }
    let pending = lifecycle.migrate(&package, None);
    // An un-applied migration fails after making a transactional schema change.
    let mut broken = package;
    broken
        .manifest
        .database
        .owned_tables
        .push("app.finance_failure".into());
    broken
        .manifest
        .database
        .migrations
        .extend(["sql/9000_failure.sql".into(), "sql/9001_failure.sql".into()]);
    broken.files.insert("sql/9000_failure.sql".into(), b"CREATE TABLE app.finance_failure(id integer PRIMARY KEY, owner_user_id uuid REFERENCES app.users(id))".to_vec());
    broken.files.insert(
        "sql/9001_failure.sql".into(),
        b"CREATE INDEX finance_failure_bad ON app.finance_failure (missing_column)".to_vec(),
    );
    let failed = lifecycle.migrate(&broken, None).unwrap_err();
    assert_eq!(
        failed
            .downcast_ref::<tokio_postgres::Error>()
            .and_then(|e| e.code())
            .map(|c| c.code()),
        Some("42703")
    );
    let restored = lifecycle.restore("finance", &snapshot);
    println!("Synthetic old-app adoption: {adoption:?}; recovery: {restored:?}");
    let state = rt.block_on(async {
        let row = db.query_one("SELECT pg_get_userbyid(relowner),relrowsecurity,relforcerowsecurity FROM pg_class WHERE oid='app.finance_items'::regclass", &[]).await.unwrap();
        let owner: String = row.get(0);
        let count: i64 = db.query_one("SELECT count(*) FROM app.finance_items WHERE owner_user_id=$1 AND item_id='synthetic-item'", &[&actor]).await.unwrap().get(0);
        let indexes: i64 = db.query_one("SELECT count(*) FROM pg_indexes WHERE schemaname='app' AND tablename='finance_items'", &[]).await.unwrap().get(0);
        let policies: i64 = db.query_one("SELECT count(*) FROM pg_policies WHERE schemaname='app' AND tablename='finance_items' AND policyname='moved_owner'", &[]).await.unwrap().get(0);
        let absent: bool = db.query_one("SELECT to_regclass('app.finance_failure') IS NULL AND to_regclass('app.finance_accounts') IS NULL", &[]).await.unwrap().get(0);
        (owner, row.get::<_,bool>(1), row.get::<_,bool>(2), count, indexes, policies, absent)
    });
    lifecycle.discard_snapshot("finance", &snapshot).unwrap();
    rt.block_on(async { db.batch_execute("DROP TABLE app.finance_items; DELETE FROM moss_modules.owned_tables WHERE module_id='finance'; DROP OWNED BY jarvis_mod_finance_install; DROP ROLE jarvis_mod_finance_install").await.unwrap(); });
    assert!(adoption.is_ok(), "old-app adoption failed: {adoption:?}");
    assert!(
        pending.is_ok(),
        "pending old-app migration failed: {pending:?}"
    );
    assert!(restored.is_ok(), "old-app recovery failed: {restored:?}");
    assert_eq!(
        shadow_indexes, 0,
        "recovery copies must not rebuild live indexes"
    );
    assert_eq!(
        state,
        (
            "jarvis_mod_finance_install".into(),
            true,
            true,
            1,
            1,
            1,
            true
        )
    );
    println!("PASS moved Finance: adoption, SQL 42703 recovery, original owner/row/RLS/policy/index restored; snapshot indexes=0");
}
