//! Calendar primitives matching the authored React kit's markup and classes.
use leptos::prelude::*;

#[component]
pub fn EventChip(
    #[prop(into)] title: String,
    #[prop(into)] time: String,
    #[prop(into)] geometry: String,
    #[prop(optional)] block: bool,
    #[prop(optional)] tentative: bool,
    #[prop(optional)] hide_time: bool,
    #[prop(optional, into)] location: String,
    on_pick: Callback<()>,
    #[prop(optional, into)] focus_key: String,
) -> impl IntoView {
    let variant = if block {
        "cal-ev--block cal-ev--ghost"
    } else if tentative {
        "cal-ev--tentative"
    } else {
        "cal-ev--hard"
    };
    let style = format!(
        "{geometry};--ev:{}",
        if block {
            "var(--accent-fg)"
        } else {
            "var(--steel)"
        }
    );
    view! {<button type="button" data-cal-focus=focus_key class=format!("cal-ev {variant}") style=style on:click=move |_| on_pick.run(())>
        <span class="cal-ev__body"><span class="cal-ev__title">
            {block.then(||view!{<span class="cal-ev__hold"><svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false"><circle cx="12" cy="12" r="3"/><path d="M3 12h6m6 0h6"/></svg></span>})}
            <span class="cal-ev__titletext">{title}</span></span>
            {(!hide_time && !time.is_empty()).then(||view!{<span class="cal-ev__meta">{time}</span>})}
            {(!location.is_empty()).then(||view!{<span class="cal-ev__where">{location}</span>})}
        </span>
    </button>}
}
#[component]
pub fn MonthChip(
    #[prop(into)] title: String,
    #[prop(into)] time: String,
    #[prop(optional)] block: bool,
    on_pick: Callback<()>,
    #[prop(optional, into)] focus_key: String,
) -> impl IntoView {
    view! {<button type="button" data-cal-focus=focus_key class=if block {"cal-mchip is-block"} else {"cal-mchip"}
        style=if block {"--ev:var(--accent-fg)"} else {"--ev:var(--steel)"} on:click=move |_| on_pick.run(())>
        <span class="cal-mchip__dot"></span>{(!time.is_empty()).then(||view!{<span class="cal-mchip__t">{time}</span>})}<span class="cal-mchip__title">{title}</span>
    </button>}
}
#[component]
pub fn AllDayChip(
    #[prop(into)] title: String,
    #[prop(optional)] block: bool,
    on_pick: Callback<()>,
    #[prop(optional, into)] focus_key: String,
) -> impl IntoView {
    view! {<button type="button" data-cal-focus=focus_key class="cal-allchip" style=if block {"--ev:var(--accent-fg)"} else {"--ev:var(--steel)"} on:click=move |_| on_pick.run(())><span class="cal-allchip__dot"></span>{title}</button>}
}
#[component]
pub fn DayCell(
    #[prop(into)] label: String,
    #[prop(optional, into)] month_label: String,
    #[prop(optional)] today: bool,
    #[prop(optional)] outside: bool,
    on_pick: Callback<()>,
    #[prop(optional, into)] focus_key: String,
    children: Children,
) -> impl IntoView {
    let class = format!(
        "cal-mcell{}{}",
        if today { " is-today" } else { "" },
        if outside { " is-out" } else { "" }
    );
    view! {<div class=class><button type="button" data-cal-focus=focus_key class="cal-mcell__date" on:click=move |_| on_pick.run(())><span class="n">{label}</span>{(!month_label.is_empty()).then(||view!{<span class="mo">{month_label}</span>})}</button><div class="cal-mcell__evs">{children()}</div></div>}
}

/// Uses the browser's modal focus containment, inert background, Escape dismissal and
/// focus restoration. It is mounted for one open lifecycle, then removed on close.
#[component]
pub fn PeekPanel(on_close: Callback<()>, children: Children) -> impl IntoView {
    let dialog = NodeRef::<leptos::html::Dialog>::new();
    #[cfg(target_arch = "wasm32")]
    Effect::new(move |_| {
        if let Some(element) = dialog.get() {
            let _ = element.show_modal();
        }
    });
    view! {<dialog node_ref=dialog class="cal-peek cal-native-dialog" aria-label="Event details"
        on:close=move |_| on_close.run(())
        on:click=move |event| {
            if event.target() == event.current_target() {
                #[cfg(target_arch = "wasm32")]
                if let Some(element)=dialog.get() {
                    let rect=element.get_bounding_client_rect();
                    let (x,y)=(event.client_x() as f64,event.client_y() as f64);
                    if x<rect.left() || x>rect.right() || y<rect.top() || y>rect.bottom() {element.close();}
                }
            }
        }>
        <button type="button" class="cal-peek__x" aria-label="Close" on:click=move |_| {
            #[cfg(target_arch = "wasm32")]
            if let Some(element)=dialog.get() {element.close();}
            #[cfg(not(target_arch = "wasm32"))]
            on_close.run(());
        }><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false"><path d="M18 6 6 18M6 6l12 12"/></svg></button>
        {children()}
    </dialog>}
}
