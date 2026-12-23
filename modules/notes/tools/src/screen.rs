//! Module-owned folder settings; no standalone Notes navigation is introduced.
use leptos::prelude::*;
use moss_module_ui::{Field, FormLabel};

/// A button the script finds by its action name.
fn action(id: &'static str, class: &'static str, label: &'static str) -> impl IntoView {
    view! { <button type="button" class=class data-action=id>{label}</button> }
}

const SMALL: &str = "jds-btn jds-btn--secondary jds-btn--sm";
const SMALL_QUIET: &str = "jds-btn jds-btn--quiet jds-btn--sm";
const QUIET: &str = "jds-btn jds-btn--quiet";

pub fn render() -> String {
    let html = view! {
        <main class="jds-page jds-page--settings" id="notes-app">
            <div id="loading" class="jds-load" role="status">"Loading notes settings"</div>
            <div id="load-error" class="jds-empty" role="alert" hidden>
                <div class="jds-empty__title">"The notes folder could not be loaded"</div>
                <div class="jds-empty__actions">{action("reload", "jds-btn jds-btn--secondary", "Try again")}</div>
            </div>
            <section id="folder-state" class="jds-setting-section" aria-label="Notes" hidden>
                <div class="jds-setting">
                    <span class="jds-setting__label">"Notes folder"<span id="linked-path" class="jds-setting__detail notes-path"></span></span>
                    <div class="jds-setting__control">{action("unlink", SMALL_QUIET, "Unlink")}{action("browse", SMALL, "Choose")}</div>
                </div>
                <div class="jds-setting" id="sync-row">
                    <span class="jds-setting__label">"Last sync"<span id="sync-status" class="jds-setting__detail notes-path"></span></span>
                    <div class="jds-setting__control">{action("sync", SMALL, "Sync now")}</div>
                </div>
                <p id="notice" class="jds-hint" role="status" aria-live="polite"></p>
            </section>
            <dialog id="chooser" class="jds-dialog module-native-dialog" aria-labelledby="chooser-heading">
                <div class="jds-dialog__head"><div class="jds-dialog__heading"><h2 id="chooser-heading" class="jds-dialog__title" tabindex="-1">"Choose a notes folder"</h2><button type="button" class="jds-iconbtn" data-action="cancel-x" aria-label="Close"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" aria-hidden="true"><path d="M18 6 6 18M6 6l12 12"/></svg></button></div></div>
                <div class="jds-dialog__body notes-picker">
                    <Field><FormLabel control_id="folder-path">"Folder path"</FormLabel>
                        <div class="notes-picker__path">
                            <input id="folder-path" class="jds-input" autocomplete="off" spellcheck="false"/>
                            {action("list-path", "jds-btn jds-btn--secondary", "Open")}
                        </div>
                    </Field>
                    <p id="browse-error" class="jds-hint jds-hint--error" role="alert"></p>
                    <div id="roots" class="notes-picker__at"><span class="jds-caption">"Folders inside"</span>{action("roots", SMALL_QUIET, "All folders")}</div>
                    <ul id="directories" class="jds-rows"></ul>
                </div>
                <div class="jds-dialog__foot">
                    {action("cancel", QUIET, "Cancel")}
                    {action("link", "jds-btn jds-btn--primary", "Use this folder")}
                </div>
            </dialog>
            <dialog id="unlink-confirm" class="jds-dialog module-native-dialog" aria-labelledby="unlink-heading">
                <div class="jds-dialog__head"><div class="jds-dialog__heading"><h2 id="unlink-heading" class="jds-dialog__title" tabindex="-1">"Unlink this folder?"</h2><button type="button" class="jds-iconbtn" data-action="cancel-unlink-x" aria-label="Close"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" aria-hidden="true"><path d="M18 6 6 18M6 6l12 12"/></svg></button></div></div>
                <div class="jds-dialog__body"><p>"Moss will stop reading your notes. Your files are untouched."</p></div>
                <div class="jds-dialog__foot">
                    {action("cancel-unlink", QUIET, "Cancel")}
                    {action("confirm-unlink", "jds-btn jds-btn--danger", "Unlink folder")}
                </div>
            </dialog>
        </main>
    }.to_html();
    format!("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Notes settings · Moss</title><link rel=\"stylesheet\" href=\"/module-shared/park-press.css\"><link rel=\"stylesheet\" href=\"./base.css\"><link rel=\"stylesheet\" href=\"./notes.css\"><script type=\"module\" src=\"./app.mjs\"></script></head><body>{html}</body></html>")
}
