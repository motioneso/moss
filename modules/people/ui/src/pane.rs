use crate::{
    model::{folder_label, Candidate, Directory, Person, ReadState},
    transport,
};
use leptos::prelude::*;
use moss_module_ui::{
    Badge, Button, ButtonSize, ButtonType, ButtonVariant, Dialog, Field, FormLabel, Switch,
};
use serde_json::{json, Value};

#[derive(Clone)]
enum Open {
    Folder,
    Add,
    Rename(Person),
}

#[derive(Clone, Copy)]
struct State {
    people: RwSignal<ReadState<Vec<Person>>>,
    candidates: RwSignal<ReadState<Vec<Candidate>>>,
    folder: RwSignal<ReadState<Option<String>>>,
    suggestions: RwSignal<ReadState<bool>>,
    directories: RwSignal<ReadState<Vec<Directory>>>,
    open: RwSignal<Option<Open>>,
    browse_path: RwSignal<String>,
    busy: RwSignal<bool>,
    notice: RwSignal<String>,
    failed: RwSignal<bool>,
}
impl State {
    fn new() -> Self {
        Self {
            people: RwSignal::new(ReadState::loading()),
            candidates: RwSignal::new(ReadState::loading()),
            folder: RwSignal::new(ReadState::loading()),
            suggestions: RwSignal::new(ReadState::loading()),
            directories: RwSignal::new(ReadState::loading()),
            open: RwSignal::new(None),
            browse_path: RwSignal::new(String::new()),
            busy: RwSignal::new(false),
            notice: RwSignal::new(String::new()),
            failed: RwSignal::new(false),
        }
    }
    fn load(self, section: &'static str) {
        leptos::task::spawn_local(async move {
            let path = match section {
                "people" => "/people?limit=50",
                "candidates" => "/people/match-candidates",
                "folder" => "/people/notes-settings",
                _ => "/people/note-suggestions",
            };
            let reply = transport::get::<Value>(path).await;
            match section {
                "people" => {
                    self.people.set(ReadState::result(reply.and_then(|v| {
                        serde_json::from_value(v["people"].clone()).map_err(|_| ())
                    })))
                }
                "candidates" => self.candidates.set(ReadState::result(reply.and_then(|v| {
                    serde_json::from_value(v["candidates"].clone()).map_err(|_| ())
                }))),
                "folder" => {
                    self.folder.set(ReadState::result(reply.and_then(|v| {
                        serde_json::from_value(v["folder"].clone()).map_err(|_| ())
                    })))
                }
                _ => self.suggestions.set(ReadState::result(
                    reply.and_then(|v| v["enabled"].as_bool().ok_or(())),
                )),
            }
        });
    }
    fn reload(self) {
        for section in ["people", "candidates", "folder", "suggestions"] {
            self.load(section);
        }
    }
    fn show(self, open: Open) {
        self.notice.set(String::new());
        self.failed.set(false);
        self.open.set(Some(open));
    }
    fn close(self) {
        self.open.set(None);
    }
    fn close_when_done(self) -> Option<Callback<()>> {
        Some(Callback::new(move |_| self.close()))
    }
    fn busy(self) -> Signal<bool> {
        Signal::derive(move || self.busy.get())
    }
    fn has_folder(self) -> bool {
        self.folder.get().value.flatten().is_some()
    }
    fn browse(self, path: String) {
        self.browse_path.set(path.clone());
        self.directories.set(ReadState::loading());
        leptos::task::spawn_local(async move {
            let result = transport::get::<Value>(&format!(
                "/people/note-folders?path={}",
                transport::segment(&path)
            ))
            .await;
            self.directories.set(ReadState::result(result.and_then(|v| {
                serde_json::from_value(v["directories"].clone()).map_err(|_| ())
            })));
        });
    }
    fn mutate(
        self,
        method: &'static str,
        path: String,
        body: Value,
        success: &'static str,
        done: Option<Callback<()>>,
    ) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.notice.set(String::new());
        self.failed.set(false);
        leptos::task::spawn_local(async move {
            match transport::request::<Value>(method, &path, body).await {
                Ok(value) => {
                    let text = if path == "/people/notes/refresh" {
                        let mut text = format!(
                            "{} files found, {} people updated, {} files skipped, {} to review.",
                            value["discovered"],
                            value["projected"],
                            value["ignored"],
                            value["candidates"]
                        );
                        if value["ignored"].as_u64().unwrap_or(0) > 0 {
                            text.push_str(" Skipped files are not People notes.");
                        }
                        text
                    } else {
                        success.into()
                    };
                    self.notice.set(text);
                    if let Some(done) = done {
                        done.run(());
                    }
                    self.reload();
                }
                Err(()) => {
                    self.failed.set(true);
                    self.notice.set(
                        "That could not be saved. Check the notes folder, then try again.".into(),
                    );
                    if path == "/people/note-suggestions" {
                        self.load("suggestions");
                    } else if path.starts_with("/people/match-candidates/") {
                        self.notice.set("Could not finish this change. The list below shows the matches that still need review.".into());
                        self.load("candidates");
                    }
                }
            }
            self.busy.set(false);
        });
    }
}

