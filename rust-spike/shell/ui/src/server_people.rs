//! Settings / This server: the People and Devices panes.
//!
//! People is admin-only and shows names, roles and status, never anyone's data. Devices lists
//! every linked device for an admin and only the actor's own for a member. A change that keeps its
//! row reports on that row; one that drops the row (approve, reject, remove) reports on its section.
//! Every destructive change asks first, and the ones that cut a person off ask for their name.

use gloo_net::http::Method;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{
    ActionState, ActionStore, Button, ButtonSize, ButtonVariant, Dialog, Field, FormLabel, Masthead,
    Segmented, StoredActionStatus, Switch,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::you_settings::{busy, send, Row};

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Person {
    id: String,
    name: String,
    is_instance_admin: bool,
    status: String,
    is_bootstrap_owner: bool,
    #[serde(default)]
    is_you: bool,
}

#[derive(Deserialize)]
struct People {
    users: Vec<Person>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Registration {
    enabled: bool,
    requires_approval: bool,
}

#[derive(Deserialize)]
struct RegistrationView {
    registration: Registration,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    display_name: String,
    platform: String,
    #[serde(default)]
    owner_name: Option<String>,
    last_contact_at: Option<String>,
}

#[derive(Deserialize)]
struct Devices {
    devices: Vec<Device>,
}

/// One change waiting on a yes in the confirm dialog.
#[derive(Clone)]
struct Ask {
    title: String,
    desc: String,
    button: &'static str,
    /// The name the person must type before the button works.
    typed: Option<String>,
    change: Change,
}

/// One request against a row, with the words its status line shows.
#[derive(Clone)]
struct Change {
    key: String,
    method: Method,
    path: String,
    body: Option<Value>,
    working: &'static str,
    done: String,
}

const WAITING: &str = "people:waiting";
const LINKED: &str = "devices:linked";

#[component]
fn ServerHead(#[prop(into)] title: String) -> impl IntoView {
    view! { <Masthead title=title compact=true eyebrow="Settings / This server" /> }
}

fn row_busy(store: ActionStore, key: String) -> Signal<bool> {
    Signal::derive(move || matches!(store.state(&key).get(), ActionState::Working(_)))
}

/// Runs one change and reloads the list when it lands.
fn run(store: ActionStore, change: Change, place: &'static str, reload: Callback<()>) {
    if store.is_busy(&change.key) {
        return;
    }
    store.working(&change.key, change.working);
    spawn_local(async move {
        let outcome = send(change.method, &change.path, change.body).await;
        let ok = outcome.is_ok();
        store.finish(&change.key, outcome.map(|_| change.done), "Changed", true, place);
        if ok {
            reload.run(());
        }
    });
}

fn seen(stamp: Option<&str>) -> String {
    let Some(stamp) = stamp else {
        return "Never seen".into();
    };
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_str(stamp));
    if date.get_time().is_nan() {
        return "Never seen".into();
    }
    let options = js_sys::Object::new();
    for (key, value) in [("month", "short"), ("day", "numeric"), ("hour", "numeric"), ("minute", "2-digit")] {
        let _ = js_sys::Reflect::set(&options, &key.into(), &value.into());
    }
    let text: String = date.to_locale_string("default", &options).into();
    format!("Seen {text}")
}

fn kind(platform: &str) -> &'static str {
    match platform {
        "macos" => "Mac",
        "android" => "Android phone",
        _ => "Device",
    }
}

fn role(p: &Person) -> &'static str {
    match (p.is_bootstrap_owner, p.is_instance_admin) {
        (true, _) => "Owner",
        (false, true) => "Admin",
        (false, false) => "Member",
    }
}

