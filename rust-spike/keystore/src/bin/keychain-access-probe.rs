//! Native proof that an unrelated executable cannot read a restored master.
#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    use keystore::custody::CustodyError;
    use security_framework::os::macos::keychain::SecKeychain;
    let Some(service) = std::env::args().nth(1) else {
        return std::process::ExitCode::from(2);
    };
    // Refuse UI so denial is deterministic and cannot become a prompt or a hang.
    let Ok(_interaction) = SecKeychain::disable_user_interaction() else {
        return std::process::ExitCode::from(2);
    };
    match keystore::platform::platform_store().load_master(&service) {
        Err(CustodyError::Locked) => {
            println!("unrelated program refused");
            std::process::ExitCode::SUCCESS
        }
        // Missing/unavailable is not proof of an access refusal. Never print key bytes.
        _ => std::process::ExitCode::FAILURE,
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
