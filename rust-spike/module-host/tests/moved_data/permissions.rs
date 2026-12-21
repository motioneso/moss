//! Old external-module broker ownership, grants and policies, with synthetic rows only.
use access_context::AccessContext;
use moss_module_host::{
    archive::Package,
    database::DatabasePorts,
    manifest::{Capability, Ledger},
    migrations::PostgresLifecycle,
    runtime::{CallScope, DenyPorts, Host, Limits, Ports, Request},
    store::Lifecycle,
    transactional_database::TransactionalDatabasePorts,
};
use safety_core::{
    db::{Database, RuntimeRole},
    secret::Secret,
};
use serde_json::{json, Value};
use std::sync::Arc;

struct Trace(Arc<dyn Ports>);
impl Ports for Trace {
    fn invoke(&self, scope: &CallScope, port: &str, request: &Request) -> anyhow::Result<Value> {
        let result = self.0.invoke(scope, port, request);
        if let Err(error) = &result {
            if let Some(code) = error
                .downcast_ref::<tokio_postgres::Error>()
                .and_then(|e| e.code())
            {
                println!(
                    "synthetic read {} SQLSTATE={}",
                    request.resource,
                    code.code()
                );
            }
        }
        result
    }
    fn finish_call(&self, scope: &CallScope, success: bool) -> anyhow::Result<()> {
        self.0.finish_call(scope, success)
    }
}
fn private_count(count: i64) {
    assert_eq!(count, 1, "cross-account rows visible");
}

