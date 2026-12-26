use leptos::prelude::*;
use moss_people_ui::PeopleSettings;
#[test]
fn first_render_exposes_accessible_loading_and_disabled_note_writes() {
    any_spawner::Executor::init_futures_executor().expect("native render executor");
    let owner = Owner::new();
    let html = owner.with(|| view! {<PeopleSettings/>}.to_html());
    for text in [
        "People notes",
        "Notes folder",
        "Loading suggested matches",
        "Loading your people",
        "Suggest note updates",
    ] {
        assert!(html.contains(text), "Missing {text}: {html}");
    }
    assert!(html.contains("disabled"));
    assert!(
        !html.contains("Add a person"),
        "Adding someone waits for a notes folder"
    );
    assert!(
        !html.contains("No people yet"),
        "A loading read must not pretend it found no people"
    );
}