#[component]
pub fn PeopleSettings() -> impl IntoView {
    let state = State::new();
    Effect::new(move |_| state.reload());
    view! {
        <main class="jds-page jds-page--settings">
            <Folder state/>
            <Matches state/>
            <People state/>
            {move || state.open.get().map(|open| match open {
                Open::Folder => view! {<FolderPicker state/>}.into_any(),
                Open::Add => view! {<AddPerson state/>}.into_any(),
                Open::Rename(person) => view! {<RenamePerson state person/>}.into_any(),
            })}
        </main>
    }
}

/// The outcome of the last change. A dialog shows it while open, the page otherwise.
#[component]
fn Notice(state: State, in_dialog: bool) -> impl IntoView {
    view! {<Show when=move || state.open.get().is_some() == in_dialog && !state.notice.get().is_empty()>
        <p class="jds-hint" class:jds-hint--error=move || state.failed.get()
            role=move || if state.failed.get() {"alert"} else {"status"}>{move || state.notice.get()}</p>
    </Show>}
}

#[component]
fn Loading(text: &'static str) -> impl IntoView {
    view! {<div class="jds-load" role="status">{text}</div>}
}

#[component]
fn Retry(error: Signal<bool>, label: &'static str, retry: Callback<()>) -> impl IntoView {
    view! {<Show when=move || error.get()><div class="jds-setting" role="alert">
        <span class="jds-hint jds-hint--error">{label}</span>
        <div class="jds-setting__control"><Button variant=ButtonVariant::Secondary size=ButtonSize::Small on_click=Callback::new(move |_| retry.run(()))>"Try again"</Button></div>
    </div></Show>}
}

