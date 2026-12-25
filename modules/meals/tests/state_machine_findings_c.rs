//! JS-785 audit proofs. Each ignored test states the wanted behaviour and fails today.
mod common;
use common::{Fake, A};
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
#[ignore = "JS-785: F-16-3 asking for swap ideas drops a waiting safety check for good"]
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
#[ignore = "JS-785: F-16-4 a new Never serve entry leaves planned meals marked as checked"]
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
