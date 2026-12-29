//! When the Safety check of a planned meal runs again, and which verdicts it may save.
mod common;
use common::{Fake, A, B};
use moss_meals_module::md5::uuid_of;
use serde_json::{json, Value};

const PLAN: &str = "00000000-0000-4000-8000-00000000f001";
const DAY: &str = "00000000-0000-4000-8000-00000000f002";
const MEAL: &str = "00000000-0000-4000-8000-00000000f003";
const RECIPE: &str = "00000000-0000-4000-8000-00000000f004";
const KITCHEN: &str = "00000000-0000-4000-8000-00000000f005";
const EATERS: &str = "app.meals_planned_meal_eaters";

fn me() -> String {
    uuid_of(&format!("meals.self:{A}"))
}

/// One ready rice and eggs dinner that already passed the safety check.
fn dinner() -> Fake {
    let f = Fake::new();
    f.as_actor(A);
    f.ok("meals.kitchen.get", json!({}));
    f.seed("app.meals_plans", A, json!({"plan_id":PLAN,"kitchen_id":KITCHEN,"start_date":"2026-11-09","pantry_mode":"ignore","state":"active","allow_repeats":false,"request_text":null}));
    f.seed("app.meals_plan_days", A, json!({"day_id":DAY,"plan_id":PLAN,"day_date":"2026-11-09","status":"ready","generation":1,"cook_time_limit_minutes":null,"sharing_overrides":{}}));
    f.seed("app.meals_planned_meals", A, json!({"kitchen_id":KITCHEN,"meal_id":MEAL,"day_id":DAY,"slot_position":0,"slot_name":"dinner","kind":"recipe","sharing":"shared","status":"ready","recipe_id":RECIPE,"servings_override":null,"cooked_at":null,"locked":false,"job_generation":0,"generation":1,"attempts":0,"one_off_for":null,"favourite_of":null,"plain_text":null,"failure_reason":null,"quick_max_minutes":null}));
    f.seed(EATERS, A, json!({"kitchen_id":KITCHEN,"meal_id":MEAL,"member_id":me(),"portion":1,"estimated_kcal":null,"safety":"pass","safety_reason":null}));
    f.seed("app.meals_recipes", A, json!({"recipe_id":RECIPE,"kitchen_id":KITCHEN,"title":"Rice and eggs","title_key":"rice and eggs","base_servings":2,"cook_minutes":30,"kcal_per_serving":null,"steps":["Cook it"]}));
    f.seed("app.meals_recipe_ingredients", A, json!({"recipe_id":RECIPE,"position":0,"original_text":"eggs","name":"eggs","quantity":2,"unit":null,"store_section":"dairy","check_label":false}));
    f
}

fn passing() -> String {
    json!({"eaters":[{"eater":1,"verdict":"pass","reason":null}]}).to_string()
}

fn safety(f: &Fake) -> Vec<Value> {
    f.rows(EATERS).iter().map(|e| e["safety"].clone()).collect()
}

fn run_queued(f: &Fake) {
    let jobs = f.queued.borrow().clone();
    for (queue, parameters, _) in jobs {
        let payload = json!({"queue":queue,"parameters":parameters}).to_string();
        // A provider error ends a job early, which is not what these tests are about.
        let _ = moss_meals_module::handle(f, "job", &payload);
    }
}

#[test]
fn a_waiting_safety_check_survives_a_request_for_swap_ideas() {
    let f = dinner();
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me()]}),
    );
    assert_eq!(safety(&f), ["pending"]);
    f.ok(
        "meals.meal.swap",
        json!({"mealId":MEAL,"action":"request_choices"}),
    );
    let modes: Vec<Value> = f
        .queued
        .borrow()
        .iter()
        .map(|(_, p, _)| p["mode"].clone())
        .collect();
    assert_eq!(modes, ["safety-recheck", "swap-choices"]);

    // The check itself passes. The swap ideas then fail, and no other job is left.
    f.model.borrow_mut().push_back(Ok(passing()));
    run_queued(&f);
    assert_eq!(f.queued.borrow().len(), 2);
    assert_eq!(safety(&f), ["pass"]);
}