#[component]
fn Confirm(ask: RwSignal<Option<Ask>>, on_yes: Callback<Change>) -> impl IntoView {
    let typing = RwSignal::new(String::new());
    let close = Callback::new(move |_| ask.set(None));
    move || {
        ask.get().map(|a| {
            typing.set(String::new());
            let change = a.change.clone();
            let need = a.typed.clone();
            let field = need.clone().map(|name| view! {
                <Field>
                    <FormLabel control_id="confirm-name">{format!("Type {name} to confirm")}</FormLabel>
                    <input id="confirm-name" class="jds-input" autocomplete="off"
                        placeholder="Type the name to confirm"
                        prop:value=move || typing.get()
                        on:input=move |e| typing.set(event_target_value(&e)) />
                </Field>
            });
            let blocked = Signal::derive(move || need.as_deref().is_some_and(|n| typing.get().trim() != n));
            view! {
                <Dialog title=a.title.clone() on_close=close>
                    <div class="jds-dialog__head">
                        <h2 class="jds-dialog__title">{a.title.clone()}</h2>
                        <p class="jds-dialog__desc">{a.desc.clone()}</p>
                    </div>
                    {field}
                    <div class="jds-dialog__foot">
                        <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_| ask.set(None))>"Cancel"</Button>
                        <Button variant=ButtonVariant::Danger disabled=blocked on_click=Callback::new(move |_| {
                            if blocked.get_untracked() {
                                return;
                            }
                            ask.set(None);
                            on_yes.run(change.clone());
                        })>
                            {a.button}
                        </Button>
                    </div>
                </Dialog>
            }
        })
    }
}

