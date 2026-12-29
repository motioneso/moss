//! Safety checks of meals that already have a recipe. A verdict depends on two things, the
//! recipe and the eater's Never serve list. A check therefore saves a verdict only while both
//! are the ones it judged, and otherwise leaves the eater pending and queues another check.
//!
//! One tool call or job is one database transaction. Everything here that locks rows takes them
//! in the order meal, household members by id, eaters, swap choices, so two calls cannot wait
//! for each other. Two paths differ. The day job writes eaters before it locks their members,
//! and the sweep touches eaters of several meals. Postgres ends one side of such a wait, and a
//! job that lost runs again.
use crate::draft::judge_each;
use crate::jobs::AiModel;
use crate::rules::add_days;
use crate::safety::Verdict;
use crate::store::{self, in_list, text, EATERS, MEALS, SWAP_CHOICES};
use crate::swap::{draft_of, MealJobOutcome, MEAL_JOB_QUEUE};
use crate::util::{context, new_id};
use crate::{kitchen, view};
use moss_module_sdk::{
    query::{Compare, Filter, Query},
    Client, Host, Result,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const SAFETY_SWEEP_QUEUE: &str = "meals-safety-sweep";
const SWEEP_CRON: &str = "*/15 * * * *";
/// A younger pending check still has its own job.
const SWEEP_AGE_MS: i64 = 10 * 60_000;
/// The longest wait between two checks of a meal that keeps failing.
const SWEEP_WAIT_MS: i64 = 6 * 60 * 60_000;
const SWEEP_CHECKS: usize = 50;
const IDS_PER_QUERY: usize = 200;
/// The longest plan has 28 days, so this reaches the first day of any plan that covers today.
const DAYS_BACK: i64 = 27;

/// The Never serve list each eater was judged against, by member id.
pub type Judged = BTreeMap<String, Vec<String>>;

fn and(filters: Vec<Filter>) -> Filter {
    Filter::And { filters }
}

pub(crate) fn strings(list: &Value) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// The lists of these eaters in a kitchen view.
pub fn lists_of(eaters: &[Value], kitchen_view: &Value) -> Judged {
    let members = view::members_by_id(kitchen_view);
    eaters
        .iter()
        .map(|e| {
            let id = text(e, "member_id");
            let list = members
                .get(&id)
                .map(|m| strings(&m["restrictions"]))
                .unwrap_or_default();
            (id, list)
        })
        .collect()
}

/// Locks these members and returns their lists as last committed. A save of a Never serve list
/// that is under way finishes first, and a later one waits for this call.
pub fn lock_lists<'a, H: Host + ?Sized>(
    host: &H,
    ids: impl IntoIterator<Item = &'a String>,
) -> Result<Judged> {
    let ids: BTreeSet<&String> = ids.into_iter().collect();
    let now = context(host)?.1;
    let mut lists = Judged::new();
    for id in ids {
        let touch = Query::update(
            Filter::eq("member_id", id.as_str()),
            crate::util::values(vec![("updated_at", json!(now))]),
        );
        let row = Client(host).query(kitchen::MEMBERS, &touch)?;
        let list = row.first().map(|r| strings(&r["restrictions"]));
        lists.insert(id.clone(), list.unwrap_or_default());
    }
    Ok(lists)
}

/// Locks the judged members and returns those whose list is no longer the judged one.
pub fn outdated<H: Host + ?Sized>(host: &H, judged: &Judged) -> Result<BTreeSet<String>> {
    let current = lock_lists(host, judged.keys())?;
    Ok(judged
        .iter()
        .filter(|(id, list)| current.get(*id) != Some(*list))
        .map(|(id, _)| id.clone())
        .collect())
}

/// True for a meal whose eaters' verdicts still matter: a written recipe nobody has cooked.
pub fn checkable(meal: &Value) -> bool {
    meal["kind"] == "recipe"
        && meal["cooked_at"].is_null()
        && !meal["recipe_id"].is_null()
        && matches!(meal["status"].as_str(), Some("ready" | "failed"))
}

fn is_pending(eater: &Value) -> bool {
    eater["safety"] == "pending"
}

/// Queues one check per meal once this call's changes are saved, and keeps the repeating job
/// that picks up a check which was lost or failed on every try. A refusal is not an error: the
/// eaters stay pending, which hides the meal.
pub fn queue_checks<H: Host + ?Sized>(host: &H, meal_ids: &[String]) -> Result<()> {
    if meal_ids.is_empty() {
        return Ok(());
    }
    let _ = host.call(
        "jobs",
        "schedule",
        SAFETY_SWEEP_QUEUE,
        json!({"cron":SWEEP_CRON,"timezone":"UTC","key":"meals-safety-sweep","keepExisting":true,"params":{}}),
    );
    let now = context(host)?.1;
    for meal_id in meal_ids {
        let _ = host.call(
            "jobs",
            "enqueue-after-commit",
            MEAL_JOB_QUEUE,
            // The queue's shape needs a generation. A check does not use one.
            json!({
                "params": {"meal-id": meal_id, "generation": 1, "mode": "safety-recheck"},
                "idempotencyKey": new_id(host)?,
                "availableAt": now
            }),
        );
    }
    Ok(())
}

