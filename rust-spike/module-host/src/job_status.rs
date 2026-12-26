//! Read-only job status for the signed-in owner. Row security on the queue limits every
//! answer to the caller's own rows, and no payload or parameter leaves this module.
use crate::{
    jobs::{module_key, JobPorts},
    store::Installer,
};
use access_context::AccessContext;
use anyhow::{Context, Result};
use safety_core::db::DataContext;
use serde::Serialize;
use std::collections::BTreeMap;

/// Newest runs returned when the caller names no limit.
pub const DEFAULT_LIMIT: i64 = 200;
/// The most runs one call may ask for.
pub const MAX_LIMIT: i64 = 1000;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct JobRun {
    pub id: String,
    /// `module:kind` for a module job, the raw queue name when its module is gone.
    pub kind: String,
    /// `pending`, `running`, `completed`, `failed` or `cancelled`.
    pub state: String,
    pub attempts: i32,
    pub failure_code: Option<String>,
}

/// Names a queue by the module id and kind the checklist uses.
pub fn kind_name(queue: &str, modules: &BTreeMap<String, String>) -> String {
    match queue.split_once('.') {
        Some((key, local)) => match modules.get(key) {
            Some(id) => format!("{id}:{local}"),
            None => queue.to_owned(),
        },
        None => queue.to_owned(),
    }
}

/// The queue behind a `module:kind` name. Anything else is already a queue name.
pub fn queue_name(kind: &str) -> String {
    match kind.split_once(':') {
        Some((id, local)) if !id.is_empty() => format!("{}.{local}", module_key(id)),
        _ => kind.to_owned(),
    }
}

impl Installer {
    /// Job kinds of the modules this account can use, as `(module id, kind)`.
    pub fn job_kinds(&self, access: &AccessContext) -> Result<Vec<(String, String)>> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let mut kinds = Vec::new();
        for installed in self.catalog.load()?.installed.values() {
            if !installed.visible_to(access) || installed.is_blocked() {
                continue;
            }
            for name in installed.manifest.jobs.keys() {
                kinds.push((installed.manifest.id.clone(), name.clone()));
            }
        }
        Ok(kinds)
    }
}

impl JobPorts {
    /// The caller's newest runs, optionally for one queue and one state. A limit outside
    /// `1..=MAX_LIMIT` is clamped.
    pub fn runs(
        &self,
        access: &AccessContext,
        modules: &BTreeMap<String, String>,
        kind: Option<&str>,
        state: Option<&str>,
        limit: i64,
    ) -> Result<Vec<JobRun>> {
        let limit = limit.clamp(1, MAX_LIMIT);
        let queue = kind.map(queue_name);
        self.runtime().block_on(async {
            let cx = DataContext::open(self.app(), access)
                .await
                .map_err(|_| anyhow::anyhow!("Cannot open the job status context"))?;
            let rows = cx
                .db()
                .query(
                    "SELECT id, queue, state, attempts, failure_code FROM moss_queue.jobs \
                     WHERE ($2::text IS NULL OR queue = $2) AND ($3::text IS NULL OR state = $3) \
                     ORDER BY run_at DESC, id LIMIT $1",
                    &[&limit, &queue, &state],
                )
                .await
                .context("Cannot read job runs")?;
            cx.commit()
                .await
                .map_err(|_| anyhow::anyhow!("Cannot close the job status context"))?;
            let runs = rows
                .iter()
                .map(|r| JobRun {
                    id: r.get::<_, uuid::Uuid>(0).to_string(),
                    kind: kind_name(&r.get::<_, String>(1), modules),
                    state: r.get(2),
                    attempts: r.get(3),
                    failure_code: r.get(4),
                })
                .collect();
            Ok(runs)
        })
    }
}

/// Maps each module's queue prefix to its id, for naming runs.
pub fn module_map(kinds: &[(String, String)]) -> BTreeMap<String, String> {
    kinds
        .iter()
        .map(|(id, _)| (module_key(id), id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_module_queues_and_keeps_unknown_ones() {
        let modules = module_map(&[("tasks".into(), "tasks-recurrence".into())]);
        let queue = format!("{}.tasks-recurrence", module_key("tasks"));
        assert_eq!(kind_name(&queue, &modules), "tasks:tasks-recurrence");
        assert_eq!(queue_name("tasks:tasks-recurrence"), queue);
        assert_eq!(kind_name("m-gone.x", &modules), "m-gone.x");
        assert_eq!(
            kind_name("integrations.classifier-sort", &modules),
            "integrations.classifier-sort"
        );
    }
}
