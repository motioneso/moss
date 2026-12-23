//! Account choices and distinct admin configuration controls.
use crate::module_catalog;
use leptos::{prelude::*, task::spawn_local};
use moss_module_ui::{
    ActionFailure, ActionState, ActionStore, Badge, Button, ButtonSize, ButtonVariant,
    StoredActionStatus, Switch,
};
use moss_shell_contract::catalog_view::{ModuleControl, ModuleView};

/// Policy switches share one saved object, so only one may save at a time, and none while
/// an earlier save is unconfirmed.
const POLICY_KEYS: [&str; 2] = ["automatic", "quietTime"];

fn policy_locked(store: ActionStore) -> bool {
    POLICY_KEYS.iter().any(|k| {
        matches!(
            store.state(&format!("modules:policy:{k}")).get(),
            ActionState::Working(_) | ActionState::Unknown
        )
    })
}

/// Flips one module switch and records the outcome on `key`. The switch shows the change at
/// once and goes back to `previous` if the server refuses it.
#[allow(clippy::too_many_arguments)]
fn flip(
    store: ActionStore,
    key: String,
    place: String,
    id: String,
    everyone: bool,
    next: bool,
    previous: bool,
    enabled: RwSignal<bool>,
    reload: Callback<()>,
) {
    enabled.set(next);
    store.working(&key, "Saving");
    spawn_local(async move {
        let outcome = module_catalog::switch(&id, everyone, next).await;
        let ok = outcome.is_ok();
        if let Err(ActionFailure::Refused(_)) = outcome {
            enabled.set(previous);
        }
        let scope = if everyone { "everyone" } else { "you" };
        let state = if next { "on" } else { "off" };
        store.finish(
            &key,
            outcome.map(|_| format!("{place} {state} for {scope}")),
            "Saved",
            true,
            &place,
        );
        if ok {
            reload.run(());
        }
    });
}