/// Sets these eaters of a meal to pending.
pub fn reopen<H: Host + ?Sized>(host: &H, meal_id: &str, members: &BTreeSet<String>) -> Result<()> {
    let members: Vec<String> = members.iter().cloned().collect();
    let these = and(vec![
        Filter::eq("meal_id", meal_id),
        in_list("member_id", &members),
    ]);
    store::update(host, EATERS, these, pending())?;
    Ok(())
}

fn pending() -> Vec<(&'static str, Value)> {
    vec![("safety", json!("pending")), ("safety_reason", Value::Null)]
}

/// After a job wrote several meals: reopens each eater whose list changed since `judged`.
pub fn reopen_outdated<H: Host + ?Sized>(host: &H, written: &[(String, Judged)]) -> Result<()> {
    let judged: Judged = written.iter().flat_map(|w| w.1.clone()).collect();
    let outdated = outdated(host, &judged)?;
    let mut meals = vec![];
    for (meal_id, eaters) in written {
        let mine: BTreeSet<String> = eaters
            .keys()
            .filter(|id| outdated.contains(*id))
            .cloned()
            .collect();
        if !mine.is_empty() {
            reopen(host, meal_id, &mine)?;
            meals.push(meal_id.clone());
        }
    }
    queue_checks(host, &meals)
}

/// Drops the finished swap choices of a meal. They were checked for eaters or lists that no
/// longer hold. None drops them for every meal.
pub fn drop_choices<H: Host + ?Sized>(host: &H, meal_id: Option<&str>) -> Result<()> {
    let mut these = vec![Filter::eq("status", "ready")];
    these.extend(meal_id.map(|id| Filter::eq("meal_id", id)));
    Client(host).query(SWAP_CHOICES, &Query::delete(and(these)))?;
    Ok(())
}

/// Every written, uncooked recipe meal in a plan the household can still use.
fn usable_meals<H: Host + ?Sized>(host: &H) -> Result<Vec<Value>> {
    let today = crate::plans::local_now(host)?.0;
    let from = add_days(&today, -DAYS_BACK).unwrap_or_else(|| today.clone());
    let recent = Filter::Compare {
        column: "day_date".into(),
        op: Compare::Ge,
        value: json!(from),
    };
    let mut days = store::select_all(host, store::DAYS, recent, &["day_id"])?;
    // With no plan for today the screen shows the next or the newest one, however old.
    if let Some(plan_id) = store::find_current_plan(host, &today)? {
        days.extend(store::list_days(host, &plan_id)?);
    }
    let days: BTreeSet<String> = days.iter().map(|d| text(d, "day_id")).collect();
    let days: Vec<String> = days.into_iter().collect();
    let statuses = ["ready".to_owned(), "failed".to_owned()];
    let mut meals = vec![];
    for some in days.chunks(IDS_PER_QUERY) {
        let active = and(vec![in_list("day_id", some), in_list("status", &statuses)]);
        meals.extend(store::select_all(host, MEALS, active, &["meal_id"])?);
    }
    meals.retain(checkable);
    Ok(meals)
}

fn meal_ids(meals: &[Value]) -> Vec<String> {
    meals.iter().map(|m| text(m, "meal_id")).collect()
}

/// A member's Never serve list changed, and this call holds that member's row. Every usable
/// meal of theirs is checked again.
pub fn after_list_change<H: Host + ?Sized>(host: &H, member_id: &str) -> Result<()> {
    let mut reopened = vec![];
    for ids in meal_ids(&usable_meals(host)?).chunks(IDS_PER_QUERY) {
        let theirs = and(vec![
            Filter::eq("member_id", member_id),
            in_list("meal_id", ids),
        ]);
        let mut set = pending();
        set.push(("updated_at", json!(context(host)?.1)));
        let rows = Client(host).query(EATERS, &Query::update(theirs, crate::util::values(set)))?;
        reopened.extend(rows.iter().map(|r| text(r, "meal_id")));
    }
    drop_choices(host, None)?;
    queue_checks(host, &reopened)
}

