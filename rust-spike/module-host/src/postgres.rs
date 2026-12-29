//! Catalog adapter for the existing safety-core data context. Configuration rows contain no
//! private module data; local activation metadata is sealed by the host. Runtime roles receive only the admin policy, never table ownership.
use crate::store::{CatalogStore, State};
use access_context::AccessContext;
use anyhow::{ensure, Result};
use safety_core::db::{DataContext, Database};
use safety_core::secret::SecretCipher;
use std::sync::Arc;
use tokio::runtime::Runtime;

pub const MIGRATION: &str = r#"
CREATE SCHEMA moss_modules;
REVOKE ALL ON SCHEMA moss_modules FROM PUBLIC;
GRANT USAGE ON SCHEMA moss_modules TO jarvis_app_runtime;
CREATE TABLE moss_modules.catalog (id boolean PRIMARY KEY DEFAULT true CHECK(id), revision bigint NOT NULL, state jsonb NOT NULL);
ALTER TABLE moss_modules.catalog ENABLE ROW LEVEL SECURITY;
ALTER TABLE moss_modules.catalog FORCE ROW LEVEL SECURITY;
CREATE POLICY catalog_admin ON moss_modules.catalog TO jarvis_app_runtime
USING ((SELECT is_instance_admin FROM app.get_user_by_id(nullif(current_setting('app.actor_user_id',true),'')::uuid)))
WITH CHECK ((SELECT is_instance_admin FROM app.get_user_by_id(nullif(current_setting('app.actor_user_id',true),'')::uuid)));
GRANT SELECT, INSERT, UPDATE ON moss_modules.catalog TO jarvis_app_runtime;
"#;
pub struct PostgresCatalog {
    database: Database,
    access: AccessContext,
    runtime: Runtime,
    codec: crate::catalog_storage::Codec,
}
impl PostgresCatalog {
    pub fn new(database: Database, access: AccessContext) -> Result<Self> {
        Ok(Self {
            database,
            access,
            runtime: Runtime::new()?,
            codec: Default::default(),
        })
    }
    pub fn with_cipher(mut self, cipher: Arc<SecretCipher>) -> Self {
        self.codec = crate::catalog_storage::Codec::new(cipher);
        self
    }
    async fn read(cx: &DataContext, codec: &crate::catalog_storage::Codec) -> Result<State> {
        let row = cx
            .db()
            .query_opt("SELECT state FROM moss_modules.catalog WHERE id=true", &[])
            .await?;
        match row {
            Some(row) => codec.decode(row.get(0)),
            None => Ok(State::default()),
        }
    }
    async fn context(&self) -> Result<DataContext> {
        let cx = DataContext::open(&self.database, &self.access)
            .await
            .map_err(|_| anyhow::anyhow!("Could not open the configuration data context"))?;
        let row = cx
            .db()
            .query_opt(
                "SELECT is_instance_admin FROM app.get_user_by_id($1::uuid)",
                &[&self.access.actor_user_id()],
            )
            .await?;
        ensure!(
            row.is_some_and(|r| r.get::<_, bool>(0)),
            "An administrator must approve module configuration"
        );
        Ok(cx)
    }
}
/// Runs on the store's own runtime, also for a caller that is serving a request.
fn wait_on<F: std::future::Future>(runtime: &Runtime, work: F) -> F::Output {
    tokio::task::block_in_place(|| runtime.block_on(work))
}

impl CatalogStore for PostgresCatalog {
    fn load(&self) -> Result<State> {
        wait_on(&self.runtime, async {
            let cx = self.context().await?;
            let state = Self::read(&cx, &self.codec).await?;
            cx.commit()
                .await
                .map_err(|_| anyhow::anyhow!("Could not commit the configuration data context"))?;
            Ok(state)
        })
    }
    fn load_settled(&self) -> Result<State> {
        wait_on(&self.runtime, async {
            let cx = self.context().await?;
            // `commit` holds this lock until its transaction ends, also after its client is gone.
            cx.db()
                .batch_execute("SET LOCAL lock_timeout='10s'")
                .await?;
            cx.db()
                .query_one(
                    "SELECT pg_advisory_xact_lock(hashtext('moss:module-catalog'))",
                    &[],
                )
                .await?;
            let state = Self::read(&cx, &self.codec).await?;
            cx.commit()
                .await
                .map_err(|_| anyhow::anyhow!("Could not commit the configuration data context"))?;
            Ok(state)
        })
    }
    fn commit(&self, expected: u64, next: &State) -> Result<()> {
        ensure!(
            next.revision == expected + 1,
            "The catalog revision must advance once"
        );
        wait_on(&self.runtime, async {
            let cx = self.context().await?;
            cx.db()
                .query_one(
                    "SELECT pg_advisory_xact_lock(hashtext('moss:module-catalog'))",
                    &[],
                )
                .await?;
            let row = cx
                .db()
                .query_opt(
                    "SELECT revision FROM moss_modules.catalog WHERE id=true FOR UPDATE",
                    &[],
                )
                .await?;
            ensure!(
                row.as_ref().map_or(0, |row| row.get::<_, i64>(0) as u64) == expected,
                "Another module change finished first; try again"
            );
            let state = self.codec.encode(next)?;
            cx.db().execute("INSERT INTO moss_modules.catalog(id,revision,state) VALUES(true,$1,$2) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,state=excluded.state",&[&(next.revision as i64),&state]).await?;
            cx.commit()
                .await
                .map_err(|_| anyhow::anyhow!("Could not commit the configuration data context"))?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use safety_core::db::RuntimeRole;

    #[test]
    fn the_catalog_can_be_read_while_serving_a_request() {
        let server = Runtime::new().unwrap();
        // Nothing listens here, so the read ends in an error once it tries to connect.
        let database = Database::unconnected("postgres://none@127.0.0.1:1/none", RuntimeRole::App);
        let access = AccessContext::new(Default::default(), "test");
        let catalog = PostgresCatalog::new(database, access).unwrap();
        let serving = server.spawn(async move {
            let refused = catalog.load().is_err();
            (catalog, refused)
        });
        let (_catalog, refused) = server.block_on(serving).expect("the request did not crash");
        assert!(refused);
    }
}