#[test]
fn a_new_never_serve_entry_reopens_the_check_of_planned_meals() {
    let f = dinner();
    assert_eq!(safety(&f), ["pass"]);
    f.ok(
        "meals.household.save",
        json!({"memberId":me(),"restrictions":["eggs"]}),
    );
    run_queued(&f);
    assert_ne!(safety(&f), ["pass"], "the meal holds eggs");
}

/// Runs one queued job at a time until none is left, as the worker does.
fn drain(f: &Fake) {
    for _ in 0..20 {
        let jobs = std::mem::take(&mut *f.queued.borrow_mut());
        if jobs.is_empty() {
            return;
        }
        for (queue, parameters, _) in jobs {
            let payload = json!({"queue":queue,"parameters":parameters}).to_string();
            let _ = moss_meals_module::handle(f, "job", &payload);
        }
    }
    panic!("the jobs never stopped queueing more jobs");
}

/// Moves the clock on and runs every repeating job once, as the scheduler does.
fn later(f: &Fake, minutes: i64) {
    f.now_ms.set(f.now_ms.get() + minutes * 60_000);
    let schedules = f.schedules.borrow().clone();
    for (queue, _, parameters) in schedules {
        let payload = json!({"queue":queue,"parameters":parameters}).to_string();
        moss_meals_module::handle(f, "job", &payload).expect("a repeating job");
    }
}

#[test]
fn a_check_that_failed_on_every_try_is_picked_up_later() {
    let f = dinner();
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me()]}),
    );
    // The first run and its three retries find no model.
    for _ in 0..4 {
        run_queued(&f);
    }
    f.queued.borrow_mut().clear();
    assert_eq!(safety(&f), ["pending"]);

    later(&f, 30);
    f.model.borrow_mut().push_back(Ok(passing()));
    drain(&f);
    assert_eq!(safety(&f), ["pass"]);
}

const MEALS: &str = "app.meals_planned_meals";
const CHOICES: &str = "app.meals_swap_choices";

fn answer(f: &Fake, text: String) {
    f.model.borrow_mut().push_back(Ok(text));
}

/// Two eaters who both pass.
fn both_passing() -> String {
    json!({"eaters":[{"eater":1,"verdict":"pass","reason":null},{"eater":2,"verdict":"pass","reason":null}]})
        .to_string()
}

fn soup(title: &str) -> String {
    json!({"title":title,"cookMinutes":20,"baseServings":2,"steps":["Cook"],
      "ingredients":[{"originalText":"lentils","name":"lentils","quantity":1,"unit":null,"section":"pantry","checkLabel":false}]})
    .to_string()
}

fn estimate() -> String {
    json!({"outcome":"estimated","items":[{"label":"Recipe","portionNote":null,"caloriesKcal":400,"proteinG":10,
        "carbohydratesG":20,"fatG":5,"fiberG":2,"sugarG":3,"sodiumMg":null}],"missingDetails":null,
        "clarificationQuestion":null})
    .to_string()
}

fn save_list(f: &Fake, member: &str, list: Value) {
    f.ok(
        "meals.household.save",
        json!({"memberId":member,"restrictions":list}),
    );
}

/// The list of the self member changes while the next model call runs.
fn list_changes_during_the_model_call(f: &Fake, list: Value) {
    *f.during_model.borrow_mut() = Some(Box::new(move |f| save_list(f, &me(), list)));
}

fn model_calls(f: &Fake) -> usize {
    f.calls.borrow().iter().filter(|c| c.0 == "ai").count()
}

fn meal(f: &Fake) -> Value {
    f.rows(MEALS)
        .into_iter()
        .find(|m| m["meal_id"] == MEAL)
        .unwrap()
}

fn set_meal(f: &Fake, column: &str, value: Value) {
    for m in f.tables.borrow_mut().get_mut(MEALS).unwrap() {
        m[column] = value.clone();
    }
}

fn safety_of(f: &Fake, member: &str) -> Value {
    f.rows(EATERS)
        .into_iter()
        .find(|e| e["member_id"] == member)
        .expect("an eater row")["safety"]
        .clone()
}

/// Adds Sam to the household and to the dinner. Both eaters start as passed.
fn with_sam(f: &Fake) -> String {
    let saved = f.ok("meals.household.save", json!({"name":"Sam"}));
    let sam = f
        .rows("app.meals_household_members")
        .iter()
        .find(|m| m["name"] == "Sam")
        .unwrap_or_else(|| panic!("{saved}"))["member_id"]
        .as_str()
        .unwrap()
        .to_owned();
    f.seed(EATERS, A, json!({"kitchen_id":KITCHEN,"meal_id":MEAL,"member_id":sam,"portion":1,"estimated_kcal":null,"safety":"pass","safety_reason":null}));
    sam
}