/// The check job. It judges the pending eaters of one meal.
pub fn run<H: Host + ?Sized>(host: &H, meal_id: &str) -> Result<MealJobOutcome> {
    let Some(meal) = store::get_meal(host, meal_id)? else {
        return Ok(MealJobOutcome::Missing);
    };
    let eaters: Vec<Value> = meal["eaters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| is_pending(e))
        .cloned()
        .collect();
    if eaters.is_empty() || !checkable(&meal) {
        return Ok(MealJobOutcome::Stale);
    }
    let recipe_id = text(&meal, "recipe_id");
    let Some(recipe) = store::get_recipes(host, std::slice::from_ref(&recipe_id))?
        .into_iter()
        .next()
    else {
        return Ok(MealJobOutcome::Missing);
    };
    let judged = lists_of(&eaters, &kitchen::view(host)?);
    let lists: Vec<Vec<String>> = judged.values().cloned().collect();
    let verdicts =
        judge_each(&mut AiModel(host), &draft_of(&recipe), &lists).map_err(|reason| {
            moss_module_sdk::Error::new(format!("meal-job: safety check failed ({reason})"))
        })?;
    // Holding the meal keeps its recipe and its eaters as they are until the verdicts are saved.
    let same_recipe = store::update(
        host,
        MEALS,
        and(vec![
            Filter::eq("meal_id", meal_id),
            Filter::eq("recipe_id", recipe_id.as_str()),
        ]),
        vec![],
    )?;
    if same_recipe {
        let outdated = outdated(host, &judged)?;
        for (id, verdict) in judged.keys().zip(&verdicts) {
            if outdated.contains(id) {
                continue;
            }
            let (safety, reason) = match verdict {
                Verdict::Pass => ("pass", None),
                Verdict::Fail(reason) => ("fail", Some(reason)),
            };
            store::update(
                host,
                EATERS,
                and(vec![
                    Filter::eq("meal_id", meal_id),
                    Filter::eq("member_id", id.as_str()),
                    Filter::eq("safety", "pending"),
                ]),
                vec![("safety", json!(safety)), ("safety_reason", json!(reason))],
            )?;
        }
    }
    let unsettled = store::get_meal(host, meal_id)?.is_some_and(|m| {
        checkable(&m)
            && m["eaters"]
                .as_array()
                .is_some_and(|e| e.iter().any(is_pending))
    });
    if unsettled {
        queue_checks(host, &[meal_id.to_owned()])?;
        return Ok(MealJobOutcome::Stale);
    }
    Ok(MealJobOutcome::Done)
}

/// True when an eater who is still pending is due for another check. Each wait is as long as
/// the eater has been waiting so far, up to a limit, so a check that keeps failing gets rare.
/// The wait started at the last change of the meal or of the member.
fn is_due(eater: &Value, meal: &Value, member: Option<&Value>, now: i64) -> bool {
    let changed = |row: &Value| crate::util::epoch_ms(&text(row, "updated_at"));
    let Some(queued) = changed(eater) else {
        return true;
    };
    let started = changed(meal).max(member.and_then(changed));
    let waited = started.map_or(0, |at| queued - at);
    now - queued >= waited.clamp(SWEEP_AGE_MS, SWEEP_WAIT_MS)
}

/// The repeating job. It calls no model: it queues a fresh check for each usable meal whose
/// check has been pending for a while, those that waited longest first.
pub fn sweep<H: Host + ?Sized>(host: &H) -> Result<()> {
    let meals = usable_meals(host)?;
    let now = crate::util::epoch_ms(&context(host)?.1)
        .ok_or_else(|| moss_module_sdk::Error::new("Host clock unreadable"))?;
    let members = store::select_all(host, kitchen::MEMBERS, Filter::Owned, &["member_id"])?;
    let members: BTreeMap<String, &Value> =
        members.iter().map(|m| (text(m, "member_id"), m)).collect();
    let by_id: BTreeMap<String, &Value> = meals.iter().map(|m| (text(m, "meal_id"), m)).collect();
    let mut due: Vec<(Option<i64>, String)> = vec![];
    for ids in meal_ids(&meals).chunks(IDS_PER_QUERY) {
        let waiting = and(vec![
            Filter::eq("safety", "pending"),
            in_list("meal_id", ids),
        ]);
        for eater in store::select_all(host, EATERS, waiting, &["meal_id", "member_id"])? {
            let meal_id = text(&eater, "meal_id");
            let member = members.get(&text(&eater, "member_id"));
            if is_due(&eater, by_id[&meal_id], member.copied(), now) {
                due.push((crate::util::epoch_ms(&text(&eater, "updated_at")), meal_id));
            }
        }
    }
    due.sort();
    let mut chosen: Vec<String> = vec![];
    for (_, meal_id) in due {
        if chosen.len() < SWEEP_CHECKS && !chosen.contains(&meal_id) {
            chosen.push(meal_id);
        }
    }
    if chosen.is_empty() {
        return Ok(());
    }
    // The touch starts the next wait and moves these meals behind the others.
    let queued = and(vec![
        Filter::eq("safety", "pending"),
        in_list("meal_id", &chosen),
    ]);
    store::update(host, EATERS, queued, vec![])?;
    queue_checks(host, &chosen)
}