#[component]
fn Folder(state: State) -> impl IntoView {
    let save_suggestions = Callback::new(move |enabled: bool| {
        state.mutate(
            "PUT",
            "/people/note-suggestions".into(),
            json!({ "enabled": enabled }),
            "Saved.",
            None,
        )
    });
    view! {<section class="jds-setting-section" aria-labelledby="people-notes-title">
        <div class="jds-setting-section__head"><h2 id="people-notes-title" class="jds-setting-section__title">"People notes"</h2></div>
        <Retry error=Signal::derive(move || state.folder.get().error) label="The notes folder could not be loaded." retry=Callback::new(move |_| state.load("folder"))/>
        <Show when=move || !state.folder.get().error>
            <div class="jds-setting">
                <span class="jds-setting__label">"Notes folder"<span class="jds-setting__detail people-path">{move || {
                    let folder = state.folder.get();
                    if folder.loading {"Loading".into()} else {folder.value.flatten().map_or("None chosen".into(), |path| folder_label(&path))}
                }}</span></span>
                <div class="jds-setting__control">
                    <Show when=move || state.has_folder()><Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=state.busy() on_click=Callback::new(move |_| state.mutate("PUT", "/people/notes-settings".into(), json!({"folder":null}), "Folder cleared.", None))>"Clear"</Button></Show>
                    <Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=Signal::derive(move || state.busy.get() || state.folder.get().loading) on_click=Callback::new(move |_| {state.browse(String::new()); state.show(Open::Folder)})>{move || if state.has_folder() {"Change"} else {"Choose"}}</Button>
                </div>
            </div>
        </Show>
        <Show when=move || state.has_folder()>
            <div class="jds-setting">
                <span class="jds-setting__label">"Read the folder again"</span>
                <div class="jds-setting__control"><Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=state.busy() on_click=Callback::new(move |_| state.mutate("POST", "/people/notes/refresh".into(), json!(null), "Folder read.", None))>"Refresh"</Button></div>
            </div>
        </Show>
        <Retry error=Signal::derive(move || state.suggestions.get().error) label="Note suggestions could not be loaded." retry=Callback::new(move |_| state.load("suggestions"))/>
        <Show when=move || !state.suggestions.get().error>
            <div class="jds-setting">
                <span class="jds-setting__label">"Suggest note updates"</span>
                <div class="jds-setting__control"><Switch aria_label="Suggest note updates"
                    checked=Signal::derive(move || state.suggestions.get().value.unwrap_or(true))
                    disabled=Signal::derive(move || state.busy.get() || state.suggestions.get().value.is_none())
                    on_change=save_suggestions/></div>
            </div>
        </Show>
        <Notice state in_dialog=false/>
    </section>}
}

#[component]
fn DialogHead(state: State, title: &'static str) -> impl IntoView {
    view! {<div class="jds-dialog__head"><div class="jds-dialog__heading"><h2 class="jds-dialog__title">{title}</h2>
    <button type="button" class="jds-iconbtn" aria-label="Close" on:click=move |_| state.close()>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" aria-hidden="true"><path d="M18 6 6 18M6 6l12 12"/></svg>
    </button></div></div>}
}

#[component]
fn FolderPicker(state: State) -> impl IntoView {
    let at_top = Signal::derive(move || state.browse_path.get().is_empty());
    view! {<Dialog title="Choose a notes folder" on_close=Callback::new(move |_| state.close())>
        <DialogHead state title="Choose a notes folder"/>
        <div class="jds-dialog__body people-picker">
            <Show when=move || !at_top.get()><div class="people-picker__at">
                <span class="jds-caption people-path">{move || folder_label(&state.browse_path.get())}</span>
                <Button variant=ButtonVariant::Quiet size=ButtonSize::Small on_click=Callback::new(move |_| state.browse(String::new()))>"All folders"</Button>
            </div></Show>
            <Notice state in_dialog=true/>
            <Retry error=Signal::derive(move || state.directories.get().error) label="That folder could not be opened." retry=Callback::new(move |_| state.browse(state.browse_path.get_untracked()))/>
            {move || { let folders = state.directories.get();
                if folders.loading { return view! {<Loading text="Loading folders"/>}.into_any(); }
                if folders.error { return ().into_any(); }
                let folders = folders.value.unwrap_or_default();
                if folders.is_empty() { return view! {<p class="jds-hint">{if at_top.get() {"No folders are available"} else {"No folders inside this one"}}</p>}.into_any(); }
                view! {<ul class="jds-rows">{folders.into_iter().map(|directory| view! {<li>
                    <button type="button" class="jds-rows__main" on:click=move |_| state.browse(directory.path.clone())><span class="jds-rows__title">{folder_label(&directory.name)}</span></button>
                </li>}).collect_view()}</ul>}.into_any()
            }}
        </div>
        <div class="jds-dialog__foot">
            <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_| state.close())>"Cancel"</Button>
            <Button disabled=Signal::derive(move || state.busy.get() || at_top.get()) on_click=Callback::new(move |_| state.mutate("PUT", "/people/notes-settings".into(), json!({"folder":state.browse_path.get_untracked()}), "Folder saved.", state.close_when_done()))>"Use this folder"</Button>
        </div>
    </Dialog>}
}