#[component]
pub fn AccountSwitch(module: ModuleView, reload: Callback<()>) -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let enabled = RwSignal::new(module.enabled.unwrap_or(false));
    let key = StoredValue::new(format!("module:{}:{}:you", module.source, module.id));
    let id = StoredValue::new(module.id);
    let name = StoredValue::new(module.name.clone());
    let disabled = !module.supports_user_disable
        || module.status == "Blocked"
        || module.status == "Off for everyone";
    let busy = Signal::derive(move || {
        matches!(store.state(&key.get_value()).get(), ActionState::Working(_))
    });
    let run = move |next: bool| {
        if store.is_busy(&key.get_value()) {
            return;
        }
        let previous = enabled.get_untracked();
        flip(
            store,
            key.get_value(),
            name.get_value(),
            id.get_value(),
            false,
            next,
            previous,
            enabled,
            reload,
        );
    };
    view! {
        <div class="catalog-choice">
            <Switch aria_label=format!("{} on for you",module.name) checked=enabled disabled=Signal::derive(move ||disabled || busy.get())
                on_change=Callback::new(run)/>
            <StoredActionStatus key=key.get_value()
                on_retry=Callback::new(move |_| run(!enabled.get_untracked()))
                on_check=Callback::new(move |_| {
                    // The reloaded switch shows what the server kept.
                    store.set(&key.get_value(), ActionState::Idle);
                    reload.run(());
                })/>
        </div>
    }
}
#[component]
pub fn ServerControl(
    module: ModuleView,
    control: ModuleControl,
    reload: Callback<()>,
) -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let enabled = RwSignal::new(control.on_for_everyone);
    let key = StoredValue::new(format!("module:{}:{}:everyone", module.source, module.id));
    let id = StoredValue::new(module.id);
    let name = StoredValue::new(module.name.clone());
    let busy = Signal::derive(move || {
        matches!(store.state(&key.get_value()).get(), ActionState::Working(_))
    });
    let run = move |next: bool| {
        if store.is_busy(&key.get_value()) {
            return;
        }
        let previous = enabled.get_untracked();
        flip(
            store,
            key.get_value(),
            name.get_value(),
            id.get_value(),
            true,
            next,
            previous,
            enabled,
            reload,
        );
    };
    view! {
        <div class="catalog-row">
            <div><strong>{module.name.clone()}</strong><p class="jds-caption">{format!("{} · All accounts",crate::module_catalog::maker("",&module.source_name))}</p></div>
            <div class="catalog-actions">
                <Badge>{move ||if enabled.get(){"On for everyone"}else{"Off for everyone"}}</Badge>
                <Switch aria_label=format!("{} on for everyone",module.name) checked=enabled disabled=busy on_change=Callback::new(run)/>
            </div>
            <StoredActionStatus key=key.get_value()
                on_retry=Callback::new(move |_| run(!enabled.get_untracked()))
                on_check=Callback::new(move |_| {
                    // The reloaded switch shows what the server kept.
                    store.set(&key.get_value(), ActionState::Idle);
                    reload.run(());
                })/>
        </div>
    }
}
#[component]
pub fn Preferences(on_close: Callback<()>) -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let policy = RwSignal::new(None::<serde_json::Value>);
    let error = RwSignal::new(None::<String>);
    let read = move || {
        spawn_local(async move {
            match crate::api::get_json("/api/modules/policy").await {
                Ok(value) => {
                    error.set(None);
                    policy.set(Some(value));
                }
                // Notifying with the last known policy puts a flipped switch back.
                Err(_) if policy.get_untracked().is_some() => policy.update(|_| {}),
                Err(message) => error.set(Some(message)),
            }
        });
    };
    read();
    let save = move |key: &'static str, label: &'static str, value: bool| {
        let line = format!("modules:policy:{key}");
        let Some(mut next) = policy.get_untracked() else {
            return;
        };
        if untrack(|| policy_locked(store)) {
            return;
        }
        next[key] = value.into();
        store.working(&line, "Saving");
        spawn_local(async move {
            let outcome =
                module_catalog::send::<serde_json::Value>("/api/modules/policy", next).await;
            let outcome = match outcome {
                Ok(saved) => {
                    policy.set(Some(saved));
                    Ok(format!("{label} {}", if value { "on" } else { "off" }))
                }
                Err(failure) => {
                    read();
                    Err(failure)
                }
            };
            store.finish(&line, outcome, "Saved", true, "Module management");
        });
    };
    let busy = Signal::derive(move || policy_locked(store));
    let loaded = Memo::new(move |_| policy.with(Option::is_some));
    let checked = move |key: &'static str| {
        Signal::derive(move || policy.get().is_some_and(|p| p[key] == true))
    };
    let row = move |key: &'static str, label: &'static str| {
        view! {
            <div class="catalog-row">
                <div><strong>{label}</strong></div>
                <Switch aria_label=label checked=checked(key) disabled=busy on_change=Callback::new(move |v| save(key, label, v))/>
                <StoredActionStatus key=format!("modules:policy:{key}")
                    on_retry=Callback::new(move |_| save(key, label, !checked(key).get_untracked()))
                    on_check=Callback::new(move |_| {
                        store.set(&format!("modules:policy:{key}"), ActionState::Idle);
                        read();
                    })/>
            </div>
        }
    };
    view! {
        <section class="jds-setting-section catalog-preferences" aria-label="Module management settings">
            <div class="jds-setting-section__head"><h2 class="jds-setting-section__title">"Module management"</h2><Button variant=ButtonVariant::Quiet size=ButtonSize::Small on_click=Callback::new(move |_|on_close.run(()))>"Close"</Button></div>
            {move ||loaded.get().then(|| view! {
                {row("automatic", "Automatic updates")}
                {row("quietTime", "Quiet time")}
            })}
            {move || (policy.get().is_none() && error.get().is_none()).then(||view!{<p class="jds-load" role="status">"Loading preferences"</p>})}
            {move ||error.get().map(|message|view!{<p class="jds-hint jds-hint--error" role="alert">{message}</p>})}
        </section>
    }
}
