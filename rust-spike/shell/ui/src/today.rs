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

    let evening = move || matches!(data.get(), Some(Ok(ref d)) if d.evening);
    let wellness = move || matches!(data.get(), Some(Ok(ref d)) if d.wellness);
    let quiet = move || matches!(data.get(), Some(Ok(ref d)) if d.quiet_line);

    view! {
        {move || match data.get() {
            None => view! {
                <section class="today-hero today-hero--pending" data-mode="day" aria-busy="true" aria-label="Loading Today">
                    <p class="cmd-empty" role="status">"Loading Today"</p>
                </section>
            }.into_any(),
            Some(Err(_)) => view! {
                <section class="today-hero today-hero--pending" data-mode="day">
                    <p class="cmd-empty" role="alert">"Today couldn't load."</p>
                    <button type="button" class="jds-btn jds-btn--sm" on:click=move |_| load()>"Retry"</button>
                </section>
            }.into_any(),
            Some(Ok(d)) => view! { <Hero data=d /> }.into_any(),
        }}
        <nav class="cmd-sections today-hero__sections" aria-label="Sections">
            <span class="today-hero__sections-label">"In this briefing"</span>
            <a href="#your-day">"Your day & preparation"</a>
            {move || wellness().then(|| view! { <a href="#quick-actions">"Quick actions"</a> })}
        </nav>
        <div class="cmd-wrap">
            <div class="cmd-grid" class:cmd-grid--solo=move || !wellness()
                data-mode=move || if evening() { "evening" } else { "day" }>
                {move || wellness().then(|| view! {
                    <section class="cmd-dock" id="quick-actions" aria-label="Quick actions">
                        <div data-module-section="wellness" data-screen-path="/today"></div>
                    </section>
                })}
                <div class="cmd-main" id="your-day">
                    <EmailRefresh />
                    <div data-module-section="calendar" data-screen-path="/today"></div>
                    {move || quiet().then(|| view! {
                        <section class="today-quiet-line" aria-label="Your day so far">
                            <p class="cmd-empty today-quiet-line__text" role="status">
                                {moss_shell_contract::today_rules::QUIET_LINE}
                            </p>
                        </section>
                    })}
                    <div data-module-section="commitments" data-screen-path="/today"></div>
                    <div id="needs-you"><div data-module-section="briefings" data-screen-path="/today"></div></div>
                    <div id="goals"><moss-goals-today></moss-goals-today></div>
                </div>
                <aside class="cmd-aside" aria-label="Today widgets">
                    <div class="cmd-aside__inner"></div>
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
    view! {
        <section class="today-hero" data-mode=mode>
            <p class="jds-eyebrow jds-eyebrow--strong jds-eyebrow--hero today-hero__eyebrow">{data.eyebrow}</p>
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
                {prepared.map(|text| view! { <span class="today-hero__prepared-at">{text}</span> })}
                {available.then(|| view! {
                    <a class="today-hero__briefing-link" href="/module-frame?module=briefings&path=%2Fbriefing">
                        "Read your briefing"
                    </a>
                })}
            </div>
        </section>
    }
}
