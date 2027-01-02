//! Settings / You / Devices: approve, rename and remove the browsers and apps that sign in.
//!
//! The server decides every action. This page only offers what the current browser may ask for.

use gloo_net::http::Method;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{
    ActionFailure, ActionState, ActionStore, Badge, Button, ButtonSize, ButtonVariant, Dialog,
    Field, FormLabel, PlanNote, StoredActionStatus,
};
use serde::Deserialize;
use serde_json::json;

use crate::pane_head::{PaneHead, SectionWait};
use crate::server_people::{row_busy, run, Ask, Change, Confirm, LinkedDevices};
use crate::you_settings::send;

const LIST: &str = "/api/me/devices";
const THIS: &str = "devices:this";
const WAITING: &str = "devices:waiting";
const APPROVED: &str = "devices:approved";
const POLL: std::time::Duration = std::time::Duration::from_secs(4);

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    label: String,
    kind: String,
    state: String,
    code: Option<String>,
    last_seen_at: Option<String>,
    current: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Mine {
    level: String,
    devices: Vec<Device>,
    agents_boxed: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Owned {
    owner_name: String,
    label: String,
    kind: String,
    last_seen_at: Option<String>,
}

#[derive(Deserialize)]
struct Everyone {
    devices: Vec<Owned>,
}

#[derive(Deserialize)]
struct Me {
    user: User,
}

#[derive(Deserialize)]
struct User {
    email: String,
}

fn kind(kind: &str) -> &'static str {
    match kind {
        "phone_app" => "Phone app",
        "desktop_app" => "Desktop app",
        _ => "Browser",
    }
}

fn seen(stamp: Option<&str>) -> String {
    stamp
        .and_then(|stamp| crate::dates::moment_after("Seen", stamp))
        .unwrap_or_else(|| "Never seen".into())
}

/// A six-digit code in two halves, so two screens are easy to compare.
fn spaced(code: &str) -> String {
    match (code.get(..3), code.get(3..)) {
        (Some(left), Some(right)) if code.len() == 6 => format!("{left} {right}"),
        _ => code.to_string(),
    }
}

fn server_command(email: &str, code: &str) -> String {
    format!("moss-server devices approve --account {email} --code {code} --instance DIR")
}

#[component]
pub fn DevicesPage(is_admin: bool) -> impl IntoView {
    let everyone = RwSignal::new(false);
    let linking = RwSignal::new(false);
    let close_link = Callback::new(move |_| linking.set(false));
    let tab = move |all: bool, label: &'static str| {
        view! {
            <button type="button" role="tab" class="jds-tabs__tab"
                aria-selected=move || (everyone.get() == all).to_string()
                on:click=move |_| everyone.set(all)>{label}</button>
        }
    };
    view! {
        <div class="catalog-page you-pane">
            <PaneHead title="Devices">
                <Button variant=ButtonVariant::Secondary size=ButtonSize::Small
                    on_click=Callback::new(move |_| linking.set(true))>"Link a device"</Button>
            </PaneHead>
            {is_admin.then(|| view! {
                <div class="jds-tabs__root">
                    <div class="jds-tabs__list" role="tablist">{tab(false, "Mine")}{tab(true, "Everyone")}</div>
                </div>
            })}
            {move || if everyone.get() {
                view! { <EveryoneList /> }.into_any()
            } else {
                view! { <MineList is_admin=is_admin /> }.into_any()
            }}
            {move || linking.get().then(|| view! {
                <Dialog title="Link a device" on_close=close_link>
                    <div class="jds-dialog__head">
                        <h2 class="jds-dialog__title">"Link a device"</h2>
                        <p class="jds-dialog__desc">"On the other device, sign in to Moss and open Settings, then Devices."</p>
                        <p class="jds-dialog__desc">"Choose Ask to approve, then match the code here."</p>
                    </div>
                    <div class="jds-dialog__foot">
                        <Button variant=ButtonVariant::Primary on_click=Callback::new(move |_| linking.set(false))>"Done"</Button>
                    </div>
                </Dialog>
            })}
        </div>
    }
}

#[component]
fn EveryoneList() -> impl IntoView {
    let found = RwSignal::new(None::<Result<Vec<Owned>, String>>);
    spawn_local(async move {
        let list = crate::api::get_json::<Everyone>("/api/admin/approved-devices").await;
        found.set(Some(list.map(|l| l.devices)));
    });
    move || {
        match found.get() {
        None => view! { <p class="jds-load" role="status">"Loading devices"</p> }.into_any(),
        Some(Err(_)) => view! { <SectionWait what="devices" failed=true /> }.into_any(),
        Some(Ok(list)) if list.is_empty() => {
            view! { <p class="jds-hint">"No approved devices"</p> }.into_any()
        }
        Some(Ok(list)) => view! {
            <ul class="jds-rows">
                {list.into_iter().map(|d| view! {
                    <li>
                        <div class="jds-rows__main">
                            <span class="jds-rows__title">{d.label}</span>
                            <span class="jds-rows__detail">
                                {format!("{} · {} · {}", d.owner_name, kind(&d.kind), seen(d.last_seen_at.as_deref()))}
                            </span>
                        </div>
                    </li>
                }).collect_view()}
            </ul>
        }
        .into_any(),
    }
    }
}

