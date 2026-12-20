//! The old composer's pending chips: upload, remove a failed chip, then select again.
use crate::{api, frame::Icon, icons};
use leptos::{prelude::*, task::spawn_local};
use moss_shell_contract::ChatAttachment;

pub const ACCEPT: &str = "image/png,image/jpeg,image/webp,image/gif,application/pdf,application/vnd.openxmlformats-officedocument.wordprocessingml.document,text/*,application/json";
#[derive(Clone)]
pub struct Pending {
    pub key: String,
    pub name: String,
    pub size: usize,
    pub uploading: bool,
    pub attachment: Option<ChatAttachment>,
    pub error: Option<String>,
}

pub fn validation(mime: &str, size: usize, name: &str) -> Option<String> {
    let image = matches!(
        mime,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    );
    if !image
        && !mime.starts_with("text/")
        && mime != "application/json"
        && mime != "application/pdf"
        && mime != "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    {
        return Some(format!("\"{name}\" is not a supported type. Attach images, PDF, Word DOCX, text or JSON files."));
    }
    let cap = if image { 5 } else { 10 };
    if size > cap * 1024 * 1024 {
        return Some(format!("\"{name}\" is too large (max {cap}MB)."));
    }
    None
}
pub fn size_label(size: usize) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{} KB", (size as f64 / 1024.).round())
    } else {
        format!("{:.1} MB", size as f64 / (1024. * 1024.))
    }
}
pub fn ready(pending: &[Pending]) -> Vec<ChatAttachment> {
    pending
        .iter()
        .filter_map(|p| p.attachment.clone())
        .collect()
}
pub fn can_send(text: &str, waiting: bool, pending: &[Pending]) -> bool {
    !waiting
        && !pending.iter().any(|p| p.uploading)
        && (!text.trim().is_empty() || !ready(pending).is_empty())
}
pub fn attach(
    files: Vec<web_sys::File>,
    pending: RwSignal<Vec<Pending>>,
    error: RwSignal<Option<String>>,
) {
    error.set(None);
    for file in files {
        if pending.with_untracked(|p| p.len() >= 5) {
            error.set(Some("You can attach up to 5 files per message.".into()));
            break;
        }
        let name = if file.name().is_empty() {
            "pasted-image.png".into()
        } else {
            file.name()
        };
        let size = file.size() as usize;
        if let Some(why) = validation(&file.type_(), size, &name) {
            error.set(Some(why));
            continue;
        }
        let key = format!("{}-{}", js_sys::Date::now(), js_sys::Math::random());
        pending.update(|p| {
            p.push(Pending {
                key: key.clone(),
                name: name.clone(),
                size,
                uploading: true,
                attachment: None,
                error: None,
            })
        });
        spawn_local(async move {
            let result = api::upload_attachment(file, &name).await;
            // A removed chip is never resurrected by a late upload response.
            pending.try_update(|list| {
                if let Some(item) = list.iter_mut().find(|p| p.key == key) {
                    item.uploading = false;
                    match result {
                        Ok(attachment) => item.attachment = Some(attachment),
                        Err(why) => item.error = Some(why),
                    }
                }
            });
        });
    }
}

#[component]
pub fn PendingChips(pending: RwSignal<Vec<Pending>>) -> impl IntoView {
    view! {
        <Show when=move || !pending.with(|p| p.is_empty())>
            <div class="chatd-attach__row" aria-label="Pending attachments" aria-live="polite">
                {move || pending.get().into_iter().map(|item| {
                    let key = item.key.clone();
                    let class = if item.uploading { "chatd-attach__chip is-uploading" } else if item.error.is_some() { "chatd-attach__chip is-error" } else { "chatd-attach__chip" };
                    let label = if item.uploading { "uploading…".into() } else if item.error.is_some() { "failed".into() } else { size_label(item.size) };
                    view! {
                        <span class=class title=item.error.clone().unwrap_or_else(|| item.name.clone())>
                            <Icon svg=icons::PAPERCLIP name="paperclip" size=12 />
                            <span class="chatd-attach__name">{item.name.clone()}</span>
                            <span class="chatd-attach__meta">{label}</span>
                            <button type="button" class="chatd-attach__x" aria-label=format!("Remove {}", item.name)
                                on:click=move |_| pending.update(|p| p.retain(|i| i.key != key))>
                                <Icon svg=icons::X name="x" size=12 />
                            </button>
                        </span>
                    }
                }).collect_view()}
            </div>
        </Show>
    }
}

#[component]
pub fn SentChips(attachments: Vec<ChatAttachment>) -> impl IntoView {
    view! { <div class="chatd-attach__sent">
        {attachments.into_iter().map(|a| view! {
            <span class="chatd-attach__chip is-sent" title=a.file_name.clone()>
                <Icon svg=icons::PAPERCLIP name="paperclip" size=12 />
                <span class="chatd-attach__name">{a.file_name.clone()}</span>
                <span class="chatd-attach__meta">{size_label(a.size_bytes)}</span>
            </span>
        }).collect_view()}
    </div> }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upload_blocks_send_and_failed_files_are_not_silently_sent() {
        let mut file = Pending {
            key: "one".into(),
            name: "notes.txt".into(),
            size: 42,
            uploading: true,
            attachment: None,
            error: None,
        };
        assert!(!can_send("hello", false, &[file.clone()]));
        file.uploading = false;
        file.error = Some("Upload failed".into());
        assert!(!can_send("", false, &[file.clone()]));
        assert!(can_send("hello", false, &[file.clone()]));
        file.error = None;
        file.attachment = Some(ChatAttachment {
            id: "server-id".into(),
            file_name: file.name.clone(),
            mime_type: "text/plain".into(),
            size_bytes: file.size,
        });
        assert!(can_send("", false, &[file.clone()]));
        assert!(!can_send("", true, &[file]));
    }
    #[test]
    fn type_and_size_validation_preserves_supported_legacy_limits() {
        assert!(validation("image/png", 5 * 1024 * 1024, "x").is_none());
        assert!(validation("image/png", 5 * 1024 * 1024 + 1, "x").is_some());
        assert!(validation("text/plain", 10 * 1024 * 1024, "x").is_none());
        assert!(validation("application/json", 10 * 1024 * 1024 + 1, "x").is_some());
        for mime in [
            "application/pdf",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ] {
            assert!(validation(mime, 10 * 1024 * 1024, "x").is_none());
            assert!(validation(mime, 10 * 1024 * 1024 + 1, "x").is_some());
            assert!(ACCEPT.contains(mime));
        }
        assert_eq!(size_label(2 * 1024 * 1024), "2.0 MB");
    }
}
