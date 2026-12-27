//! Today: hero from real tasks, events and briefings, then the kept sections.
//! Markup and class names follow `apps/web/src/today/` as the current app renders them.
//! The page frame and the kept sections render at once. Only the hero waits for data.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::email_refresh::EmailRefresh;
use crate::today_data::{self, TodayData};

#[component]
pub fn TodayPage() -> impl IntoView {
    let data = RwSignal::new(None::<Result<TodayData, String>>);
    let load = move || {
        data.set(None);
        spawn_local(async move { data.set(Some(today_data::load().await)) });
    };
    load();

    // Every 30 seconds the hero reads again without blanking. A failed read keeps what is
    // on screen. This also moves the hero into and out of the evening wind-down.
    let busy = StoredValue::new(false);
    let refresh = move || {
        let hidden = web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.hidden());
        // Only refresh a loaded page, one request at a time, and never in a hidden tab.
        if hidden || busy.get_value() || !data.with_untracked(|d| matches!(d, Some(Ok(_)))) {
            return;
        }
        busy.set_value(true);
        spawn_local(async move {
            if let Ok(fresh) = today_data::load().await {
                // An unchanged answer must not rebuild the hero.
                if data.with_untracked(|d| d.as_ref().and_then(|r| r.as_ref().ok()) != Some(&fresh))
                {
                    data.set(Some(Ok(fresh)));
                }
            }
            busy.set_value(false);
        });
    };
    if let Ok(handle) = leptos::leptos_dom::helpers::set_interval_with_handle(
        refresh,
        std::time::Duration::from_secs(30),
    ) {
        on_cleanup(move || handle.clear());
    }

    // Memos keep the module slots mounted across refreshes, so an open dialog survives.
    let wellness = Memo::new(move |_| matches!(data.get(), Some(Ok(ref d)) if d.wellness));

    view! {
        {move || match data.get() {
            None => view! {
                <section class="jds-band today-hero today-hero--pending" data-mode="day" aria-busy="true" aria-label="Loading Today">
                    <div class="jds-band__inner"><p class="jds-band__note" role="status">"Loading Today"</p></div>
                </section>
            }.into_any(),
            Some(Err(_)) => ().into_any(),
            Some(Ok(d)) => view! { <Hero data=d /> }.into_any(),
        }}
        <div class="jds-page">
            {move || matches!(data.get(), Some(Err(_))).then(|| view! {
                <crate::pane_head::LoadFailed
                    message="Today could not be loaded"
                    on_retry=Callback::new(move |_| load())
                />
            })}
            <div class="jds-today">
                <div class="jds-today__main" id="your-day">
                    <div data-module-section="calendar" data-section-name="Your day" data-screen-path="/today"></div>
                    <div data-module-section="commitments" data-section-name="Commitments" data-screen-path="/today"></div>
                    <div id="needs-you" data-module-section="briefings" data-section-name="Needs you" data-screen-path="/today"></div>
                </div>
                <aside class="jds-today__rail" id="quick-actions" aria-label="Quick actions and goals">
                    {move || wellness.get().then(|| view! {
                        <div data-module-section="wellness" data-section-name="Wellness" data-screen-path="/today"></div>
                    })}
                    <EmailRefresh />
                    <moss-goals-today id="goals"></moss-goals-today>
                </aside>
            </div>
        </div>
    }
}

#[component]
fn Hero(data: TodayData) -> impl IntoView {
    let mode = if data.evening { "evening" } else { "day" };
    let available = data.briefing.available && data.briefing.note.is_none();
    let note = data.briefing.note.map(|n| format!("Not ready yet. {n}"));
    let prepared = data.briefing.prepared;
    let needs_you = data.needs_you;
    let has_foot =
        available || data.start.is_some() || needs_you > 1 || note.is_some() || prepared.is_some();
    // Tasks opens on the same set the headline counts.
    let needs_you_href = "/tasks?focus=atrisk";

    // The slash hides on a phone, where the two halves sit on their own lines.
    let eyebrow = match data.eyebrow.split_once(" / ") {
        Some((who, what)) => view! {
            <span>{who.to_string()}</span>
            <span class="today-hero__slash">" / "</span>
            <span>{what.to_string()}</span>
        }
        .into_any(),
        None => data.eyebrow.into_any(),
    };

    view! {
        <section class="jds-band today-hero" data-mode=mode>
            <div class="jds-band__inner">
                <div class="jds-band__lead">
                    <p class="jds-band__eyebrow today-hero__eyebrow">{eyebrow}</p>
                    <h1 class="jds-band__title today-hero__title">
                        <span>{data.headline}</span>
                        " "
                        <span class="jds-band__accent">{data.accent}</span>
                    </h1>
                    <p class="jds-band__lede" id="assessment">
                        {data.lede.into_iter().map(|seg| if seg.bold {
                            view! { <strong>{seg.text}</strong> }.into_any()
                        } else {
                            view! { {seg.text} }.into_any()
                        }).collect_view()}
                    </p>
                </div>
                <crate::weather::HeroWeather />
                {has_foot.then(|| view! {
                    <div class="jds-band__foot">
                        {data.start.map(|start| view! {
                            <a class="today-start" href=needs_you_href>
                                <span class="today-start__label">"Start here"</span>
                                <span class="today-start__title">{start.title}</span>
                                <span class="today-start__when">{start.when}</span>
                            </a>
                        })}
                        <div class="jds-band__actions">
                            {available.then(|| view! {
                                <a class="jds-btn jds-band__btn" href="/briefing">"Read your briefing"</a>
                            })}
                            {(needs_you > 1).then(|| view! {
                                <a class="jds-btn jds-band__btn jds-band__btn--quiet" href=needs_you_href>
                                    {format!("See all {needs_you}")}
                                </a>
                            })}
                            {note.map(|text| view! { <span class="jds-band__note today-hero__not-ready" role="status">{text}</span> })}
                            {prepared.map(|text| view! { <span class="jds-band__note">{text}</span> })}
                        </div>
                    </div>
                })}
            </div>
        </section>
    }
}