#[component]
fn MineList(is_admin: bool) -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let mine = RwSignal::new(None::<Result<Mine, String>>);
    let email = RwSignal::new(String::new());
    let asking = RwSignal::new(false);
    let approving = RwSignal::new(None::<Device>);
    let renaming = RwSignal::new(None::<Device>);
    let ask = RwSignal::new(None::<Ask>);

    let load = Callback::new(move |_| {
        spawn_local(async move {
            // The server command and Ask to approve need the email, so a failed read is retried.
            if email.try_with_untracked(String::is_empty) == Some(true) {
                if let Ok(me) = crate::api::get_json::<Me>("/api/me").await {
                    let _ = email.try_set(me.user.email);
                }
            }
            let fresh = crate::api::get_json::<Mine>(LIST).await;
            // A failed poll keeps the list already on screen.
            let shown = mine.try_with_untracked(|m| matches!(m, Some(Ok(_))));
            if fresh.is_err() && shown != Some(false) {
                return;
            }
            let _ = mine.try_maybe_update(|m| {
                let changed = m.as_ref() != Some(&fresh);
                if changed {
                    *m = Some(fresh);
                }
                (changed, ())
            });
        });
    });
    load.run(());
    if let Ok(handle) =
        leptos::leptos_dom::helpers::set_interval_with_handle(move || load.run(()), POLL)
    {
        on_cleanup(move || handle.clear());
    }

    let apply = Callback::new(move |change: Change| run(store, change, "Devices", load));
    let check = move |key: &'static str| {
        Callback::new(move |_| {
            store.set(key, ActionState::Idle);
            load.run(());
        })
    };

    let content = move |data: Mine| {
        let talk = data.level == "talk";
        let (approved, pending): (Vec<Device>, Vec<Device>) = data
            .devices
            .into_iter()
            .partition(|d| d.state == "approved");
        let total = approved.len();
        let approved_here = approved.iter().any(|d| d.current);
        let (here, others): (Vec<Device>, Vec<Device>) =
            pending.into_iter().partition(|d| d.current);

        // An approved browser still at Look asks again to repair its sign-in link.
        let this_device = (!approved_here || !talk).then(|| {
            let body = match here.into_iter().next() {
                Some(request) => {
                    let code = request.code.unwrap_or_default();
                    let cancel = Change {
                        key: THIS.into(),
                        method: Method::DELETE,
                        path: format!("{LIST}/request"),
                        body: None,
                        working: "Cancelling",
                        done: "Request cancelled".into(),
                    };
                    let shown = code.clone();
                    view! {
                        <p class="jds-keycode">{spaced(&code)}</p>
                        <p class="jds-hint" role="status">"Waiting for approval"</p>
                        <p class="jds-hint">"Can't reach an approved device? Run this on the server."</p>
                        <code class="jds-command">{move || server_command(&email.get(), &shown)}</code>
                        <div class="jds-setting-section__actions">
                            <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=row_busy(store, THIS.into())
                                on_click=Callback::new(move |_| apply.run(cancel.clone()))>"Cancel request"</Button>
                        </div>
                    }
                    .into_any()
                }
                None => view! {
                    <div class="jds-setting-section__actions">
                        <Button variant=ButtonVariant::Primary size=ButtonSize::Small
                            on_click=Callback::new(move |_| asking.set(true))>"Ask to approve"</Button>
                    </div>
                }
                .into_any(),
            };
            view! {
                <section class="jds-setting-section" aria-labelledby="devices-this">
                    <div class="jds-setting-section__head">
                        <h2 id="devices-this" class="jds-setting-section__title">"This device"</h2>
                    </div>
                    {body}
                    <StoredActionStatus key=THIS on_check=check(THIS) />
                </section>
            }
        });

        let waiting = (talk && !others.is_empty()).then(|| {
            let rows = others
                .into_iter()
                .map(|d| {
                    let deny = deny_change(&d);
                    let review = d.clone();
                    let busy = row_busy(store, WAITING.into());
                    view! {
                        <li>
                            <div class="jds-rows__main">
                                <span class="jds-rows__title">{d.label}</span>
                                <span class="jds-rows__detail">{kind(&d.kind)}</span>
                            </div>
                            <div class="jds-rows__actions">
                                <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=busy
                                    on_click=Callback::new(move |_| apply.run(deny.clone()))>"Deny"</Button>
                                <Button variant=ButtonVariant::Primary size=ButtonSize::Small disabled=busy
                                    on_click=Callback::new(move |_| approving.set(Some(review.clone())))>"Approve"</Button>
                            </div>
                        </li>
                    }
                })
                .collect_view();
            view! {
                <section class="jds-setting-section" aria-labelledby="devices-waiting">
                    <div class="jds-setting-section__head">
                        <h2 id="devices-waiting" class="jds-setting-section__title">"Waiting for you"</h2>
                    </div>
                    <ul class="jds-rows">{rows}</ul>
                </section>
            }
        });

        let rows = approved
            .into_iter()
            .map(|d| {
                let busy = row_busy(store, APPROVED.into());
                let renamed = d.clone();
                let mut desc = if d.current {
                    "This browser is signed out.".to_string()
                } else {
                    "It is signed out and must be approved again.".to_string()
                };
                if total == 1 {
                    desc.push_str(" It is your only approved device, so approving the next one takes your password and a command on the server.");
                }
                let remove = Ask {
                    title: format!("Remove {}?", d.label),
                    desc,
                    button: "Remove",
                    typed: None,
                    change: Change {
                        key: APPROVED.into(),
                        method: Method::DELETE,
                        path: format!("{LIST}/{}", d.id),
                        body: None,
                        working: "Removing",
                        done: format!("{} removed", d.label),
                    },
                };
                let detail = format!("{} · {}", kind(&d.kind), seen(d.last_seen_at.as_deref()));
                view! {
                    <li>
                        <div class="jds-rows__main">
                            <span class="jds-rows__title">
                                {d.label}
                                {d.current.then(|| view! { " " <Badge>"This browser"</Badge> })}
                            </span>
                            <span class="jds-rows__detail">{detail}</span>
                        </div>
                        {talk.then(|| view! {
                            <div class="jds-rows__actions">
                                <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=busy
                                    on_click=Callback::new(move |_| renaming.set(Some(renamed.clone())))>"Rename"</Button>
                                <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=busy
                                    on_click=Callback::new(move |_| ask.set(Some(remove.clone())))>"Remove"</Button>
                            </div>
                        })}
                    </li>
                }
            })
            .collect_view();

        view! {
            {(!data.agents_boxed).then(|| view! {
                <PlanNote>"Approving a device does not protect your agents on this server."</PlanNote>
            })}
            {this_device}
            {waiting}
            <StoredActionStatus key=WAITING on_check=check(WAITING) />
            <section class="jds-setting-section" aria-labelledby="devices-approved">
                <div class="jds-setting-section__head">
                    <h2 id="devices-approved" class="jds-setting-section__title">"Approved"</h2>
                </div>
                {if total == 0 {
                    view! { <p class="jds-hint">"No approved devices"</p> }.into_any()
                } else {
                    view! { <ul class="jds-rows">{rows}</ul> }.into_any()
                }}
                <StoredActionStatus key=APPROVED on_check=check(APPROVED) />
            </section>
        }
    };

    view! {
        {move || match mine.get() {
            None => view! { <p class="jds-load" role="status">"Loading devices"</p> }.into_any(),
            Some(Err(_)) => view! { <SectionWait what="devices" failed=true /> }.into_any(),
            Some(Ok(data)) => content(data).into_any(),
        }}
        <LinkedDevices is_admin=is_admin />
        <AskDialog open=asking email=email on_asked=load />
        <ApproveDialog device=approving reload=load />
        <RenameDialog device=renaming apply=apply />
        <Confirm ask=ask on_yes=apply />
    }
}

