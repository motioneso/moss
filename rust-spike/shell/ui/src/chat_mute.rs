//! The result of "stop telling me about X": a Muted pill with Undo, or choices to pick from.
//! Port of `HeartbeatMuteRecord` in `apps/web/src/chat/heartbeat-message.tsx`.
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_shell_contract::{MuteChoice, MuteResult, MuteView};

#[component]
pub fn MuteRecord(result: MuteResult) -> impl IntoView {
    // The pill that shows once a choice is made. Undo state stays in this row, as in the old app.
    let picked = RwSignal::new(None::<MuteView>);
    match result {
        MuteResult::Muted { mute } => view! { <MutePill mute=mute /> }.into_any(),
        MuteResult::Choose { candidates } => view! {
            {move || match picked.get() {
                Some(mute) => view! { <MutePill mute=mute /> }.into_any(),
                None => view! { <Choices candidates=candidates.clone() picked=picked /> }.into_any(),
            }}
        }
        .into_any(),
    }
}

#[component]
fn Choices(candidates: Vec<MuteChoice>, picked: RwSignal<Option<MuteView>>) -> impl IntoView {
    let busy = RwSignal::new(false);
    let failed = RwSignal::new(false);
    view! {
        <div class="hb-mute">
            <p>"Which one should I stop?"</p>
            <div class="hb-mute__choices">
                {candidates.into_iter().map(|choice| {
                    let id = choice.finding_id.clone();
                    view! {
                        <button type="button" class="jds-btn jds-btn--chip" disabled=move || busy.get()
                            on:click=move |_| {
                                let id = id.clone();
                                busy.set(true);
                                failed.set(false);
                                spawn_local(async move {
                                    match crate::api::create_mute(&id).await {
                                        Ok(mute) => picked.set(Some(mute)),
                                        Err(_) => failed.set(true),
                                    }
                                    busy.set(false);
                                });
                            }>{choice.label}</button>
                    }
                }).collect_view()}
            </div>
            <Show when=move || failed.get()><p role="alert">"That could not be saved. Try again."</p></Show>
        </div>
    }
}

#[component]
fn MutePill(mute: MuteView) -> impl IntoView {
    let undone = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let failed = RwSignal::new(false);
    let id = mute.id.clone();
    view! {
        <div class="hb-mute">
            <div class="hb-mute__pill">
                <span class="jds-badge jds-badge--neutral">{move || if undone.get() { "Unmuted" } else { "Muted" }}</span>
                <span>{mute.label}</span>
                <Show when=move || !undone.get()>
                    <button type="button" class="jds-btn jds-btn--link" disabled=move || busy.get()
                        on:click={
                            let id = id.clone();
                            move |_| {
                                let id = id.clone();
                                busy.set(true);
                                failed.set(false);
                                spawn_local(async move {
                                    match crate::api::delete_mute(&id).await {
                                        Ok(()) => undone.set(true),
                                        Err(_) => failed.set(true),
                                    }
                                    busy.set(false);
                                });
                            }
                        }>"Undo"</button>
                </Show>
            </div>
            <Show when=move || failed.get()><p role="alert">"Could not undo that. Try again."</p></Show>
        </div>
    }
}
