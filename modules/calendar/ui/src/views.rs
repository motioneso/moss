pub use crate::event_details::EventDetails;
use crate::model::{self, Event, Segment};
use chrono::{Datelike, NaiveDate};
use leptos::prelude::*;
use moss_module_ui::{calendar::*, Button, ButtonVariant, EmptyState};
use std::collections::BTreeMap;

#[component]
pub fn CalendarLegend(
    view: String,
    day: NaiveDate,
    today: NaiveDate,
    held: usize,
    #[prop(default = "Moss".into())] assistant_name: String,
) -> impl IntoView {
    // Use the authored Calendar swatch hooks from the shared kit; no local styling.
    (view != "month").then(|| view! {
        <div class="cal-legend">
            <span class="cal-legend__item"><span aria-hidden="true" class="cal-legend__sw cal-legend__sw--hard"></span>"Accepted"</span>
            <span class="cal-legend__item"><span aria-hidden="true" class="cal-legend__sw cal-legend__sw--hold"></span>{format!("{assistant_name} holding")}</span>
            {(view == "day" && day == today && held > 0).then(|| view! {
                <span class="cal-legend__note">{format!("{assistant_name} is holding {held} flexible block{} today.", if held == 1 {""} else {"s"})}</span>
            })}
        </div>
    })
}

#[component]
pub fn Month(
    cursor: NaiveDate,
    today: NaiveDate,
    events: BTreeMap<NaiveDate, Vec<Segment>>,
    twelve: bool,
    on_day: Callback<NaiveDate>,
    on_event: Callback<Event>,
) -> impl IntoView {
    let cells = model::month(cursor);
    let rows = cells.len() / 7;
    view! {<div class="cal-month" style=format!("min-height:{}px",42+rows*144)><div class="cal-month__head">{["Sun","Mon","Tue","Wed","Thu","Fri","Sat"].into_iter().map(|name| view!{<div class="cal-month__dow">{name}</div>}).collect_view()}</div>
    <div class="cal-month__grid" style=format!("grid-template-rows:repeat({rows},1fr)")>{cells.into_iter().map(|day| {
        let mut entries = events.get(&day).cloned().unwrap_or_default();
        entries.sort_by_key(|e| (!e.event.all_day,e.start_min));
        let extra = entries.len().saturating_sub(3);
        view! {<DayCell focus_key=day.to_string() label=day.day().to_string() month_label=if day.day()==1 {day.format("%b").to_string()}else{String::new()} today=day==today outside=day.month()!=cursor.month() on_pick=Callback::new(move |_| on_day.run(day))>
            {entries.into_iter().take(3).map(|segment| {
                let e = segment.event;
                let time = if e.all_day || !segment.first_day {String::new()} else {model::time(segment.start_min,twelve)};
                let pick = e.clone();
                view! {<MonthChip focus_key=format!("{}:{}",day,e.id) title=e.title time=time block=e.is_moss_block on_pick=Callback::new(move |_|on_event.run(pick.clone()))/>}
            }).collect_view()}
            {(extra > 0).then(||view!{<button type="button" data-cal-focus=format!("{day}:more") class="cal-mmore" on:click=move |_|on_day.run(day)>{format!("{extra} more")}</button>})}
        </DayCell>}
    }).collect_view()}</div></div>}
}