#[test]
fn a_new_entry_that_the_meal_breaks_ends_as_a_failed_check() {
    let f = dinner();
    save_list(&f, &me(), json!(["eggs"]));
    assert_eq!(safety(&f), ["pending"]);
    drain(&f);
    assert_eq!(safety(&f), ["fail"]);
    assert!(f.rows(EATERS)[0]["safety_reason"].is_string());
    // Taking the entry away makes the meal safe again.
    save_list(&f, &me(), json!([]));
    assert_eq!(safety(&f), ["pending"]);
    assert!(f.rows(EATERS)[0]["safety_reason"].is_null());
    answer(&f, passing());
    drain(&f);
    assert_eq!(safety(&f), ["pass"]);
}

#[test]
fn a_new_entry_that_the_meal_respects_ends_as_a_passed_check() {
    let f = dinner();
    save_list(&f, &me(), json!(["peanuts"]));
    assert_eq!(safety(&f), ["pending"]);
    answer(&f, passing());
    drain(&f);
    assert_eq!(safety(&f), ["pass"]);
}

#[test]
fn saving_the_same_list_or_another_field_checks_nothing_again() {
    let f = dinner();
    save_list(&f, &me(), json!([]));
    f.ok(
        "meals.household.save",
        json!({"memberId":me(),"preferences":["rice"]}),
    );
    assert_eq!(safety(&f), ["pass"]);
    assert!(f.queued.borrow().is_empty());
}

#[test]
fn a_list_change_reopens_only_that_person_and_never_a_cooked_meal() {
    let f = dinner();
    let sam = with_sam(&f);
    save_list(&f, &sam, json!(["peanuts"]));
    assert_eq!(safety_of(&f, &sam), "pending");
    assert_eq!(safety_of(&f, &me()), "pass");

    let f = dinner();
    set_meal(&f, "cooked_at", json!("2026-11-06T20:00:00.000Z"));
    save_list(&f, &me(), json!(["eggs"]));
    assert_eq!(safety(&f), ["pass"]);
    assert!(f.queued.borrow().is_empty());
}

#[test]
fn a_list_change_leaves_another_account_alone() {
    let f = dinner();
    f.as_actor(B);
    f.ok("meals.kitchen.get", json!({}));
    let theirs = uuid_of(&format!("meals.self:{B}"));
    save_list(&f, &theirs, json!(["eggs"]));
    assert_eq!(safety(&f), ["pass"]);
    assert!(f.queued.borrow().is_empty());
}

#[test]
fn an_eater_who_fails_the_rule_does_not_hide_the_verdict_on_another() {
    let f = dinner();
    let sam = with_sam(&f);
    save_list(&f, &sam, json!(["eggs"]));
    save_list(&f, &me(), json!(["shellfish"]));
    f.queued.borrow_mut().truncate(1);
    // The model sees only the eater whom the rule let through.
    answer(
        &f,
        json!({"eaters":[{"eater":1,"verdict":"fail","reason":"May hold shellfish"}]}).to_string(),
    );
    drain(&f);
    assert_eq!(safety_of(&f, &sam), "fail");
    assert_eq!(safety_of(&f, &me()), "fail");
}

#[test]
fn a_list_change_while_a_day_is_written_checks_the_new_meal_again() {
    let f = dinner();
    set_meal(&f, "status", json!("pending"));
    set_meal(&f, "recipe_id", Value::Null);
    f.tables
        .borrow_mut()
        .get_mut("app.meals_plan_days")
        .unwrap()[0]["status"] = json!("pending");
    answer(&f, soup("Lentil soup"));
    answer(&f, passing());
    list_changes_during_the_model_call(&f, json!(["lentils"]));
    let day =
        json!({"queue":"meals-plan-day","parameters":{"plan-id":PLAN,"day-id":DAY,"generation":1}});
    moss_meals_module::handle(&f, "job", &day.to_string()).unwrap();
    assert_eq!(meal(&f)["status"], "ready");
    assert_eq!(safety(&f), ["pending"]);
    drain(&f);
    assert_eq!(safety(&f), ["fail"]);
}