#[component]
fn Matches(state: State) -> impl IntoView {
    view! {<section class="jds-setting-section" aria-labelledby="people-review-title">
        <div class="jds-setting-section__head"><h2 id="people-review-title" class="jds-setting-section__title">"To review"</h2></div>
        <Retry error=Signal::derive(move || state.candidates.get().error) label="Suggested matches could not be loaded." retry=Callback::new(move |_| state.load("candidates"))/>
        {move || { let data = state.candidates.get();
            if data.loading { return view! {<Loading text="Loading suggested matches"/>}.into_any(); }
            if data.error { return ().into_any(); }
            let pending: Vec<_> = data.value.unwrap_or_default().into_iter().filter(|c| c.status == "pending").collect();
            if pending.is_empty() { return view! {<p class="jds-hint">"Nothing to review"</p>}.into_any(); }
            view! {<ul class="jds-rows">{pending.into_iter().map(|candidate| view! {<MatchRow state candidate/>}).collect_view()}</ul>}.into_any()
        }}
    </section>}
}

#[component]
fn MatchRow(state: State, candidate: Candidate) -> impl IntoView {
    let destructive = candidate.destructive();
    let detail = candidate.detail();
    let decide = |verb: &str| {
        format!(
            "/people/match-candidates/{}/{verb}",
            transport::segment(&candidate.id)
        )
    };
    let (accept, reject) = (decide("accept"), decide("reject"));
    view! {<li>
        <div class="jds-rows__main"><span class="jds-rows__title">{candidate.suggested_display_name.unwrap_or("Unnamed".into())}</span><span class="jds-rows__detail">{detail}</span></div>
        <div class="jds-rows__actions">
            <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=state.busy() on_click=Callback::new(move |_| state.mutate("POST", reject.clone(), json!(null), "Match rejected.", None))>"Reject"</Button>
            {if destructive {
                view! {<Button variant=ButtonVariant::Secondary size=ButtonSize::Small on_click=Callback::new(move |_| transport::chat())>"Review in chat"</Button>}.into_any()
            } else {
                view! {<Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=state.busy() on_click=Callback::new(move |_| state.mutate("POST", accept.clone(), json!(null), "Match accepted.", None))>"Accept"</Button>}.into_any()
            }}
        </div>
    </li>}
}

#[component]
fn People(state: State) -> impl IntoView {
    view! {<section class="jds-setting-section" aria-labelledby="people-list-title">
        <div class="jds-setting-section__head"><h2 id="people-list-title" class="jds-setting-section__title">"Your people"</h2>
            <Show when=move || state.has_folder()><Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=state.busy() on_click=Callback::new(move |_| state.show(Open::Add))>"Add a person"</Button></Show>
        </div>
        <Retry error=Signal::derive(move || state.people.get().error) label="Your people could not be loaded." retry=Callback::new(move |_| state.load("people"))/>
        {move || { let data = state.people.get();
            if data.loading { return view! {<Loading text="Loading your people"/>}.into_any(); }
            if data.error { return ().into_any(); }
            let people = data.value.unwrap_or_default();
            if people.is_empty() { return view! {<p class="jds-hint">{move || if state.has_folder() {"No people yet."} else {"No people yet. Choose a notes folder to add one."}}</p>}.into_any(); }
            view! {<ul class="jds-rows jds-rows--inline">{people.into_iter().map(|person| view! {<PersonRow state person/>}).collect_view()}</ul>}.into_any()
        }}
    </section>}
}