#[component]
pub fn PeoplePane() -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let people = RwSignal::new(None::<Result<Vec<Person>, String>>);
    let signup = RwSignal::new(None::<Registration>);
    let ask = RwSignal::new(None::<Ask>);

    let load = Callback::new(move |_| {
        spawn_local(async move {
            let list = crate::api::get_json::<People>("/api/admin/users").await;
            people.set(Some(list.map(|l| l.users)));
        });
    });
    let load_signup = move || {
        spawn_local(async move {
            if let Ok(view) = crate::api::get_json::<RegistrationView>("/api/admin/registration").await {
                signup.set(Some(view.registration));
            }
        });
    };
    load.run(());
    load_signup();

    let apply = Callback::new(move |change: Change| run(store, change, "People", load));
    let save_signup = move |body: Value, done: &'static str| {
        let key = "people:signup";
        if store.is_busy(key) {
            return;
        }
        store.working(key, "Saving");
        spawn_local(async move {
            let outcome = send(Method::PUT, "/api/admin/registration", Some(body)).await;
            if let Ok(view) = outcome.as_ref() {
                if let Ok(v) = serde_json::from_value::<RegistrationView>(view.clone()) {
                    signup.set(Some(v.registration));
                }
            }
            store.finish(key, outcome.map(|_| done.to_string()), "Saved", true, "People");
        });
    };

    let change = |p: &Person, action: &str, working: &'static str, done: String| Change {
        key: format!("people:{}", p.id),
        method: Method::POST,
        path: format!("/api/admin/users/{}/{action}", p.id),
        body: None,
        working,
        done,
    };

    let member_row = move |p: Person| {
        let key = format!("people:{}", p.id);
        let active = p.status == "active";
        let state = if active { "Active" } else { "Deactivated" };
        let meta = format!("{} · {state}", role(&p));
        // The server refuses changes to the owner and to yourself, so those rows offer none.
        let locked = p.is_you || p.is_bootstrap_owner;
        let disabled = row_busy(store, key.clone());
        let name = if p.is_you { format!("{} (you)", p.name) } else { p.name.clone() };
        let actions = (!locked).then(|| {
            let promote = change(&p, "promote", "Saving", format!("{} is an admin", p.name));
            let demote = Ask {
                title: format!("Remove {} as admin?", p.name),
                desc: "They keep their account and lose server settings.".into(),
                button: "Remove admin",
                typed: None,
                change: change(&p, "demote", "Saving", format!("{} is a member", p.name)),
            };
            let deactivate = Ask {
                title: format!("Deactivate {}?", p.name),
                desc: format!("{} is signed out everywhere and cannot sign in until reactivated.", p.name),
                button: "Deactivate",
                typed: Some(p.name.clone()),
                change: change(&p, "deactivate", "Deactivating", format!("{} is deactivated", p.name)),
            };
            let reactivate = change(&p, "reactivate", "Reactivating", format!("{} is active", p.name));
            let sign_out = Ask {
                title: format!("Sign {} out?", p.name),
                desc: "Every browser and linked device they use is signed out.".into(),
                button: "Sign out",
                typed: None,
                change: change(&p, "revoke-sessions", "Signing out", format!("{} is signed out", p.name)),
            };
            let admin = p.is_instance_admin;
            view! {
                <div class="you-item__actions">
                    {active.then(|| if admin {
                        view! { <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=disabled
                            on_click=Callback::new(move |_| ask.set(Some(demote.clone())))>"Remove admin"</Button> }.into_any()
                    } else {
                        view! { <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=disabled
                            on_click=Callback::new(move |_| apply.run(promote.clone()))>"Make admin"</Button> }.into_any()
                    })}
                    {active.then(|| view! {
                        <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=disabled
                            on_click=Callback::new(move |_| ask.set(Some(sign_out.clone())))>"Sign out"</Button>
                    })}
                    {if active {
                        view! { <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=disabled
                            on_click=Callback::new(move |_| ask.set(Some(deactivate.clone())))>"Deactivate"</Button> }.into_any()
                    } else {
                        view! { <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=disabled
                            on_click=Callback::new(move |_| apply.run(reactivate.clone()))>"Reactivate"</Button> }.into_any()
                    }}
                </div>
            }
        });
        let k = key.clone();
        view! {
            <li class="you-item">
                <div class="you-item__main">
                    <span class="you-item__name">{name}</span>
                    <span class="you-item__meta">{meta}</span>
                    <StoredActionStatus key=key
                        on_check=Callback::new(move |_| { store.set(&k, ActionState::Idle); load.run(()); }) />
                </div>
                {actions}
            </li>
        }
    };

    // Approve and reject both move the row out of this list, so they report on the section.
    let pending_row = move |p: Person| {
        let disabled = row_busy(store, WAITING.to_string());
        let section = |mut c: Change| { c.key = WAITING.into(); c };
        let approve = section(change(&p, "approve", "Approving", format!("{} approved. They can sign in now.", p.name)));
        let reject = Ask {
            title: format!("Reject {}?", p.name),
            desc: "Their sign-up is deleted. They can sign up again.".into(),
            button: "Reject",
            typed: Some(p.name.clone()),
            change: section(change(&p, "reject", "Rejecting", format!("{} was rejected", p.name))),
        };
        view! {
            <li class="you-item">
                <div class="you-item__main">
                    <span class="you-item__name">{p.name.clone()}</span>
                    <span class="you-item__meta">"Waiting for approval"</span>
                </div>
                <div class="you-item__actions">
                    <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=disabled
                        on_click=Callback::new(move |_| ask.set(Some(reject.clone())))>"Reject"</Button>
                    <Button variant=ButtonVariant::Primary size=ButtonSize::Small disabled=disabled
                        on_click=Callback::new(move |_| apply.run(approve.clone()))>"Approve"</Button>
                </div>
            </li>
        }
    };

    let split = Memo::new(move |_| {
        people.get().map(|r| {
            r.map(|list| {
                let (waiting, members): (Vec<_>, Vec<_>) =
                    list.into_iter().partition(|p| p.status == "pending");
                (members, waiting)
            })
        })
    });
    let signup_busy = busy(store, "people:signup");

    view! {
        <div class="you-pane">
            <ServerHead title="People" />
            {move || match split.get() {
                None => ().into_any(),
                Some(Err(message)) => view! { <p class="form-error">{message}</p> }.into_any(),
                Some(Ok((members, waiting))) => view! {
                    <section class="you-section" aria-labelledby="people-members">
                        <div class="you-section__head">
                            <h2 id="people-members" class="you-section__title">"Members"</h2>
                        </div>
                        <ul class="you-items">{members.into_iter().map(member_row).collect_view()}</ul>
                    </section>
                    <section class="you-section" aria-labelledby="people-waiting">
                        <div class="you-section__head">
                            <h2 id="people-waiting" class="you-section__title">"Waiting for approval"</h2>
                        </div>
                        {if waiting.is_empty() {
                            view! { <p class="jds-caption">"No one is waiting."</p> }.into_any()
                        } else {
                            view! { <ul class="you-items">{waiting.into_iter().map(pending_row).collect_view()}</ul> }.into_any()
                        }}
                        <StoredActionStatus key=WAITING
                            on_check=Callback::new(move |_| { store.set(WAITING, ActionState::Idle); load.run(()); }) />
                    </section>
                }.into_any(),
            }}
            <section class="you-section" aria-labelledby="people-signup">
                <div class="you-section__head">
                    <h2 id="people-signup" class="you-section__title">"Sign-ups"</h2>
                </div>
                <Row label="New sign-ups">
                    <Switch aria_label="Allow new sign-ups"
                        checked=Signal::derive(move || signup.get().is_some_and(|r| r.enabled))
                        disabled=Signal::derive(move || signup_busy.get() || signup.get().is_none())
                        on_change=Callback::new(move |on: bool| save_signup(
                            json!({ "enabled": on }),
                            if on { "Sign-ups allowed" } else { "Sign-ups stopped" },
                        )) />
                </Row>
                <Row label="New accounts">
                    <Segmented aria_label="New accounts"
                        value=Signal::derive(move || match signup.get() {
                            Some(r) if !r.requires_approval => "open".to_string(),
                            _ => "approval".to_string(),
                        })
                        options=vec![
                            ("approval".into(), "Need approval".into()),
                            ("open".into(), "Join straight away".into()),
                        ]
                        disabled=Signal::derive(move || signup_busy.get() || signup.get().is_none())
                        on_change=Callback::new(move |choice: String| {
                            let approval = choice != "open";
                            save_signup(
                                json!({ "requiresApproval": approval }),
                                if approval { "New accounts need approval" } else { "New accounts join straight away" },
                            )
                        }) />
                </Row>
                <StoredActionStatus key="people:signup"
                    on_check=Callback::new(move |_| { store.set("people:signup", ActionState::Idle); load_signup(); }) />
            </section>
            <Confirm ask=ask on_yes=apply />
        </div>
    }
}