#[test]
#[ignore = "Only through verify-gate and tools/gate.sh; run serially"]
fn old_broker_policies_allow_real_host_reads_without_cross_account_rows() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let url = std::env::var("JS43_BOOTSTRAP_URL").unwrap();
    let actors = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()];
    let mut db = rt.block_on(async {
        let (db, connection) = tokio_postgres::connect(&url, tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(async move { let _ = connection.await; });
        for (i, actor) in actors.iter().enumerate() {
            db.execute("INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Synthetic adoption',$3)", &[actor,&format!("grants-{i}@example.test"),&(i==1)]).await.unwrap();
        }
        db
    });
    let data = tempfile::tempdir().unwrap();
    let app = rt
        .block_on(Database::connect(
            &std::env::var("JS43_APP_URL").unwrap(),
            4,
            RuntimeRole::App,
        ))
        .unwrap();
    let lifecycle = PostgresLifecycle::new(Secret::new(url), app, data.path()).unwrap();
    let wasm = wat::parse_str(
        include_str!("../../sample/module.wat")
            .replace("moss:module/kv@1.0.0", "moss:module/db@1.0.0"),
    )
    .unwrap();
    let host = Host::new(Limits::default()).unwrap();
    for module in ["finance", "meals"] {
        let tables: Vec<&str> = if module == "finance" {
            vec!["app.finance_accounts"]
        } else {
            vec![
                "app.meals_kitchens",
                "app.meals_plans",
                "app.meals_plan_days",
            ]
        };
        let old_role = format!("jarvis_mod_{module}_runtime");
        let install_role = format!("jarvis_mod_{module}_install");
        let mut manifest = crate::common::manifest("1.0.0");
        manifest.id = module.into();
        manifest.database.ledger = Ledger::ModuleLegacy;
        manifest.database.owned_tables = tables.iter().map(|s| s.to_string()).collect();
        manifest.capabilities = vec![Capability {
            port: "db".into(),
            operations: ["query".into(), "select".into()].into(),
            resources: manifest.database.owned_tables.iter().cloned().collect(),
            allow_private: false,
        }];
        let package = Package {
            files: crate::common::files(&manifest),
            manifest: manifest.clone(),
            digest: String::new(),
        };
        // Compare adoption against a fresh install with the same frozen DDL. The
        // old broker used a per-module install owner and INHERIT FALSE membership.
        for adopted in [true, false] {
            rt.block_on(async {
                if adopted {
                    db.batch_execute(&format!("CREATE ROLE {install_role} NOLOGIN NOSUPERUSER NOBYPASSRLS; DO $$ BEGIN IF NOT EXISTS(SELECT 1 FROM pg_roles WHERE rolname='{old_role}') THEN CREATE ROLE {old_role} NOLOGIN NOINHERIT NOSUPERUSER NOBYPASSRLS; END IF; END $$; GRANT {old_role} TO jarvis_app_runtime,jarvis_worker_runtime WITH INHERIT FALSE; GRANT USAGE,CREATE ON SCHEMA app TO {install_role}; GRANT REFERENCES(id) ON app.users TO {install_role}; GRANT USAGE ON SCHEMA app TO {old_role}; GRANT EXECUTE ON FUNCTION app.current_actor_user_id() TO {old_role}; SET ROLE {install_role}")).await.unwrap();
                } else { db.batch_execute("SET ROLE jarvis_migration_owner").await.unwrap(); }
                let ddl = if module == "finance" { vec![include_str!("../../../../external-modules/finance/sql/0002_create_finance_accounts.sql"), include_str!("../../../../external-modules/finance/sql/0020_add_finance_manual_ledger.sql"),include_str!("../../../../external-modules/finance/sql/0022_add_finance_statement_baseline.sql")] } else { vec![
                    include_str!("../../../../external-modules/meals/sql/0001_create_meals_kitchens.sql"),
                    include_str!("../../../../external-modules/meals/sql/0005_create_meals_plans.sql"),
                    include_str!("../../../../external-modules/meals/sql/0006_create_meals_plan_days.sql"),
                ] };
                for sql in ddl { db.batch_execute(sql).await.unwrap(); }
                db.batch_execute("RESET ROLE").await.unwrap();
                for actor in &actors {
                    if module == "finance" {
                        db.execute("INSERT INTO app.finance_accounts(owner_user_id,account_id,item_id,name,type,balance_cents,iso_currency,updated_at) VALUES($1,'synthetic','synthetic','Synthetic','checking',0,'USD','2030-01-01')", &[actor]).await.unwrap();
                    } else {
                        let kitchen = uuid::Uuid::new_v4(); let plan = uuid::Uuid::new_v4(); let day = uuid::Uuid::new_v4();
                        db.execute("INSERT INTO app.meals_kitchens(owner_user_id,kitchen_id) VALUES($1,$2)", &[actor,&kitchen]).await.unwrap();
                        db.execute("INSERT INTO app.meals_plans(owner_user_id,kitchen_id,plan_id,start_date,day_count,pantry_mode,idempotency_key) VALUES($1,$2,$3,'2030-01-01',1,'prefer','synthetic')", &[actor,&kitchen,&plan]).await.unwrap();
                        db.execute("INSERT INTO app.meals_plan_days(owner_user_id,kitchen_id,plan_id,day_id,day_date) VALUES($1,$2,$3,$4,'2030-01-01')", &[actor,&kitchen,&plan,&day]).await.unwrap();
                    }
                }
                if adopted {
                    for table in &tables {
                        db.batch_execute(&format!("ALTER TABLE {table} ENABLE ROW LEVEL SECURITY; ALTER TABLE {table} FORCE ROW LEVEL SECURITY; GRANT SELECT,INSERT,UPDATE,DELETE ON {table} TO {old_role}")).await.unwrap();
                        for (command, predicate) in [("SELECT","USING (owner_user_id=app.current_actor_user_id())"),("INSERT","WITH CHECK (owner_user_id=app.current_actor_user_id())"),("UPDATE","USING (owner_user_id=app.current_actor_user_id()) WITH CHECK (owner_user_id=app.current_actor_user_id())"),("DELETE","USING (owner_user_id=app.current_actor_user_id())")] {
                            db.batch_execute(&format!("CREATE POLICY {}_{} ON {table} FOR {command} TO {old_role} {predicate}",table.trim_start_matches("app."),command.to_lowercase())).await.unwrap();
                        }
                    }
                }
            });
            let before: Vec<Value> = rt.block_on(async {
                db.query("SELECT to_jsonb(p)-'roles' FROM pg_policies p WHERE schemaname='app' AND tablename=ANY($1) ORDER BY tablename,policyname",&[&tables.iter().map(|t|t.trim_start_matches("app.").to_string()).collect::<Vec<_>>()]).await.unwrap().iter().map(|r|r.get(0)).collect()
            });
            lifecycle.migrate(&package, None).unwrap();
            lifecycle.migrate(&package, None).unwrap(); // Reconciliation is idempotent.
            if adopted {
                let after: Vec<Value> = rt.block_on(async {
                    db.query("SELECT to_jsonb(p)-'roles' FROM pg_policies p WHERE schemaname='app' AND tablename=ANY($1) ORDER BY tablename,policyname",&[&tables.iter().map(|t|t.trim_start_matches("app.").to_string()).collect::<Vec<_>>()]).await.unwrap().iter().map(|r|r.get(0)).collect()
                });
                assert_eq!(
                    before, after,
                    "adoption must preserve policy bodies, commands and modes"
                );
            }
            // Reproduce an already-adopted package missing its runtime grants.
            // Startup audits must heal it without package or ledger changes.
            rt.block_on(db.batch_execute(&format!(
                "REVOKE SELECT ON {} FROM jarvis_app_runtime,jarvis_worker_runtime",
                tables.join(",")
            )))
            .unwrap();
            if adopted {
                // An elevated legacy owner cannot become a capability of the migration login.
                rt.block_on(async {
                    let tx = db.transaction().await.unwrap();
                    tx.batch_execute(&format!("ALTER ROLE {install_role} BYPASSRLS")).await.unwrap();
                    assert!(tx.batch_execute(include_str!(
                        "../../../../infra/postgres/bootstrap/0002_legacy_module_migration_roles.sql"
                    )).await.is_err(), "bootstrap must reject an elevated legacy owner");
                    tx.rollback().await.unwrap();
                });
            }
            // Normal update bootstrap delegates only the fixed legacy install roles to the
            // migration login. It does not repair table grants or run an elevated audit.
            rt.block_on(db.batch_execute(include_str!(
                "../../../../infra/postgres/bootstrap/0002_legacy_module_migration_roles.sql"
            )))
            .unwrap();
            if adopted {
                rt.block_on(async {
                    let row = db.query_one(
                        "SELECT admin_option,inherit_option,set_option FROM pg_auth_members WHERE roleid=$1::text::regrole AND member='jarvis_migration_owner'::regrole",
                        &[&install_role],
                    ).await.unwrap();
                    assert!(!row.get::<_,bool>(0) && !row.get::<_,bool>(1) && row.get::<_,bool>(2));
                    for runtime in ["jarvis_app_runtime", "jarvis_worker_runtime", "jarvis_auth_runtime"] {
                        assert!(!db.query_one("SELECT pg_has_role($1::text::regrole,$2::text::regrole,'SET')", &[&runtime,&install_role]).await.unwrap().get::<_,bool>(0));
                    }
                    // Bootstrap grants role access, leaving the actual repair to the audit.
                    for table in &tables {
                        assert!(!db.query_one("SELECT has_table_privilege('jarvis_app_runtime',$1::text,'SELECT')", &[table]).await.unwrap().get::<_,bool>(0));
                    }
                });
            }
            // A real install hands the module schemas and tables to the migration owner.
            rt.block_on(db.batch_execute(
                "ALTER SCHEMA moss_modules OWNER TO jarvis_migration_owner; \
                 ALTER SCHEMA moss_queue OWNER TO jarvis_migration_owner; \
                 DO $$ DECLARE r record; BEGIN \
                 FOR r IN SELECT schemaname s, tablename n FROM pg_tables WHERE schemaname IN ('moss_modules','moss_queue') LOOP \
                 EXECUTE format('ALTER TABLE %I.%I OWNER TO jarvis_migration_owner', r.s, r.n); END LOOP; END $$",
            ))
            .unwrap();
            let limited_app = rt
                .block_on(Database::connect(
                    &std::env::var("JS43_APP_URL").unwrap(),
                    2,
                    RuntimeRole::App,
                ))
                .unwrap();
            let limited = PostgresLifecycle::new(
                Secret::new(std::env::var("JS43_MIGRATION_URL").unwrap()),
                limited_app,
                data.path(),
            )
            .unwrap();
            limited.audit(&package).unwrap_or_else(|e| {
                panic!("{module} adopted={adopted}: audit with the ordinary migration login: {e:#}")
            });
            // A later broken grant must be repaired by that same limited login alone.
            rt.block_on(db.batch_execute(&format!(
                "REVOKE SELECT ON {} FROM jarvis_app_runtime,jarvis_worker_runtime",
                tables.join(",")
            )))
            .unwrap();
            limited.audit(&package).unwrap();
            limited.audit(&package).unwrap();
            for (env, role) in [
                ("JS43_APP_URL", RuntimeRole::App),
                ("JS43_WORKER_URL", RuntimeRole::Worker),
            ] {
                let database = rt
                    .block_on(Database::connect(&std::env::var(env).unwrap(), 4, role))
                    .unwrap();
                let ports: Arc<dyn Ports> = Arc::new(
                    TransactionalDatabasePorts::new(database.clone(), Arc::new(DenyPorts)).unwrap(),
                );
                let plain: Arc<dyn Ports> =
                    Arc::new(DatabasePorts::new(database, Arc::new(DenyPorts)).unwrap());
                for (operation, ports) in [("query", ports), ("select", plain)] {
                    let ports: Arc<dyn Ports> = Arc::new(Trace(ports));
                    for actor in actors {
                        for table in &tables {
                            let request =
                                json!({"operation":operation,"resource":table,"parameters":if operation=="query" {json!({"kind":"select"})} else {json!({})}})
                                    .to_string();
                            let read = || {
                                host.call(
                                    &wasm,
                                    Arc::new(manifest.clone()),
                                    AccessContext::new(actor, "adopted-read"),
                                    ports.clone(),
                                    "route",
                                    &request,
                                )
                            };
                            let reply = read().unwrap_or_else(|e| {
                                panic!("{module} {table} {env} adopted={adopted}: {e:#}")
                            });
                            let rows: Value = serde_json::from_str(&reply).unwrap();
                            private_count(rows.as_array().unwrap().len() as i64);
                            assert_eq!(rows[0]["owner_user_id"], actor.to_string());
                        }
                    }
                }
            }
            rt.block_on(async {
                for table in &tables {
                    let row=db.query_one("SELECT relrowsecurity,relforcerowsecurity FROM pg_class WHERE oid=$1::text::regclass", &[table]).await.unwrap();
                    assert!(row.get::<_,bool>(0)&&row.get::<_,bool>(1));
                }
                // The same privacy assertion must detect a removed protection.
                let tx=db.transaction().await.unwrap();
                tx.batch_execute(&format!("ALTER TABLE {} DISABLE ROW LEVEL SECURITY; SET LOCAL ROLE jarvis_app_runtime",tables[0])).await.unwrap();
                let count:i64=tx.query_one(&format!("SELECT count(*) FROM {}",tables[0]),&[]).await.unwrap().get(0);
                assert_eq!(count,2,"RLS-off control must expose both synthetic rows");
                assert!(std::panic::catch_unwind(||private_count(count)).is_err(),"the same privacy assertion must fail without RLS");
                tx.rollback().await.unwrap();
                db.batch_execute(&format!("DROP TABLE {} CASCADE; DELETE FROM moss_modules.owned_tables WHERE module_id='{module}'",tables.join(","))).await.unwrap();
                if adopted { db.batch_execute(&format!("DROP OWNED BY {old_role}; DROP ROLE {old_role}; DROP OWNED BY {install_role}; DROP ROLE {install_role}")).await.unwrap(); }
            });
            println!("PASS {module} adopted={adopted}: app/worker, typed/plain reads, admin isolation, forced RLS; RLS-off privacy control FAIL as expected");
        }
    }
}
