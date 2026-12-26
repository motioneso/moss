//! Attachments are an optional capability; bad settings or vault I/O cannot stop the server.
use std::{path::Path, sync::Arc};

pub(super) fn open(
    path: Option<&Path>,
    platform: Arc<safety_core::http::Platform>,
) -> Option<Arc<moss_chat_attachments::Store>> {
    open_vault(path).map(|store| {
        Arc::new(store.with_saved_lookup(Arc::new(move |access, id| {
            crate::chat_saved::Pg::new(platform.clone(), access.clone())
                .attachment_is_saved(id)
                .map_err(|_| 503u16)
        })))
    })
}

fn open_vault(path: Option<&Path>) -> Option<moss_chat_attachments::Store> {
    path.and_then(|p| crate::modules::read_settings(p).ok())
        .and_then(|settings| vault::Vaults::create(&settings.data.join("vault/private")).ok())
        .map(moss_chat_attachments::Store::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_settings_and_unavailable_vault_only_disable_attachments() {
        let root = std::env::temp_dir().join(format!("f38-setup-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                std::fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let _cleanup = Cleanup(root.clone());
        let config = root.join("modules.json");
        assert!(open_vault(None).is_none());
        assert!(open_vault(Some(&config)).is_none());
        moss_network::config::private_write(&config, b"{").unwrap();
        assert!(open_vault(Some(&config)).is_none());
        let data = root.join("data");
        moss_network::config::private_write(
            &config,
            &serde_json::to_vec(
                &serde_json::json!({"data":data,"connector_key":"unused-synthetic-fixture"}),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(crate::modules::read_settings(&config).is_ok());
        std::fs::write(&data, b"not a directory").unwrap();
        assert!(open_vault(Some(&config)).is_none());
        std::fs::remove_file(&data).unwrap();
        assert!(open_vault(Some(&config)).is_some());
    }
}
