// Native view tests nest deeper than the compiler's default allows.
#![recursion_limit = "1024"]

mod agent_asks;
mod agent_chat;
mod agent_signin;
mod agents_artifact;
mod agents_board_card;
mod agents_drawer;
mod agents_new_task;
mod agents_pages;
mod agents_send_back;
mod agents_task_controls;
mod agents_task_detail;
mod ai_chat_check;
mod ai_settings;
mod ai_yolo;
mod api;
mod chat;
mod chat_attachments;
mod chat_cards;
mod chat_md;
mod chat_mute;
mod dates;
mod devices_page;
mod email_refresh;
mod focus;
mod frame;
mod hero_briefing;
mod icons;
mod module_catalog;
mod module_controls;
mod module_detail;
mod module_install;
mod module_keys;
mod module_lifecycle;
mod module_package_import;
mod module_registries;
mod module_requests;
mod module_trust;
mod module_update;
mod modules_page;
mod move_from_herdr;
mod notifications;
mod pane_head;
mod scratchpad;
mod server_people;
mod server_updates;
mod settings_page;
mod setup_steps;
mod today;
mod today_data;
mod weather;
mod you_activity;
mod you_assistant;
mod you_settings;

use wasm_bindgen::JsCast;

/// Replaces the boot loading screen in `#root` with the app.
fn main() {
    let root = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("root"))
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        .expect("#root");
    root.set_inner_html("");
    leptos::mount::mount_to(root, frame::App).forget();
}