#[component]
fn PersonRow(state: State, person: Person) -> impl IntoView {
    let archive = format!("/people/{}/archive", transport::segment(&person.id));
    let summary = person
        .relationship_summary
        .clone()
        .or(person.context_summary.clone())
        .filter(|text| !text.is_empty());
    let archived = person.status == "archived";
    let status = (person.status != "active").then(|| {
        let text = person.status.replace('_', " ");
        text[..1].to_uppercase() + &text[1..]
    });
    let name = person.display_name.clone();
    let person = StoredValue::new(person);
    view! {<li>
        <div class="jds-rows__main"><span class="jds-rows__title">{name}</span>{summary.map(|text| view! {<span class="jds-rows__detail">{text}</span>})}</div>
        <div class="jds-rows__actions">
            {status.map(|status| view! {<Badge>{status}</Badge>})}
            <Show when=move || state.has_folder()>
                {(!archived).then(|| view! {<Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=state.busy() on_click={let archive = archive.clone(); Callback::new(move |_| state.mutate("POST", archive.clone(), json!(null), "Person archived.", None))}>"Archive"</Button>})}
                <Button variant=ButtonVariant::Secondary size=ButtonSize::Small disabled=state.busy() on_click=Callback::new(move |_| state.show(Open::Rename(person.get_value())))>"Rename"</Button>
            </Show>
        </div>
    </li>}
}

#[component]
fn RenamePerson(state: State, person: Person) -> impl IntoView {
    let name = RwSignal::new(person.display_name);
    let path = format!("/people/{}", transport::segment(&person.id));
    let unready = Signal::derive(move || state.busy.get() || name.get().trim().is_empty());
    view! {<Dialog title="Rename this person" on_close=Callback::new(move |_| state.close())>
        <DialogHead state title="Rename this person"/>
        <form on:submit=move |event| {
            event.prevent_default();
            if unready.get_untracked() { return; }
            state.mutate("PATCH", path.clone(), json!({"displayName":name.get_untracked().trim()}), "Name saved.", state.close_when_done());
        }>
            <div class="jds-dialog__body jds-form">
                <TextField id="person-name" label="Name" value=name/>
                <Notice state in_dialog=true/>
            </div>
            <DialogFoot state label="Save" disabled=unready/>
        </form>
    </Dialog>}
}

#[component]
fn AddPerson(state: State) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let unready = Signal::derive(move || state.busy.get() || name.get().trim().is_empty());
    view! {<Dialog title="Add a person" on_close=Callback::new(move |_| state.close())>
        <DialogHead state title="Add a person"/>
        <form on:submit=move |event| {
            event.prevent_default();
            if unready.get_untracked() { return; }
            let mut body = json!({"displayName":name.get_untracked().trim()});
            let address = email.get_untracked();
            if !address.trim().is_empty() { body["emails"] = json!([address.trim()]); }
            state.mutate("POST", "/people".into(), body, "Person added.", state.close_when_done());
        }>
            <div class="jds-dialog__body jds-form">
                <TextField id="person-name" label="Name" value=name/>
                <TextField id="person-email" label="Email" value=email/>
                <Notice state in_dialog=true/>
            </div>
            <DialogFoot state label="Add" disabled=unready/>
        </form>
    </Dialog>}
}

#[component]
fn TextField(id: &'static str, label: &'static str, value: RwSignal<String>) -> impl IntoView {
    view! {<Field><FormLabel control_id=id>{label}</FormLabel>
    <input id=id class="jds-input" autocomplete="off" prop:value=move || value.get() on:input=move |event| value.set(event_target_value(&event))/></Field>}
}

#[component]
fn DialogFoot(state: State, label: &'static str, disabled: Signal<bool>) -> impl IntoView {
    view! {<div class="jds-dialog__foot">
        <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_| state.close())>"Cancel"</Button>
        <Button kind=ButtonType::Submit disabled=disabled>{label}</Button>
    </div>}
}
