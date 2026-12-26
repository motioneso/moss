//! Start-up compilation order and readiness. A module's jobs may run once it and every module
//! it calls are compiled, so the first jobs do not wait for the whole catalog.
use std::collections::{BTreeMap, BTreeSet};

/// Module id to the ids of the modules it can call, limited to installed ones.
pub type Dependencies = BTreeMap<String, BTreeSet<String>>;

/// The module plus everything it can reach through calls to other modules.
pub fn closure(deps: &Dependencies, id: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![id.to_string()];
    while let Some(next) = stack.pop() {
        if seen.insert(next.clone()) {
            stack.extend(deps.get(&next).into_iter().flatten().cloned());
        }
    }
    seen
}

/// True when the module and all it calls are compiled. `None` means no warm-up is running.
pub fn ready(deps: &Dependencies, warm: Option<&BTreeSet<String>>, id: &str) -> bool {
    warm.is_none_or(|warm| closure(deps, id).iter().all(|m| warm.contains(m)))
}

/// Compile order. Modules with jobs come first, smallest call closure first, each preceded by
/// the modules it calls, so job-ready modules appear as early as possible.
pub fn order(deps: &Dependencies, with_jobs: &BTreeSet<String>) -> Vec<String> {
    let mut starts: Vec<&String> = deps.keys().collect();
    starts.sort_by_key(|id| (!with_jobs.contains(*id), closure(deps, id).len()));
    let mut out: Vec<String> = Vec::new();
    for id in starts {
        let mut group: Vec<String> = closure(deps, id)
            .into_iter()
            .filter(|m| !out.contains(m))
            .collect();
        // Callees before the caller.
        group.sort_by_key(|m| (*m == *id, closure(deps, m).len()));
        out.extend(group);
    }
    out
}

/// Compile threads. One core stays free so the server keeps answering while modules compile.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).clamp(1, 4))
}

/// Runs `work(index)` for every index in `0..count` on `threads` threads, handing indexes out in
/// order. Returns the first error after all threads stop.
pub fn run_parallel(
    count: usize,
    threads: usize,
    work: impl Fn(usize) -> anyhow::Result<()> + Sync,
) -> anyhow::Result<()> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.max(1))
            .map(|_| {
                scope.spawn(|| -> anyhow::Result<()> {
                    loop {
                        let at = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if at >= count {
                            return Ok(());
                        }
                        work(at)?;
                    }
                })
            })
            .collect();
        let mut first = Ok(());
        for worker in workers {
            let result = worker
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Compilation failed")));
            if first.is_ok() {
                first = result;
            }
        }
        first
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deps(pairs: &[(&str, &[&str])]) -> Dependencies {
        pairs
            .iter()
            .map(|(id, to)| (id.to_string(), to.iter().map(|s| s.to_string()).collect()))
            .collect()
    }

    #[test]
    fn a_module_is_ready_only_when_it_and_what_it_calls_are_compiled() {
        let d = deps(&[("connectors", &["email"]), ("email", &[]), ("goals", &[])]);
        let mut warm: BTreeSet<String> = ["connectors".to_string()].into();
        assert!(!ready(&d, Some(&warm), "connectors"));
        warm.insert("email".into());
        assert!(ready(&d, Some(&warm), "connectors"));
        assert!(!ready(&d, Some(&warm), "goals"));
        assert!(ready(&d, None, "goals"));
    }

    #[test]
    fn modules_with_jobs_compile_first_after_what_they_call() {
        let d = deps(&[
            ("a-idle", &[]),
            ("connectors", &["email"]),
            ("email", &[]),
            ("goals", &[]),
        ]);
        let jobs: BTreeSet<String> = ["connectors".to_string(), "goals".to_string()].into();
        let o = order(&d, &jobs);
        assert_eq!(o.len(), 4);
        assert_eq!(o[0], "goals");
        let (e, c) = (
            o.iter().position(|m| m == "email").unwrap(),
            o.iter().position(|m| m == "connectors").unwrap(),
        );
        assert!(e < c);
        assert_eq!(o[3], "a-idle");
    }

    #[test]
    fn every_index_runs_once_and_the_first_error_is_returned() {
        let seen = std::sync::Mutex::new(Vec::new());
        run_parallel(20, 3, |i| {
            seen.lock().unwrap().push(i);
            Ok(())
        })
        .unwrap();
        let mut seen = seen.into_inner().unwrap();
        seen.sort();
        assert_eq!(seen, (0..20).collect::<Vec<_>>());
        let failed = run_parallel(5, 2, |i| {
            anyhow::ensure!(i != 3, "stop");
            Ok(())
        });
        assert!(failed.is_err());
    }

    #[test]
    fn a_call_cycle_does_not_loop() {
        let d = deps(&[("a", &["b"]), ("b", &["a"])]);
        assert_eq!(closure(&d, "a").len(), 2);
        assert_eq!(order(&d, &BTreeSet::new()).len(), 2);
    }
}