fn deny_change(device: &Device) -> Change {
    Change {
        key: WAITING.into(),
        method: Method::POST,
        path: format!("{LIST}/{}/deny", device.id),
        body: None,
        working: "Denying",
        done: format!("{} was denied", device.label),
    }
}

/// Signs in again with the password, then asks for this browser to be approved.
#[component]
fn AskDialog(
    open: RwSignal<bool>,
    email: RwSignal<String>,
    on_asked: Callback<()>,
) -> impl IntoView {
    let password = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let close = Callback::new(move |_| {
        password.set(String::new());
        error.set(None);
        open.set(false);
    });
    let submit = move || {
        if busy.get_untracked() || password.get_untracked().is_empty() {
            return;
        }
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            let credentials = json!({
                "email": email.get_untracked(),
                "password": password.get_untracked(),
            });
            let mut outcome =
                send(Method::POST, "/api/auth/sign-in/email", Some(credentials)).await;
            if outcome.is_ok() {
                outcome = send(Method::POST, &format!("{LIST}/request"), None).await;
            }
            let _ = busy.try_set(false);
            match outcome {
                Ok(_) => {
                    close.run(());
                    on_asked.run(());
                }
                Err(failure) => {
                    let text = match failure {
                        ActionFailure::Refused(text) => text,
                        ActionFailure::Unconfirmed => {
                            "No answer from the server. Try again.".into()
                        }
                    };
                    let _ = error.try_set(Some(text));
                }
            }
        });
    };
    move || {
        open.get().then(|| {
            view! {
                <Dialog title="Ask to approve" on_close=close>
                    <form on:submit=move |event| { event.prevent_default(); submit(); }>
                        <div class="jds-dialog__head">
                            <h2 class="jds-dialog__title">"Enter your password"</h2>
                        </div>
                        <div class="jds-dialog__body">
                        <Field>
                            <FormLabel control_id="device-password">"Password"</FormLabel>
                            <input id="device-password" class="jds-input" type="password"
                                autocomplete="current-password"
                                prop:value=move || password.get()
                                on:input=move |e| password.set(event_target_value(&e)) />
                        </Field>
                        {move || error.get().map(|text| view! {
                            <p class="jds-hint jds-hint--error" role="alert">{text}</p>
                        })}
                        </div>
                        <div class="jds-dialog__foot">
                            <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_| close.run(()))>"Cancel"</Button>
                            <Button variant=ButtonVariant::Primary disabled=busy
                                on_click=Callback::new(move |event: leptos::ev::MouseEvent| {
                                    event.prevent_default();
                                    submit();
                                })>"Ask to approve"</Button>
                        </div>
                    </form>
                </Dialog>
            }
        })
    }
}