#[component]
pub fn DevicesPane(is_admin: bool) -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let devices = RwSignal::new(None::<Result<Vec<Device>, String>>);
    let ask = RwSignal::new(None::<Ask>);
    // Admins see and remove every device; members reach only their own through the owner routes.
    let base = if is_admin { "/api/admin/devices" } else { "/api/m/meetings/devices" };

    let load = Callback::new(move |_| {
        spawn_local(async move {
            let list = crate::api::get_json::<Devices>(base).await;
            devices.set(Some(list.map(|l| l.devices)));
        });
    });
    load.run(());
    let apply = Callback::new(move |change: Change| run(store, change, "Devices", load));

    let row = move |d: Device| {
        let disabled = row_busy(store, LINKED.to_string());
        let mut meta = vec![kind(&d.platform).to_string()];
        if is_admin {
            if let Some(owner) = d.owner_name.clone() {
                meta.push(owner);
            }
        }
        meta.push(seen(d.last_contact_at.as_deref()));
        let remove = Ask {
            title: format!("Remove {}?", d.display_name),
            desc: "It is signed out and must be linked again to reconnect.".into(),
            button: "Remove",
            typed: None,
            change: Change {
                key: LINKED.into(),
                method: Method::DELETE,
                path: format!("{base}/{}", d.id),
                body: None,
                working: "Removing",
                done: format!("{} removed. It is signed out.", d.display_name),
            },
        };
        view! {
            <li class="you-item">
                <div class="you-item__main">
                    <span class="you-item__name">{d.display_name.clone()}</span>
                    <span class="you-item__meta">{meta.join(" · ")}</span>
                </div>
                <div class="you-item__actions">
                    <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=disabled
                        on_click=Callback::new(move |_| ask.set(Some(remove.clone())))>"Remove"</Button>
                </div>
            </li>
        }
    };

    view! {
        <div class="you-pane">
            <ServerHead title="Devices" />
            <section class="you-section" aria-labelledby="devices-linked">
                <div class="you-section__head">
                    <h2 id="devices-linked" class="you-section__title">"Linked"</h2>
                </div>
                {move || match devices.get() {
                    None => ().into_any(),
                    Some(Err(message)) => view! { <p class="form-error">{message}</p> }.into_any(),
                    Some(Ok(list)) if list.is_empty() => view! {
                        <p class="jds-caption">"No devices linked."</p>
                    }.into_any(),
                    Some(Ok(list)) => view! {
                        <ul class="you-items">{list.into_iter().map(row).collect_view()}</ul>
                    }.into_any(),
                }}
                <StoredActionStatus key=LINKED
                    on_check=Callback::new(move |_| { store.set(LINKED, ActionState::Idle); load.run(()); }) />
            </section>
            <Confirm ask=ask on_yes=apply />
        </div>
    }
}
