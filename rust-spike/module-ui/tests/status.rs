use leptos::prelude::*;
use moss_module_ui::{
    ActionFailure, ActionProgress, ActionState, ActionStatus, ActionStore, StepState,
    StoredActionStatus, Toasts,
};

fn render(state: ActionState) -> String {
    let retry = Callback::new(|_: ()| {});
    let check = Callback::new(|_: ()| {});
    view! {<ActionStatus state=Signal::stored(state) on_retry=retry on_check=check/>}.to_html()
}

#[test]
fn every_state_renders_the_shared_status_line() {
    let owner = Owner::new();
    owner.with(|| {
        assert!(!render(ActionState::Idle).contains("jds-action-status"));

        let html = render(ActionState::Working("Saving".into()));
        assert!(html.contains("jds-action-status jds-action-status--working"));
        assert!(html.contains("role=\"status\""));
        assert!(html.contains("Saving"));

        let html = render(ActionState::Done {
            text: "Calendar on for everyone".into(),
            settled: "Saved".into(),
            time: "11:02".into(),
        });
        assert!(html.contains("jds-action-status--done"));
        assert!(html.contains("Calendar on for everyone"));
        assert!(!html.contains("Try again"));

        let html = render(ActionState::Settled {
            text: "Saved".into(),
            time: "11:02".into(),
        });
        assert!(html.contains("jds-action-status--settled"));
        assert!(html.contains("jds-action-status__time"));
        assert!(html.contains("11:02"));

        let html = render(ActionState::Failed {
            text: "Couldn't change Calendar. The server is restarting.".into(),
            retry: true,
        });
        assert!(html.contains("jds-action-status--failed"));
        assert!(html.contains("role=\"alert\""));
        assert!(html.contains("The server is restarting."));
        assert!(html.contains(">Try again<"));

        let html = render(ActionState::Failed {
            text: "Not allowed".into(),
            retry: false,
        });
        assert!(!html.contains(">Try again<"));

        let html = render(ActionState::Unknown);
        assert!(html.contains("jds-action-status--unknown"));
        assert!(html.contains("Couldn't confirm"));
        assert!(html.contains(">Check again<"));
    });
}

#[test]
fn progress_shows_bar_and_steps() {
    let owner = Owner::new();
    owner.with(|| {
        let html = view! {
            <ActionProgress
                label="Copying 12 of 40 backups"
                percent=Signal::stored(Some(30u8))
                steps=Signal::stored(vec![
                    ("Copy backups".to_owned(), StepState::Done),
                    ("Check copies".to_owned(), StepState::Now),
                    ("Switch folder".to_owned(), StepState::Next),
                ])/>
        }
        .to_html();
        assert!(html.contains("role=\"progressbar\""));
        assert!(html.contains("aria-valuenow=\"30\""));
        assert!(html.contains("Copying 12 of 40 backups"));
        assert!(html.contains("jds-steps__item--done"));
        assert!(html.contains("jds-steps__item--now"));
        assert!(html.contains("jds-steps__item--next"));
    });
}

#[test]
fn store_outcomes_show_at_the_control_while_it_is_on_screen() {
    let owner = Owner::new();
    owner.with(|| {
        let store = ActionStore::provide();
        let _ = view! {<StoredActionStatus key="module:calendar:everyone"/>}.to_html();
        let key = "module:calendar:everyone";

        store.working(key, "Saving");
        assert!(store.is_busy(key));

        store.finish(
            key,
            Ok("Calendar on for everyone".into()),
            "Saved",
            true,
            "Calendar",
        );
        assert!(!store.is_busy(key));
        assert!(matches!(
            store.state(key).get_untracked(),
            ActionState::Done { .. }
        ));
        assert!(
            store.toasts().get_untracked().is_empty(),
            "no toast while the line is shown"
        );

        store.finish(
            key,
            Err(ActionFailure::Refused("The server is restarting.".into())),
            "Saved",
            true,
            "Calendar",
        );
        assert_eq!(
            store.state(key).get_untracked(),
            ActionState::Failed {
                text: "The server is restarting.".into(),
                retry: true
            }
        );

        store.finish(
            key,
            Err(ActionFailure::Unconfirmed),
            "Saved",
            true,
            "Calendar",
        );
        assert_eq!(store.state(key).get_untracked(), ActionState::Unknown);
        assert!(store.toasts().get_untracked().is_empty());
    });
}

#[test]
fn done_settles_into_a_stamp_unless_a_newer_change_replaced_it() {
    let owner = Owner::new();
    owner.with(|| {
        let store = ActionStore::new();
        let done = |time: &str| ActionState::Done {
            text: "Quiet time on".into(),
            settled: "Saved".into(),
            time: time.into(),
        };
        let first = store.set("policy", done("11:02"));
        store.settle("policy", first);
        assert_eq!(
            store.state("policy").get_untracked(),
            ActionState::Settled {
                text: "Saved".into(),
                time: "11:02".into()
            }
        );

        let stale = store.set("policy", done("11:03"));
        store.working("policy", "Saving");
        store.settle("policy", stale);
        assert_eq!(
            store.state("policy").get_untracked(),
            ActionState::Working("Saving".into())
        );
    });
}

#[test]
fn a_result_for_a_place_no_longer_on_screen_arrives_as_a_toast() {
    let owner = Owner::new();
    owner.with(|| {
        let store = ActionStore::provide();
        store.finish(
            "module:news:pin",
            Ok("Pinned to 1.4.0".into()),
            "Saved",
            true,
            "News",
        );
        store.finish(
            "module:sports:pin",
            Err(ActionFailure::Refused("Pin refused".into())),
            "Saved",
            true,
            "Sports",
        );
        let toasts = store.toasts().get_untracked();
        assert_eq!(toasts.len(), 2);
        assert_eq!(
            (toasts[0].failed, toasts[0].title.as_str()),
            (false, "News")
        );
        assert_eq!(
            (toasts[1].failed, toasts[1].title.as_str()),
            (true, "Sports")
        );

        let html = view! {<Toasts/>}.to_html();
        assert!(html.contains("jds-toasts"));
        assert!(html.contains("jds-toast jds-toast--ready"));
        assert!(html.contains("jds-toast jds-toast--error"));
        assert!(html.contains("Pinned to 1.4.0"));

        store.dismiss(toasts[0].id);
        assert_eq!(store.toasts().get_untracked().len(), 1);
    });
}