#[test]
fn a_list_change_during_a_quick_swap_checks_the_new_meal_again() {
    let f = dinner();
    f.ok(
        "meals.meal.swap",
        json!({"mealId":MEAL,"action":"quick","maxMinutes":30}),
    );
    answer(&f, soup("Lentil soup"));
    answer(&f, passing());
    answer(&f, estimate());
    list_changes_during_the_model_call(&f, json!(["lentils"]));
    let (queue, params, _) = f.queued.borrow_mut().remove(0);
    let payload = json!({"queue":queue,"parameters":params}).to_string();
    moss_meals_module::handle(&f, "job", &payload).unwrap();
    assert_ne!(meal(&f)["recipe_id"], RECIPE);
    assert_eq!(safety(&f), ["pending"]);
    drain(&f);
    assert_eq!(safety(&f), ["fail"]);
}

#[test]
fn a_list_change_while_a_favourite_is_placed_checks_the_meal_again() {
    let f = dinner();
    f.ok(
        "meals.favourites.edit",
        json!({"action":"add","memberId":me(),"recipeId":RECIPE}),
    );
    answer(&f, passing());
    list_changes_during_the_model_call(&f, json!(["eggs"]));
    f.ok(
        "meals.favourites.edit",
        json!({"action":"place","memberId":me(),"recipeId":RECIPE,"mealId":MEAL}),
    );
    assert_eq!(safety(&f), ["pending"]);
    drain(&f);
    assert_eq!(safety(&f), ["fail"]);
}

fn ready_choices(f: &Fake) -> usize {
    f.rows(CHOICES)
        .iter()
        .filter(|c| c["status"] == "ready")
        .count()
}

/// Asks for swap ideas and answers for all three. The caller runs the job.
fn ask_for_ideas(f: &Fake) {
    f.ok(
        "meals.meal.swap",
        json!({"mealId":MEAL,"action":"request_choices"}),
    );
    for title in ["Lentil soup", "Bean chili", "Veg curry"] {
        answer(f, soup(title));
        answer(f, passing());
        answer(f, estimate());
    }
}

#[test]
fn swap_ideas_checked_for_an_old_list_or_old_eaters_are_dropped() {
    let f = dinner();
    ask_for_ideas(&f);
    drain(&f);
    assert_eq!(ready_choices(&f), 3);
    save_list(&f, &me(), json!(["lentils"]));
    assert_eq!(ready_choices(&f), 0);

    let f = dinner();
    ask_for_ideas(&f);
    drain(&f);
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me()]}),
    );
    assert_eq!(ready_choices(&f), 0);

    // The list changes while the ideas are being written.
    let f = dinner();
    ask_for_ideas(&f);
    list_changes_during_the_model_call(&f, json!(["lentils"]));
    let (queue, params, _) = f.queued.borrow_mut().remove(0);
    let payload = json!({"queue":queue,"parameters":params}).to_string();
    moss_meals_module::handle(&f, "job", &payload).unwrap();
    assert_eq!(ready_choices(&f), 0);
}

#[test]
fn splitting_a_meal_that_waits_for_its_check_checks_every_copy() {
    let f = dinner();
    let sam = with_sam(&f);
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me(), sam]}),
    );
    f.ok(
        "meals.day.edit",
        json!({"action":"set_sharing","dayId":DAY,"slotName":"dinner","sharing":"solo"}),
    );
    assert_eq!(f.rows(MEALS).len(), 2);
    assert!(safety(&f).iter().all(|s| s == "pending"));
    answer(&f, passing());
    answer(&f, passing());
    drain(&f);
    assert_eq!(safety(&f), ["pass", "pass"]);
}

#[test]
fn a_meal_that_is_uncooked_again_is_checked_against_the_new_list() {
    let f = dinner();
    let done = f.ok("meals.meal.cooked", json!({"mealId":MEAL}));
    f.now_ms.set(f.now_ms.get() + 60_000);
    save_list(&f, &me(), json!(["eggs"]));
    assert_eq!(safety(&f), ["pass"]);
    f.ok(
        "meals.undo",
        json!({"actionId":done["undo"]["actionId"].clone()}),
    );
    assert!(meal(&f)["cooked_at"].is_null());
    assert_eq!(safety(&f), ["pending"]);
    drain(&f);
    assert_eq!(safety(&f), ["fail"]);
}