#[component]
pub fn TimeGrid(
    days: Vec<NaiveDate>,
    today: NaiveDate,
    now_min: Signal<u32>,
    events: BTreeMap<NaiveDate, Vec<Segment>>,
    twelve: bool,
    on_event: Callback<Event>,
    scroll_position: RwSignal<Option<i32>>,
) -> impl IntoView {
    let template = format!(
        "grid-template-columns:60px repeat({},minmax(144px,1fr));min-width:{}px",
        days.len(),
        if days.len() > 1 {
            60 + days.len() * 144
        } else {
            0
        }
    );
    let dense = days.len() > 3;
    let any_all = days.iter().any(|day| {
        events
            .get(day)
            .is_some_and(|e| e.iter().any(|e| e.event.all_day))
    });
    let all = events.clone();
    let headings = days.clone();
    let scroll = NodeRef::<leptos::html::Div>::new();
    #[cfg(target_arch = "wasm32")]
    Effect::new(move |_| {
        if let Some(el) = scroll.get() {
            el.set_scroll_top(model::grid_scroll_top(
                now_min.get_untracked(),
                el.client_height(),
                scroll_position.get_untracked(),
            ));
        }
    });
    view! {<div class="cal-tg">
        <div class="cal-tg__head" style=template.clone()><div class="cal-tg__corner"></div>{headings.into_iter().map(|day|view!{
            <div class=if day==today {"cal-tg__dayhd is-today"} else {"cal-tg__dayhd"}><span class="cal-tg__dow">{day.format("%a").to_string()}</span><span class="cal-tg__dnum">{day.day()}</span></div>
        }).collect_view()}</div>
        {any_all.then(||view!{<div class="cal-tg__allday" style=template.clone()><div class="cal-tg__allday-lbl">"all-day"</div>{days.iter().map(|day|view!{<div class="cal-tg__allday-cell">{all.get(day).cloned().unwrap_or_default().into_iter().filter(|s|s.event.all_day).map(|s|{let e=s.event;let pick=e.clone();view!{<AllDayChip focus_key=format!("{}:{}",day,e.id) title=e.title block=e.is_moss_block on_pick=Callback::new(move |_|on_event.run(pick.clone()))/>}}).collect_view()}</div>}).collect_view()}</div>})}
        <div class="cal-tg__scroll" node_ref=scroll on:scroll=move |_|{if let Some(el)=scroll.get(){scroll_position.set(Some(el.scroll_top()));}}><div class="cal-tg__body" style=format!("{template};height:1392px")>
            <div class="cal-tg__gutter">{(1..24).map(|h|view!{<span class="cal-tg__hr" style=format!("top:{}px",h*58)>{model::time(h*60,twelve)}</span>}).collect_view()}</div>
            {days.into_iter().map(|day|{
                let packed=model::pack(events.get(&day).map(Vec::as_slice).unwrap_or(&[]));
                view!{<div class=if day==today {"cal-tg__col is-today"} else {"cal-tg__col"}>
                    {packed.into_iter().map(|s|{
                        let width=100.0/s.columns as f64;
                        let height = ((s.end_min as f64-s.start_min as f64)*58.0/60.0).max(28.0);
                        let geometry=format!("top:{}px;height:{height}px;left:calc({}% + 2px);width:calc({width}% - 4px)",s.start_min as f64*58.0/60.0,s.column as f64*width);
                        let e=s.event;let pick=e.clone();
                        let tentative=matches!(e.status.as_deref(),Some("tentative"|"needsAction"));
                        let location = if height >= 58.0 && !dense {e.location.clone().unwrap_or_default()} else {String::new()};
                        view!{<EventChip focus_key=format!("{}:{}",day,e.id) title=e.title time=model::time(s.start_min,twelve) geometry=geometry block=e.is_moss_block tentative=tentative hide_time=height<44.0 location=location on_pick=Callback::new(move |_|on_event.run(pick.clone()))/>}
                    }).collect_view()}
                    {(day==today).then(||view!{<div class="cal-now" style=move||format!("top:{}px",now_min.get() as f64*58.0/60.0) aria-hidden="true"><span class="cal-now__line"></span><span class="cal-now__dot"></span></div>})}
                </div>}
            }).collect_view()}
        </div></div>
    </div>}
}

#[component]
pub fn ReadFailure(
    retained: bool,
    on_retry: Callback<()>,
    #[prop(optional)] settings_page: bool,
) -> impl IntoView {
    let name = if settings_page {
        "settings"
    } else {
        "calendar"
    };
    view! {<div role="alert">
        {if retained {view!{<p class="jds-hint jds-hint--error">{if settings_page {"Could not refresh your settings. Previously loaded settings are still shown."} else {"Could not refresh your calendar. Previously loaded events are still shown."}}</p>}.into_any()} else {view!{<EmptyState title=format!("Could not load your {name}") description=format!("Try again to load your {name}.")/>}.into_any()}}
        <Button variant=ButtonVariant::Secondary on_click=Callback::new(move |_|on_retry.run(()))>"Try again"</Button>
    </div>}
}

#[component]
pub fn AskFirstSection(
    switches: Vec<model::AskFirstSwitch>,
    disabled: Signal<bool>,
    #[prop(default = false)] load_failed: bool,
    #[prop(default = false)] save_failed: bool,
    on_toggle: Callback<(String, bool)>,
) -> impl IntoView {
    view! {
        <section class="calendar-settings-section" aria-label="Ask me first">
            <h2>"Ask me first"</h2>
            {load_failed.then(|| view! {
                <p class="jds-hint jds-hint--error" role="alert">
                    "Could not load your ask-first switches. Reload the page to try again."
                </p>
            })}
            {switches.into_iter().map(|item| {
                let key = item.key.clone();
                view! {
                    <label class="jds-switch">
                        <input
                            type="checkbox"
                            checked=item.ask
                            prop:checked=item.ask
                            disabled=move || disabled.get()
                            on:change=move |event| on_toggle.run((key.clone(), event_target_checked(&event)))/>
                        <span class="jds-switch__track"><span class="jds-switch__thumb"></span></span>
                        <span class="jds-switch__label">{item.label}</span>
                    </label>
                }
            }).collect_view()}
            {save_failed.then(|| view! {
                <p class="jds-hint jds-hint--error" role="alert">
                    "Could not save your ask-first choice. Returned to your saved setting. Try again."
                </p>
            })}
        </section>
    }
}
