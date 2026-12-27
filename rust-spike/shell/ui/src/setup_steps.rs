//! First setup after the owner account: connect an AI, then share Moss. Each step is a settings
//! pane shown alone beside the green field, without the sidebar or the settings index.

use leptos::prelude::*;

use crate::frame::BrandMark;

/// True while the address carries `setup=1`.
pub fn active() -> bool {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .is_some_and(|q| q.split(['?', '&']).any(|v| v == "setup=1"))
}

/// The band words for a pane that is a setup step.
fn words(slug: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match slug {
        "ai" => Some((
            "Step 2 of 3",
            "Pick the AI",
            "behind Moss.",
            "Use a subscription you already pay for, or bring a key.",
        )),
        "sharing" => Some((
            "Step 3 of 3",
            "Keep Moss",
            "within reach.",
            "Open it on your phone and your other computers.",
        )),
        _ => None,
    }
}

pub fn is_step(slug: &str) -> bool {
    active() && words(slug).is_some()
}

#[component]
pub fn SetupScreen(slug: String, children: Children) -> impl IntoView {
    let (step, title, accent, lede) = words(&slug).unwrap_or_default();
    let last = slug == "sharing";
    view! {
        <div class="setup-screen auth-screen auth-screen--split">
            <div class="jds-band auth-band">
                <div class="auth-band__inner">
                    <div class="brand-lockup auth-brand">
                        <span class="brand-mark"><BrandMark /></span>
                        <span class="brand-wordmark">"Moss"</span>
                    </div>
                    <div class="auth-band__words">
                        <p class="jds-band__eyebrow">{step}</p>
                        <p class="jds-band__title">
                            {title}" "<span class="jds-band__accent">{accent}</span>
                        </p>
                        <p class="jds-band__lede">{lede}</p>
                    </div>
                </div>
            </div>
            <div class="setup-screen__body settings-pane">
                {children()}
                {last.then(|| view! {
                    <div class="catalog-actions ai-settings__next">
                        <a class="jds-btn jds-btn--primary" href="/today">"Open Moss"</a>
                    </div>
                })}
            </div>
        </div>
    }
}