/// Shows the waiting device's code. The person compares it with the other screen.
#[component]
fn ApproveDialog(device: RwSignal<Option<Device>>, reload: Callback<()>) -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let close = Callback::new(move |_| device.set(None));
    move || {
        device.get().map(|d| {
            let code = d.code.clone().unwrap_or_default();
            let deny = deny_change(&d);
            let approve = Change {
                key: WAITING.into(),
                method: Method::POST,
                path: format!("{LIST}/{}/approve", d.id),
                body: Some(json!({ "code": code })),
                working: "Approving",
                done: format!("{} approved", d.label),
            };
            view! {
                <Dialog title="Approve this device?" on_close=close>
                    <div class="jds-dialog__head">
                        <h2 class="jds-dialog__title">"Approve this device?"</h2>
                        <p class="jds-dialog__desc">{format!("{} · {}", d.label, kind(&d.kind))}</p>
                    </div>
                    <div class="jds-dialog__body">
                        <p class="jds-keycode">{spaced(&code)}</p>
                    </div>
                    <div class="jds-dialog__foot">
                        <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_| {
                            device.set(None);
                            run(store, deny.clone(), "Devices", reload);
                        })>"Deny"</Button>
                        <Button variant=ButtonVariant::Primary on_click=Callback::new(move |_| {
                            device.set(None);
                            run(store, approve.clone(), "Devices", reload);
                        })>"Codes match, approve"</Button>
                    </div>
                </Dialog>
            }
        })
    }
}

#[component]
fn RenameDialog(device: RwSignal<Option<Device>>, apply: Callback<Change>) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let close = Callback::new(move |_| device.set(None));
    move || {
        device.get().map(|d| {
            name.set(d.label.clone());
            let path = format!("{LIST}/{}", d.id);
            let save = Callback::new(move |_| {
                let label = name.get_untracked().trim().to_string();
                if label.is_empty() {
                    return;
                }
                device.set(None);
                apply.run(Change {
                    key: APPROVED.into(),
                    method: Method::PATCH,
                    path: path.clone(),
                    body: Some(json!({ "label": label })),
                    working: "Saving",
                    done: format!("Renamed to {label}"),
                });
            });
            let enter = save;
            view! {
                <Dialog title="Rename device" on_close=close>
                    <form on:submit=move |event| { event.prevent_default(); enter.run(()); }>
                        <div class="jds-dialog__head">
                            <h2 class="jds-dialog__title">"Rename device"</h2>
                        </div>
                        <div class="jds-dialog__body">
                        <Field>
                            <FormLabel control_id="device-name">"Name"</FormLabel>
                            <input id="device-name" class="jds-input" autocomplete="off"
                                prop:value=move || name.get()
                                on:input=move |e| name.set(event_target_value(&e)) />
                        </Field>
                        </div>
                        <div class="jds-dialog__foot">
                            <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_| device.set(None))>"Cancel"</Button>
                            <Button variant=ButtonVariant::Primary on_click=Callback::new(move |event: leptos::ev::MouseEvent| {
                                event.prevent_default();
                                save.run(());
                            })>"Save"</Button>
                        </div>
                    </form>
                </Dialog>
            }
        })
    }
}
