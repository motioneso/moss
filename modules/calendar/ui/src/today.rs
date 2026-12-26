//! Calendar owns Today’s saved plan and review actions.
use crate::{
    model,
    today_model::{self as plan, Item, Phase},
};
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonSize, DisclosureToggle, SectionHead};
use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=calendarBridge,js_name=today)]
    pub fn is_today() -> bool;
    #[wasm_bindgen(js_namespace=calendarBridge,js_name=request)]
    fn bridge_request(method: &str, path: &str, body: &str) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace=calendarBridge)]
    fn present(modal: bool) -> js_sys::Promise;
}
pub(crate) async fn get(path: &str) -> Result<Value, ()> {
    let out = JsFuture::from(bridge_request("GET", path, "null"))
        .await
        .map_err(|_| ())?;
    serde_json::from_str(&out.as_string().ok_or(())?).map_err(|_| ())
}
pub(crate) async fn request(method: &str, path: &str, body: Value) -> Result<Value, u16> {
    let out = JsFuture::from(bridge_request(method, path, &body.to_string()))
        .await
        .map_err(|e| {
            js_sys::Reflect::get(&e, &JsValue::from_str("status"))
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as u16
        })?;
    serde_json::from_str(&out.as_string().ok_or(0u16)?).map_err(|_| 0)
}
#[derive(Clone)]
pub(crate) struct Snapshot {
    pub(crate) display: Value,
    pub(crate) saved: Option<Value>,
    pub(crate) events: Option<Value>,
    automatic: bool,
}
impl Snapshot {
    pub(crate) fn zone(&self) -> chrono_tz::Tz {
        plan::display_zone(&self.display)
    }
    pub(crate) fn twelve(&self) -> bool {
        model::twelve(self.display["dateFormat"].as_str())
    }
    pub(crate) fn day(&self) -> chrono::NaiveDate {
        model::today(
            self.display["now"].as_str().unwrap_or_default(),
            self.zone(),
        )
        .unwrap()
    }
    pub(crate) fn items(&self) -> Vec<Item> {
        plan::items(
            self.saved.as_ref().unwrap_or(&Value::Null),
            self.events.as_ref().unwrap_or(&Value::Null),
            self.day(),
            self.zone(),
            self.twelve(),
        )
    }
    pub(crate) fn name(&self) -> String {
        self.display["assistantName"]
            .as_str()
            .unwrap_or("Moss")
            .to_owned()
    }
    fn count(&self) -> usize {
        self.saved
            .as_ref()
            .and_then(|s| s["plan"]["blocks"].as_array())
            .map(|b| b.iter().filter(|b| !b["taskId"].is_null()).count())
            .unwrap_or_default()
    }
}
#[component]
pub fn Today() -> impl IntoView {
    let state = RwSignal::new(None::<Snapshot>);
    let busy = RwSignal::new(false);
    let failed = RwSignal::new(false);
    let review = RwSignal::new(false);
    let open_failed = RwSignal::new(false);
    // Review choices and unfinished reports survive closing the reader.
    let reader = StoredValue::new(None::<crate::review_controller::Controller>);
    let owner = Owner::current().expect("Today is mounted");
    let refresh = Callback::new(move |()| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        spawn_local(async move {
            let result = async {
                let mut display = get("/display-settings").await?;
                if display["now"]
                    .as_str()
                    .and_then(|s| model::today(s, chrono_tz::UTC))
                    .is_none()
                {
                    display["now"] = Value::String(
                        js_sys::Date::new_0()
                            .to_iso_string()
                            .as_string()
                            .ok_or(())?,
                    );
                }
                let zone = plan::display_zone(&display);
                let day = model::today(display["now"].as_str().ok_or(())?, zone).ok_or(())?;
                let saved = get(&format!("/day-plan?date={day}&timeZone={zone}"))
                    .await
                    .ok();
                let events = get("/events").await.ok();
                let automatic = get("/briefing-settings")
                    .await
                    .ok()
                    .is_some_and(|v| v["settings"]["timeBlockMode"] == "auto");
                Ok::<_, ()>(Snapshot {
                    display,
                    saved,
                    events,
                    automatic,
                })
            }
            .await;
            match result {
                Ok(snapshot) => {
                    state.set(Some(snapshot));
                    failed.set(false)
                }
                Err(_) => failed.set(true),
            }
            busy.set(false);
        });
    });
    refresh.run(());
    let close = Callback::new(move |()| {
        review.set(false);
        spawn_local(async move {
            let _ = JsFuture::from(present(false)).await;
        });
    });
    let open = Callback::new(move |_| {
        if reader.get_value().is_none() {
            if let Some(snapshot) = state.get_untracked() {
                owner.with(|| {
                    reader.set_value(Some(crate::review_controller::Controller::new(
                        snapshot, state,
                    )))
                });
            }
        }
        open_failed.set(false);
        spawn_local(async move {
            match JsFuture::from(present(true)).await {
                Ok(_) => review.set(true),
                Err(_) => open_failed.set(true),
            }
        });
    });
    view! {
        <section id="schedule" class="today-day" aria-busy=move||busy.get()>
            <SectionHead title="Your day">
                <Show when=move||state.get().is_some_and(|s|s.count()>0)>
                    <Button size=ButtonSize::Small on_click=open>{move||if state.get().is_some_and(|s|s.automatic) {"Adjust task blocks"} else {"Review task blocks"}}</Button>
                </Show>
            </SectionHead>
            {move||open_failed.get().then(||view! {<p class="jds-hint jds-hint--error" role="alert">"Task blocks could not be opened. Try again."</p>})}
            <Show when=move||state.get().is_some() fallback=move|| {
                if failed.get() {view! {<p class="jds-hint jds-hint--error" role="alert" data-error-code="calendar_today_unavailable">"Your day could not be loaded. "<button type="button" class="jds-btn jds-btn--link" disabled=busy on:click=move |_|refresh.run(())>"Try again"</button></p>}.into_any()}
                else {view! {<div class="jds-load" role="status">"Loading your day"</div>}.into_any()}
            }><LoadedToday state=state busy=busy refresh=refresh /></Show>
        </section>
        {move||review.get().then(||reader.get_value().map(|ctl|view! {<crate::today_review::Review ctl=ctl on_close=close />}))}
    }
}
#[component]
fn LoadedToday(
    state: RwSignal<Option<Snapshot>>,
    busy: RwSignal<bool>,
    refresh: Callback<()>,
) -> impl IntoView {
    let snapshot = Signal::derive(move || state.get().expect("loaded Today"));
    let notice = Signal::derive(move || {
        match (
            snapshot.get().saved.is_none(),
            snapshot.get().events.is_none(),
        ) {
            (true, true) => Some("Your calendar and saved plan could not be loaded."),
            (true, false) => {
                Some("Your saved plan could not be loaded. These are your calendar events.")
            }
            (false, true) => Some("Your calendar could not be loaded. This is your saved plan."),
            _ => None,
        }
    });
    view! {
        {move||notice.get().map(|text|view! {<p class="today-day__notice jds-hint jds-hint--error" role="alert" data-error-code="calendar_today_unavailable">{text}" "<button type="button" class="jds-btn jds-btn--link" disabled=busy on:click=move |_|refresh.run(())>"Try again"</button></p>})}
        {move||if !snapshot.get().items().is_empty() {
            view! {<Schedule snapshot=snapshot.get() />}.into_any()
        } else if notice.get().is_none() {
            view! {<p class="jds-hint">"Nothing on the schedule"</p>}.into_any()
        } else {
            ().into_any()
        }}
    }
}
#[component]
fn Schedule(snapshot: Snapshot) -> impl IntoView {
    let rows = snapshot.items();
    let (gaps, closing) = plan::gaps(&rows);
    let zone = snapshot.zone();
    let twelve = snapshot.twelve();
    let now = RwSignal::new(js_sys::Date::now() as i64);
    if let Ok(clock) = set_interval_with_handle(
        move || now.set(js_sys::Date::now() as i64),
        std::time::Duration::from_secs(30),
    ) {
        on_cleanup(move || clock.clear());
    }
    let starts = StoredValue::new(rows.clone());
    let next = Memo::new(move |_| starts.with_value(|rows| plan::next_start(rows, now.get())));
    view! {
        <ol class="jds-dayplan">{rows.into_iter().map(|item| {
            let gap=gaps.iter().find(|g|g.after==item.id);
            view! {<TimelineRow item=item zone=zone twelve=twelve now=now.into() next=next.into() />
                {gap.map(|gap|view! {<li class="jds-dayplan__row jds-dayplan__row--gap" class:jds-dayplan__row--past={let end=gap.end;move||end<=now.get()}><div class="jds-dayplan__time">{plan::clock(gap.start,zone,twelve)}</div><div class="jds-dayplan__block">{gap.label}</div></li>})}
            }
        }).collect_view()}</ol>
        {closing.map(|end|view! {<p class="jds-dayplan__closing">{format!("Nothing after {}",plan::clock(end,zone,twelve))}</p>})}
    }
}
#[component]
fn TimelineRow(
    item: Item,
    zone: chrono_tz::Tz,
    twelve: bool,
    now: Signal<i64>,
    next: Signal<Option<i64>>,
) -> impl IntoView {
    let (start, end) = (item.start, item.end);
    let phase = Memo::new(move |_| plan::phase(start, end, next.get(), now.get()));
    let event = item.state == "event";
    let length = plan::length(item.minutes);
    view! {<li class=format!("jds-dayplan__row jds-dayplan__row--{}",item.state) data-state=item.state class:jds-dayplan__row--past=move||phase.get()==Phase::Past class:jds-dayplan__row--now=move||phase.get()==Phase::Now>
        <div class="jds-dayplan__time">{item.start.map(|at|plan::clock(at,zone,twelve)).unwrap_or_else(||if item.all_day {"All day"} else {"No time"}.into())}<small>{item.end.map(|at|plan::clock(at,zone,twelve)).unwrap_or_default()}</small></div>
        <div class="jds-dayplan__block">
            <div class="jds-dayplan__title">{item.title}{move||match phase.get() {
                Phase::Now=>Some("Now"),
                Phase::Next=>Some("Next"),
                _=>None,
            }.map(|word|view! {<span class="jds-dayplan__mark">{word}</span>})}</div>
            <div class="jds-dayplan__meta">
                {(!length.is_empty()).then(||view! {<span>{length}</span>})}
                {item.location.map(|location|view! {<span>{location}</span>})}
                {(!event).then(||view! {<span>{item.kind_label}</span>})}
                {item.reason.map(|reason|view! {<span>{reason}</span>})}
                {(!event).then(||view! {<span>{if item.first_proposal {"Proposed"} else {item.label}}</span>})}
                {item.flexible.then(||view! {<span>"Flexible"</span>})}
                {item.unavailable.then(||view! {<span>"Task no longer visible"</span>})}
            </div>
        </div>
    </li>}
}
#[component]
pub(crate) fn ReviewSchedule(snapshot: Signal<Snapshot>) -> impl IntoView {
    let zone = snapshot.get_untracked().zone();
    let twelve = snapshot.get_untracked().twelve();
    let schedule_open = RwSignal::new(
        web_sys::window()
            .unwrap()
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            > 1080.0,
    );
    view! {                <div class="brief-reader__railwrap">
                    <DisclosureToggle class="brief-reader__schedule-toggle" expanded=schedule_open.into() controls="today-review-schedule" on_click=Callback::new(move |_|schedule_open.update(|v|*v=!*v))>"Today's schedule"</DisclosureToggle>
                    <div class="brief-reader__rail" id="today-review-schedule" hidden=move||!schedule_open.get()>
                        <p class="brief-reader__rail-date">{snapshot.get_untracked().day().format("%A, %B %-d").to_string()}</p><h3 class="brief-reader__rail-heading">"Your day, in order."</h3>
                        <section class="jds-brief brief-snapshot"><div class="day-list">{move||snapshot.get().items().into_iter().map(|item| {
                            let caption=if item.first_proposal {"Proposed"} else if item.state=="committed" {"On calendar"} else if item.state=="event" {"Calendar"} else {item.label};
                            view! {<div class=if item.state=="event" {"day-ev brief-snapshot__row"} else {"jds-task brief-snapshot__row brief-snapshot__row--task"} data-state=item.state>
                                <span class="brief-snapshot__time">{item.start.map(|s|plan::clock(s,zone,twelve)).unwrap_or_else(||if item.all_day {"All day"} else {"No time yet"}.into())}</span>
                                <div class="brief-snapshot__main"><span class="jds-task__title">{item.title}</span><small class="jds-task__state">{format!("{}{caption}{}",item.end.map(|e|format!("{} · ",plan::clock(e,zone,twelve))).unwrap_or_default(),if item.unavailable {" · Task no longer visible"} else {""})}</small></div>
                            </div>}
                        }).collect_view()}</div></section>
                    </div>
                </div>
    }
}
