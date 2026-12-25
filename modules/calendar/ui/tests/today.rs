//! Saved-record parity: proposed placement takes priority, removal retains the actual time.
use moss_calendar_ui::today_model::{gaps, items, next_start, phase, Phase};
use serde_json::json;

#[test]
fn fresh_accounts_use_the_calendar_timezone_fallback() {
    use moss_calendar_ui::today_model::display_zone;
    assert_eq!(
        display_zone(&json!({"timezone":null})),
        chrono_tz::America::Los_Angeles
    );
    assert_eq!(
        display_zone(&json!({"timezone":"Europe/London"})),
        chrono_tz::Europe::London
    );
}

#[test]
fn saved_proposals_and_actual_blocks_keep_the_typescript_labels_and_order() {
    let saved = json!({"plan":{"eveningIntent":null,"blocks":[
        {"id":"actual","kind":"focus","position":0,"taskId":"a","title":"Old title","actualPlacement":{"startsAt":"2030-05-26T19:00:00Z","durationMinutes":30},"pendingChange":null},
        {"id":"new","kind":"prep","position":1,"taskId":"b","title":"Saved title","actualPlacement":null,"pendingChange":{"kind":"add","startsAt":"2030-05-26T18:00:00Z","durationMinutes":45}},
        {"id":"removed","kind":"focus","position":2,"taskId":null,"title":"Still on calendar","actualPlacement":{"startsAt":"2030-05-26T20:00:00Z","durationMinutes":15},"pendingChange":{"kind":"remove"}},
        {"id":"untimed","kind":"unscheduled","position":3,"taskId":"c","title":"Unscheduled work","actualPlacement":null,"pendingChange":null}
    ]},"tasks":[{"id":"a","title":"Current task title","status":"todo"}],"unavailableTaskIds":["b"]});
    let result = items(
        &saved,
        &json!({"events":[]}),
        "2030-05-26".parse().unwrap(),
        chrono_tz::UTC,
        false,
    );
    assert_eq!(
        result.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        [
            "block:new",
            "block:actual",
            "block:removed",
            "block:untimed"
        ]
    );
    assert!(result[0].first_proposal);
    assert!(result[0].unavailable);
    assert_eq!(result[0].title, "Saved title");
    assert!(result[1].flexible);
    assert_eq!(result[1].title, "Current task title");
    assert_eq!(result[1].label, "On the calendar");
    assert_eq!(result[2].label, "Change pending");
    assert_eq!(result[2].placement_label, "Keep on calendar");
    assert!(result[2].start.is_some());
    assert_eq!(result[3].label, "Proposed, not on the calendar yet");
    assert_eq!(result[3].placement_label, "Keep proposed");
}

#[test]
fn completed_task_and_pending_move_are_never_first_proposals_or_flexible() {
    for (status, expected) in [("done", "completed"), ("todo", "pending")] {
        let saved = json!({"plan":{"blocks":[{"id":"a","kind":"focus","taskId":"t","actualPlacement":{"startsAt":"2030-05-26T18:00:00Z","durationMinutes":30},"pendingChange":{"kind":"move","startsAt":"2030-05-26T20:00:00Z","durationMinutes":45}}]},"tasks":[{"id":"t","title":"Task","status":status}]});
        let result = items(
            &saved,
            &json!({"events":[]}),
            "2030-05-26".parse().unwrap(),
            chrono_tz::UTC,
            false,
        );
        assert_eq!(result[0].state, expected);
        assert_eq!(result[0].minutes, Some(45));
        assert!(!result[0].first_proposal);
        assert!(!result[0].flexible);
    }
}

#[test]
fn a_row_is_past_now_or_next_by_the_clock() {
    let at = |start, end| phase(Some(start), end, Some(50), 30);
    assert_eq!(at(10, Some(20)), Phase::Past);
    assert_eq!(at(10, Some(30)), Phase::Past);
    assert_eq!(at(30, Some(40)), Phase::Now);
    assert_eq!(at(50, Some(60)), Phase::Next);
    assert_eq!(at(70, Some(80)), Phase::Later);
    assert_eq!(phase(None, None, None, 30), Phase::Later);
}

#[test]
fn overlapping_calendar_events_do_not_invent_gaps_and_filter_by_account_day() {
    let events = json!({"events":[
        {"id":"long","title":"Workshop","startsAt":"2030-05-27T00:00:00Z","endsAt":"2030-05-27T03:00:00Z"},
        {"id":"short","title":"Check in","startsAt":"2030-05-27T01:00:00Z","endsAt":"2030-05-27T01:30:00Z"},
        {"id":"later","title":"Wrap up","startsAt":"2030-05-27T04:00:00Z","endsAt":"2030-05-27T04:15:00Z"},
        {"id":"tomorrow","title":"Tomorrow","startsAt":"2030-05-27T17:00:00Z","endsAt":"2030-05-27T18:00:00Z"}
    ]});
    let result = items(
        &json!({"plan":null}),
        &events,
        "2030-05-26".parse().unwrap(),
        chrono_tz::America::Los_Angeles,
        false,
    );
    assert_eq!(result.len(), 3);
    let (rows, closing) = gaps(&result);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].after, "event:short");
    assert_eq!(rows[0].label, "Open time");
    assert_eq!(closing, result[2].end);
}

#[test]
fn all_day_events_lead_their_own_dates_and_leave_the_clock_alone() {
    let events = json!({"events":[
        {"id":"call","title":"Call","startsAt":"2030-05-26T17:00:00Z","endsAt":"2030-05-26T18:00:00Z"},
        {"id":"trip","title":"Trip","allDay":true,"startsAt":"2030-05-25T00:00:00Z","endsAt":"2030-05-28T00:00:00Z"},
        {"id":"holiday","title":"Holiday","allDay":true,"startsAt":"2030-05-26T00:00:00Z","endsAt":"2030-05-27T00:00:00Z"},
        {"id":"yesterday","title":"Yesterday","allDay":true,"startsAt":"2030-05-25T00:00:00Z","endsAt":"2030-05-26T00:00:00Z"},
        {"id":"tomorrow","title":"Tomorrow","allDay":true,"startsAt":"2030-05-27T00:00:00Z","endsAt":"2030-05-28T00:00:00Z"}
    ]});
    let result = items(
        &json!({"plan":null}),
        &events,
        "2030-05-26".parse().unwrap(),
        chrono_tz::America::Los_Angeles,
        false,
    );
    let titles = result.iter().map(|i| i.title.as_str()).collect::<Vec<_>>();
    assert_eq!(titles, ["Trip", "Holiday", "Call"]);
    assert!(result[..2].iter().all(|i| i.all_day && i.start.is_none()));
    assert_eq!(gaps(&result), (vec![], result[2].end));
    assert_eq!(next_start(&result, 0), result[2].start);
}
