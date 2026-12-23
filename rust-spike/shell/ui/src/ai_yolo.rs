//! Admin auto-approve (YOLO mode) controls on Settings / AI, ported from Node's
//! `settings-yolo-admin-group.tsx`. Each person's own switch lives on You / Assistant.
use gloo_net::http::Request;
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{Button, ButtonSize, ButtonVariant, Switch};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YoloAdminUser {
    id: String,
    email: String,
    name: Option<String>,
    status: String,
    is_instance_admin: bool,
    is_bootstrap_owner: bool,
    yolo_allowed: bool,
    yolo_enabled: bool,
    yolo_active: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YoloAdminResponse {
    instance_enabled: bool,
    users: Vec<YoloAdminUser>,
}

async fn send_json<T: for<'de> Deserialize<'de>>(
    method: &str,
    path: &str,
    body: Value,
) -> Result<T, String> {
    let builder = if method == "PUT" {
        Request::put(path)
    } else {
        Request::post(path)
    };
    let response = builder
        .json(&body)
        .map_err(|_| "Check the setting and try again.".to_string())?
        .send()
        .await
        .map_err(|_| "Connection unavailable. Try again.".to_string())?;
    if !response.ok() {
        let value: Value = response.json().await.unwrap_or_default();
        return Err(value["message"]
            .as_str()
            .unwrap_or("Auto-approve settings could not be saved.")
            .to_string());
    }
    response
        .json()
        .await
        .map_err(|_| "Auto-approve settings could not be loaded.".to_string())
}

fn role_label(user: &YoloAdminUser) -> &'static str {
    if user.is_bootstrap_owner {
        "Owner"
    } else if user.is_instance_admin {
        "Admin"
    } else {
        "Member"
    }
}

#[component]
pub fn YoloSettings(#[prop(into)] is_admin: Signal<bool>) -> impl IntoView {
    let admin_view = RwSignal::new(None::<YoloAdminResponse>);
    let pending = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let confirm_instance = RwSignal::new(false);

    let reload = Callback::new(move |()| {
        let admin_now = is_admin.get_untracked();
        spawn_local(async move {
            if admin_now {
                if let Ok(v) = crate::api::get_json::<YoloAdminResponse>("/api/admin/yolo").await {
                    admin_view.set(Some(v));
                }
            }
        });
    });

    Effect::new(move |_| {
        let _ = is_admin.get();
        reload.run(());
    });

    let apply_instance = Callback::new(move |next: bool| {
        if pending.get_untracked() {
            return;
        }
        confirm_instance.set(false);
        pending.set(true);
        error.set(None);
        spawn_local(async move {
            match send_json::<YoloAdminResponse>(
                "PUT",
                "/api/admin/yolo/instance",
                json!({ "enabled": next }),
            )
            .await
            {
                Ok(v) => {
                    admin_view.set(Some(v));
                    reload.run(());
                }
                Err(e) => error.set(Some(e)),
            }
            pending.set(false);
        });
    });

    let allow_all = Callback::new(move |_| {
        if pending.get_untracked() {
            return;
        }
        pending.set(true);
        error.set(None);
        spawn_local(async move {
            match send_json::<YoloAdminResponse>("POST", "/api/admin/yolo/allow-all", json!({}))
                .await
            {
                Ok(v) => {
                    admin_view.set(Some(v));
                    reload.run(());
                }
                Err(e) => error.set(Some(e)),
            }
            pending.set(false);
        });
    });

    view! {
        <Show when=move || is_admin.get()>
            <section class="jds-setting-section">
                <div class="jds-setting-section__head">
                    <h2 class="jds-setting-section__title">"Auto-approve actions"</h2>
                </div>
                {move || error.get().map(|e| view! { <p class="jds-hint jds-hint--error" role="alert">{e}</p> })}

                <Show when=move || is_admin.get()>
                    <div class="catalog-row">
                        <div>
                            <strong>"Allow on this server"</strong>
                            <p class="jds-caption">"Off overrides each person's own choice."</p>
                        </div>
                        <div class="catalog-actions">
                            <Switch
                                aria_label="Auto-approve actions for this instance"
                                checked=Signal::derive(move || admin_view.get().is_some_and(|v| v.instance_enabled))
                                disabled=pending
                                on_change=Callback::new(move |next: bool| {
                                    if next {
                                        confirm_instance.set(true);
                                    } else {
                                        apply_instance.run(false);
                                    }
                                })
                            />
                        </div>
                    </div>
                    <Show when=move || confirm_instance.get()>
                        <div class="catalog-row" role="region" aria-label="Confirm instance auto-approve">
                            <p class="jds-caption">"Turn on auto-approve actions for this instance? This also turns on auto-approve for your admin account so writes run without asking even after reading outside content. Each person is still asked before deleting and sending outside, unless they turn that off under You / Assistant."</p>
                            <div class="catalog-actions">
                                <Button variant=ButtonVariant::Quiet disabled=pending on_click=Callback::new(move |_| confirm_instance.set(false))>"Cancel"</Button>
                                <Button variant=ButtonVariant::Danger disabled=pending on_click=Callback::new(move |_| apply_instance.run(true))>"Turn on"</Button>
                            </div>
                        </div>
                    </Show>
                    <div class="catalog-row">
                        <div>
                            <strong>"Allow all current members"</strong>
                            <p class="jds-caption">"New accounts start off."</p>
                        </div>
                        <div class="catalog-actions">
                            <Button variant=ButtonVariant::Quiet size=ButtonSize::Small disabled=pending on_click=allow_all>"Allow all"</Button>
                        </div>
                    </div>
                    <For
                        each=move || {
                            admin_view
                                .get()
                                .map(|v| {
                                    v.users
                                        .into_iter()
                                        .filter(|u| u.status == "active" && !u.is_instance_admin)
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default()
                        }
                        key=|u| format!("{}:{}", u.id, u.yolo_allowed)
                        let:user
                    >
                        {
                            let uid = user.id.clone();
                            let next_allowed = !user.yolo_allowed;
                            let label = user.name.clone().unwrap_or_else(|| user.email.clone());
                            let desc = format!(
                                "{} · {}{}",
                                role_label(&user),
                                if user.yolo_enabled { "self-enabled" } else { "self off" },
                                if user.yolo_active { " · active" } else { "" }
                            );
                            let action_label = if user.yolo_allowed { "Remove" } else { "Allow" };
                            view! {
                                <div class="catalog-row">
                                    <div>
                                        <strong>{label}</strong>
                                        <p class="jds-caption">{desc}</p>
                                    </div>
                                    <div class="catalog-actions">
                                        <Button
                                            variant=ButtonVariant::Quiet size=ButtonSize::Small
                                            disabled=pending
                                            on_click=Callback::new(move |_| {
                                                if pending.get_untracked() {
                                                    return;
                                                }
                                                let uid = uid.clone();
                                                pending.set(true);
                                                error.set(None);
                                                spawn_local(async move {
                                                    match send_json::<YoloAdminResponse>(
                                                        "PUT",
                                                        &format!("/api/admin/yolo/users/{uid}"),
                                                        json!({ "allowed": next_allowed }),
                                                    )
                                                    .await
                                                    {
                                                        Ok(v) => {
                                                            admin_view.set(Some(v));
                                                            reload.run(());
                                                        }
                                                        Err(e) => error.set(Some(e)),
                                                    }
                                                    pending.set(false);
                                                });
                                            })
                                        >
                                            {action_label}
                                        </Button>
                                    </div>
                                </div>
                            }
                        }
                    </For>
                </Show>
            </section>
        </Show>
    }
}
