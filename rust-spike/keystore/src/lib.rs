//! Throwaway spike for Phase 0a fact 4: key unlock and recovery on Linux with no keychain.

pub mod custody;
pub mod database_secrets;
pub mod fake;
mod plaintext_scan;
pub mod platform;
pub mod probe;
pub mod recovery;
pub mod reauth;
pub mod store;
#[cfg(windows)]
mod windows_replace;

/// Replace a sibling state file using the same primitive as private key custody.
/// The caller flushes the source before calling.
pub fn replace_private_file(
    source: &std::path::Path,
    target: &std::path::Path,
) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        windows_replace::rename_sibling(source, target)
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(source, target)
    }
}
