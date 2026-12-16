//! The authored RowIndex markup from packages/ui/src/row-index.tsx.
use leptos::prelude::*;

#[component]
pub fn RowIndex(#[prop(optional)] compact: bool, children: Children) -> impl IntoView {
    view! { <div class=if compact { "jds-index jds-index--compact" } else { "jds-index" }>{children()}</div> }
}

#[component]
pub fn RowIndexItem(title: ViewFn, excerpt: ViewFn, meta: ViewFn) -> impl IntoView {
    view! {
        <div class="jds-index__row">
            <div class="jds-index__title">{title.run()}</div>
            <div class="jds-index__excerpt">{excerpt.run()}</div>
            <div class="jds-index__meta">{meta.run()}</div>
        </div>
    }
}
