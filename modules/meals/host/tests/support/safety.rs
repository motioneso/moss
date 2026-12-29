//! Safety re-checks through the installed component, the real queue and the real tables.
use super::lists::seed_plan;
use super::tools::run;
use super::*;

const SWEEP: &str = "queue LIKE '%.meals-safety-sweep'";
const CHECK: &str = "queue LIKE '%.meals-meal-job' AND payload->'params'->>'mode'='safety-recheck'";

fn sql(w: &World, text: &str) {
    w.f.rt.block_on(w.f.root.batch_execute(text)).unwrap();
}

fn count(w: &World, from: &str) -> i64 {
    let text = format!("SELECT count(*) FROM {from}");
    w.f.rt
        .block_on(w.f.root.query_one(&text, &[]))
        .unwrap()
        .get(0)
}

fn safety(w: &World, actor: uuid::Uuid) -> String {
    rows_as(
        &w.f,
        actor,
        "SELECT safety FROM app.meals_planned_meal_eaters",
    )[0]
    .get(0)
}

/// Runs jobs until none is due.
fn drain(w: &World) {
    let worker = Secret::new(std::env::var("JS48_WORKER_URL").unwrap());
    for _ in 0..30 {
        if !w.app.installer.run_job(&worker).unwrap() {
            return;
        }
    }
    panic!("the jobs never stopped queueing more jobs");
}

#[test]
#[ignore = "Only through verify-gate"]
fn a_new_never_serve_entry_is_checked_and_a_lost_check_is_picked_up() {
    let w = World::new();
    let a = w.f.a;
    let metric = json!({"unitsSystem":"metric"});
    run(&w, a, "meals.kitchen.save", metric, true);
    seed_plan(&w, a, "safety");
    sql(
        &w,
        &format!(
            "UPDATE app.meals_planned_meal_eaters SET safety='pass' WHERE owner_user_id='{a}'"
        ),
    );
    let me: String = rows_as(
        &w.f,
        a,
        "SELECT member_id::text FROM app.meals_household_members WHERE is_self",
    )[0]
    .get(0);
    let save = |list: Value| {
        let saved = run(
            &w,
            a,
            "meals.household.save",
            json!({"memberId":me,"restrictions":list}),
            true,
        );
        assert_eq!(saved["status"], 200, "{saved}");
    };
    let checks =
        format!("moss_queue.jobs WHERE actor_user_id='{a}' AND state='pending' AND {CHECK}");

    // The dinner holds eggs. The rule finds them, so no model is needed.
    save(json!(["eggs"]));
    assert_eq!(safety(&w, a), "pending");
    assert_eq!(count(&w, &checks), 1);
    let repeating = format!("moss_queue.schedules WHERE actor_user_id='{a}' AND {SWEEP}");
    assert_eq!(count(&w, &repeating), 1);
    drain(&w);
    assert_eq!(safety(&w, a), "fail");

    // The next check is lost. The repeating job finds the meal once it has waited long enough.
    save(json!([]));
    assert_eq!(safety(&w, a), "pending");
    assert_eq!(count(&w, &repeating), 1, "one repeating job per account");
    sql(
        &w,
        &format!("DELETE FROM moss_queue.jobs WHERE actor_user_id='{a}' AND {CHECK}"),
    );
    let sweep_after = |changed: &str, queued: &str| {
        sql(
            &w,
            &format!(
                "UPDATE app.meals_planned_meals SET updated_at=now()-interval '{changed}' WHERE owner_user_id='{a}';
                 UPDATE app.meals_household_members SET updated_at=now()-interval '{changed}' WHERE owner_user_id='{a}';
                 UPDATE app.meals_planned_meal_eaters SET updated_at=now()-interval '{queued}' WHERE owner_user_id='{a}';
                 UPDATE moss_queue.schedules SET next_at=now()-interval '1 second' WHERE actor_user_id='{a}' AND {SWEEP}"
            ),
        );
        drain(&w);
    };
    let sweeps =
        format!("moss_queue.jobs WHERE actor_user_id='{a}' AND state='completed' AND {SWEEP}");
    sweep_after("5 minutes", "5 minutes");
    assert_eq!(count(&w, &sweeps), 1, "the repeating job ran");
    assert_eq!(safety(&w, a), "pending", "its own check may still run");
    sweep_after("2 hours", "20 minutes");
    assert_eq!(count(&w, &sweeps), 2);
    assert_eq!(safety(&w, a), "pending", "the wait is 100 minutes by now");
    w.answer(Some(
        json!({"eaters":[{"eater":1,"verdict":"pass","reason":null}]}).to_string(),
    ));
    sweep_after("20 minutes", "20 minutes");
    assert_eq!(count(&w, &sweeps), 3);
    assert_eq!(safety(&w, a), "pass");
}
