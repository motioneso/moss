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
    let quiet = Memo::new(move |_| matches!(data.get(), Some(Ok(ref d)) if d.quiet_line));

    view! {
        <div class="jds-page">
            {move || match data.get() {
                None => view! {
                    <section class="today-hero today-hero--pending" data-mode="day" aria-busy="true" aria-label="Loading Today">
                        <p class="cmd-empty" role="status">"Loading Today"</p>
                    </section>
                }.into_any(),
                Some(Err(_)) => view! {
                    <crate::pane_head::LoadFailed message="Today could not be loaded" />
                }.into_any(),
                Some(Ok(d)) => view! { <Hero data=d /> }.into_any(),
            }}
            <div class="jds-today">
                <div class="jds-today__main" id="your-day">
                    <div data-module-section="calendar" data-screen-path="/today"></div>
                    {move || quiet.get().then(|| view! {
                        <section aria-label="Your day so far">
                            <p class="jds-hint" role="status">
                                {moss_shell_contract::today_rules::QUIET_LINE}
                            </p>
                        </section>
                    })}
                    <div data-module-section="commitments" data-screen-path="/today"></div>
                    <div id="needs-you" data-module-section="briefings" data-screen-path="/today"></div>
                </div>
                <aside class="jds-today__rail" id="quick-actions" aria-label="Quick actions and goals">
                    {move || wellness.get().then(|| view! {
                        <div data-module-section="wellness" data-screen-path="/today"></div>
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
        <section class="today-hero" data-mode=mode>
            <p class="jds-eyebrow jds-eyebrow--strong jds-eyebrow--hero today-hero__eyebrow">{eyebrow}</p>
            <h1 class="today-hero__title">
                <span>{data.headline}</span>
                " "
                <span class="today-hero__accent">{data.accent}</span>
            </h1>
            <div class="today-hero__summary" id="assessment">
                <span>
                    {data.lede.into_iter().map(|seg| if seg.bold {
                        view! { <strong>{seg.text}</strong> }.into_any()
                    } else {
                        view! { {seg.text} }.into_any()
                    }).collect_view()}
                </span>
            </div>
            <hr class="today-hero__hairline" />
            <crate::weather::HeroWeather />
            <div class="today-hero__prepared">
                {note.map(|text| view! { <span class="today-hero__not-ready" role="status">{text}</span> })}
                {available.then(|| view! {
                    <div class="today-hero__links">
                        <a class="jds-btn jds-btn--link" href="/module-frame?module=briefings&path=%2Fbriefing">
                            "Read your briefing"
                        </a>
                    </div>
                })}
                {prepared.map(|text| view! { <span class="today-hero__prepared-time">{text}</span> })}
            </div>
        </section>
    }
}