#[test]
fn the_repeating_job_leaves_new_and_cooked_meals_alone_and_calls_no_model() {
    let f = dinner();
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me()]}),
    );
    f.queued.borrow_mut().clear();
    later(&f, 5);
    assert!(f.queued.borrow().is_empty(), "its own job may still run");
    later(&f, 10);
    assert_eq!(f.queued.borrow().len(), 1);
    assert_eq!(model_calls(&f), 0);
    f.queued.borrow_mut().clear();
    set_meal(&f, "cooked_at", json!("2026-11-06T20:00:00.000Z"));
    later(&f, 30);
    assert!(f.queued.borrow().is_empty());
}

#[test]
fn a_second_check_of_a_settled_meal_calls_no_model() {
    let f = dinner();
    save_list(&f, &me(), json!(["peanuts"]));
    let job = f.queued.borrow()[0].clone();
    answer(&f, passing());
    drain(&f);
    let before = model_calls(&f);
    f.queued.borrow_mut().push(job);
    drain(&f);
    assert_eq!(model_calls(&f), before);
    assert_eq!(safety(&f), ["pass"]);
}

#[test]
fn both_eaters_settle_in_one_check() {
    let f = dinner();
    let sam = with_sam(&f);
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me(), sam]}),
    );
    answer(&f, both_passing());
    drain(&f);
    assert_eq!(safety(&f), ["pass", "pass"]);
    assert_eq!(model_calls(&f), 1);
}

#[test]
fn someone_who_joins_while_a_favourite_is_placed_is_checked_for_the_new_recipe() {
    let f = dinner();
    let sam = with_sam(&f);
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me()]}),
    );
    f.queued.borrow_mut().clear();
    const OTHER: &str = "00000000-0000-4000-8000-00000000f006";
    f.seed("app.meals_recipes", A, json!({"recipe_id":OTHER,"kitchen_id":KITCHEN,"title":"Lentil soup","title_key":"lentil soup","base_servings":2,"cook_minutes":30,"kcal_per_serving":300,"steps":["Cook it"]}));
    f.ok(
        "meals.favourites.edit",
        json!({"action":"add","memberId":me(),"recipeId":OTHER}),
    );
    answer(&f, passing());
    let joined = sam.clone();
    // Sam joins and passes for the old recipe before the favourite lands.
    *f.during_model.borrow_mut() = Some(Box::new(move |f| {
        f.ok(
            "meals.meal.edit",
            json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me(), joined]}),
        );
        f.queued.borrow_mut().clear();
        for e in f.tables.borrow_mut().get_mut(EATERS).unwrap() {
            e["safety"] = json!("pass");
        }
    }));
    f.ok(
        "meals.favourites.edit",
        json!({"action":"place","memberId":me(),"recipeId":OTHER,"mealId":MEAL}),
    );
    assert_eq!(meal(&f)["recipe_id"], OTHER);
    assert_eq!(safety_of(&f, &me()), "pass");
    assert_eq!(safety_of(&f, &sam), "pending");
    assert_eq!(f.queued.borrow().len(), 1);
    answer(&f, passing());
    drain(&f);
    assert_eq!(safety_of(&f, &sam), "pass");
}

#[test]
fn a_recipe_replaced_while_its_check_runs_is_checked_again() {
    let f = dinner();
    save_list(&f, &me(), json!(["peanuts"]));
    let (queue, params, _) = f.queued.borrow_mut().remove(0);
    answer(&f, passing());
    *f.during_model.borrow_mut() = Some(Box::new(|f| {
        set_meal(
            f,
            "recipe_id",
            json!("00000000-0000-4000-8000-00000000f006"),
        )
    }));
    let payload = json!({"queue":queue,"parameters":params}).to_string();
    moss_meals_module::handle(&f, "job", &payload).unwrap();
    assert_eq!(safety(&f), ["pending"]);
    assert_eq!(f.queued.borrow().len(), 1);
}

#[test]
fn a_check_that_keeps_failing_runs_less_and_less_often() {
    let f = dinner();
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me()]}),
    );
    let mut tries = vec![];
    // Two days of the repeating job, with no model at all.
    for quarter in 1..=2 * 24 * 4 {
        f.queued.borrow_mut().clear();
        later(&f, 15);
        if !f.queued.borrow().is_empty() {
            tries.push(quarter * 15);
        }
        run_queued(&f);
    }
    assert_eq!(tries[..6], [15, 30, 60, 120, 240, 480]);
    assert!(tries.windows(2).skip(5).all(|w| w[1] - w[0] == 360));
    assert_eq!(safety(&f), ["pending"]);
}

#[test]
fn meals_that_keep_failing_do_not_hold_back_the_others() {
    let f = dinner();
    let ids: Vec<String> = (0..60)
        .map(|n| format!("00000000-0000-4000-8000-0000000a{n:04}"))
        .collect();
    let plain = meal(&f);
    for id in &ids {
        let mut row = plain.clone();
        row["meal_id"] = json!(id);
        f.seed(MEALS, A, row);
        f.seed(EATERS, A, json!({"kitchen_id":KITCHEN,"meal_id":id,"member_id":me(),"portion":1,"estimated_kcal":null,"safety":"pending","safety_reason":null,"updated_at":"2026-11-01T00:00:00.000Z"}));
    }
    save_list(&f, &me(), json!(["peanuts"]));
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..2 {
        f.queued.borrow_mut().clear();
        later(&f, 15);
        assert!(f.queued.borrow().len() <= 50);
        seen.extend(
            f.queued
                .borrow()
                .iter()
                .map(|(_, p, _)| p["meal-id"].as_str().unwrap().to_owned()),
        );
    }
    assert_eq!(seen.len(), 61);
}

#[test]
fn the_repeating_job_leaves_old_plans_alone() {
    let f = dinner();
    save_list(&f, &me(), json!(["peanuts"]));
    f.queued.borrow_mut().clear();
    // A newer plan is on the screen, and the old one is out of reach.
    f.seed("app.meals_plans", A, json!({"plan_id":KITCHEN,"kitchen_id":KITCHEN,"start_date":"2026-12-20","pantry_mode":"ignore","state":"active","allow_repeats":false,"request_text":null}));
    f.seed("app.meals_plan_days", A, json!({"day_id":RECIPE,"plan_id":KITCHEN,"day_date":"2026-12-20","status":"ready","generation":1,"cook_time_limit_minutes":null,"sharing_overrides":{}}));
    later(&f, 60 * 24 * 42);
    assert!(f.queued.borrow().is_empty());
}

#[test]
fn a_list_change_reaches_every_meal_of_a_very_large_plan() {
    let f = dinner();
    let plain = meal(&f);
    for n in 0..1100 {
        let id = format!("00000000-0000-4000-8000-0000000b{n:04}");
        let mut row = plain.clone();
        row["meal_id"] = json!(id);
        f.seed(MEALS, A, row);
        f.seed(EATERS, A, json!({"kitchen_id":KITCHEN,"meal_id":id,"member_id":me(),"portion":1,"estimated_kcal":null,"safety":"pass","safety_reason":null}));
    }
    save_list(&f, &me(), json!(["eggs"]));
    assert!(safety(&f).iter().all(|s| s == "pending"));
}

#[test]
fn a_failed_meal_that_kept_its_recipe_is_rechecked_and_swept() {
    let f = dinner();
    set_meal(&f, "status", json!("failed"));
    save_list(&f, &me(), json!(["eggs"]));
    assert_eq!(safety(&f), ["pending"]);
    assert_eq!(f.queued.borrow().len(), 1);
    // Drop the queued check and confirm the repeating sweep still picks it up.
    f.queued.borrow_mut().clear();
    later(&f, 15);
    assert_eq!(f.queued.borrow().len(), 1);
    drain(&f);
    assert_eq!(safety(&f), ["fail"]);
}

#[test]
fn splitting_a_failed_pending_meal_queues_checks_for_its_copies() {
    let f = dinner();
    let sam = with_sam(&f);
    set_meal(&f, "status", json!("failed"));
    f.ok(
        "meals.meal.edit",
        json!({"mealId":MEAL,"action":"set_eaters","eaterIds":[me(), sam]}),
    );
    f.queued.borrow_mut().clear();
    f.ok(
        "meals.day.edit",
        json!({"action":"set_sharing","dayId":DAY,"slotName":"dinner","sharing":"solo"}),
    );
    assert_eq!(f.queued.borrow().len(), 1);
    assert_eq!(f.queued.borrow()[0].1["mode"], "safety-recheck");
}
