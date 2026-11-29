//! Native recovery-sheet authorization. This is separate from unlocking the key store.
//! The web server never calls this entry point.
use crate::custody::CustodyError;
fn denied() -> CustodyError {
    CustodyError::Unavailable("OS authorization was not completed".into())
}

#[cfg(target_os = "linux")]
pub fn authorize() -> Result<(), CustodyError> {
    use std::process::{Command, Stdio};
    // pkexec's stock policy retains temporary authorization. Revoke it first so a prior
    // elevation does not stand in for this request. No terminal-agent fallback is allowed.
    if unsafe { libc::geteuid() } == 0 {
        return Err(denied());
    }
    let checked = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    if !checked("/usr/bin/pkcheck", &["--revoke-temp"])
        || !checked(
            "/usr/bin/pkexec",
            &["--disable-internal-agent", "/usr/bin/true"],
        )
    {
        return Err(denied());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn authorize() -> Result<(), CustodyError> {
    use security_framework::authorization::{Authorization, AuthorizationItemSetBuilder, Flags};
    // Apple's system.privilege.admin policy is nonshared. A new reference has no previously
    // acquired rights; destroy them afterwards rather than retaining this sheet's grant.
    let rights = AuthorizationItemSetBuilder::new()
        .add_right("system.privilege.admin")
        .map_err(|_| denied())?
        .build();
    let environment = AuthorizationItemSetBuilder::new()
        .add_string("prompt", "Your recovery key")
        .map_err(|_| denied())?
        .build();
    let authorization = Authorization::new(
        Some(rights),
        Some(environment),
        Flags::INTERACTION_ALLOWED | Flags::EXTEND_RIGHTS,
    )
    .map_err(|_| denied())?;
    authorization.destroy_rights();
    Ok(())
}

#[cfg(windows)]
pub fn authorize() -> Result<(), CustodyError> {
    use std::{ffi::c_void, ptr};
    #[repr(C)]
    struct Info {
        size: u32,
        parent: *mut c_void,
        message: *const u16,
        caption: *const u16,
        banner: *mut c_void,
    }
    #[link(name = "credui")]
    extern "system" {
        fn CredUIPromptForCredentialsW(
            info: *const Info,
            target: *const u16,
            reserved: *mut c_void,
            error: u32,
            user: *mut u16,
            user_max: u32,
            password: *mut u16,
            password_max: u32,
            save: *mut i32,
            flags: u32,
        ) -> u32;
    }
    #[link(name = "secur32")]
    extern "system" {
        fn GetUserNameExW(format: u32, name: *mut u16, size: *mut u32) -> u8;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn LogonUserW(
            user: *const u16,
            domain: *const u16,
            password: *const u16,
            logon: u32,
            provider: u32,
            token: *mut *mut c_void,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let title = wide("Moss");
    let message = wide("Your recovery key");
    let target = wide("Moss recovery key");
    let info = Info {
        size: std::mem::size_of::<Info>() as u32,
        parent: ptr::null_mut(),
        message: message.as_ptr(),
        caption: title.as_ptr(),
        banner: ptr::null_mut(),
    };
    let mut user = vec![0u16; 514];
    let mut count = user.len() as u32;
    // SAFETY: the writable buffer and count cover GetUserNameExW's documented UTF-16 output.
    if unsafe { GetUserNameExW(2, user.as_mut_ptr(), &mut count) } == 0 {
        return Err(denied());
    }
    let original = user.clone();
    let identity = String::from_utf16(&user[..count as usize]).map_err(|_| denied())?;
    let (domain, account) = identity.split_once('\\').ok_or_else(denied)?;
    let domain = wide(domain);
    let account = wide(account);
    let mut password = vec![0u16; 257];
    let mut save = 0;
    // Generic credentials, always show UI, never persist, and retain the prefilled OS identity.
    let flags = 0x40000 | 0x80 | 0x2 | 0x100000;
    // SAFETY: all buffers, text and the ABI-compatible CREDUI_INFO remain live for this call.
    let response = unsafe {
        CredUIPromptForCredentialsW(
            &info,
            target.as_ptr(),
            ptr::null_mut(),
            0,
            user.as_mut_ptr(),
            user.len() as u32,
            password.as_mut_ptr(),
            password.len() as u32,
            &mut save,
            flags,
        )
    };
    let mut token = ptr::null_mut();
    let identity_matches = user == original;
    // A prompt alone does not validate credentials. Authenticate the current account through
    // Windows; the application never impersonates the returned token.
    let authenticated = response == 0
        && identity_matches
        && unsafe {
            LogonUserW(
                account.as_ptr(),
                domain.as_ptr(),
                password.as_ptr(),
                2,
                0,
                &mut token,
            ) != 0
        };
    // Explicit volatile stores prevent the password buffer's clearing from being optimized out.
    for unit in &mut password {
        unsafe { ptr::write_volatile(unit, 0) };
    }
    if !token.is_null() {
        unsafe { CloseHandle(token) };
    }
    if authenticated {
        Ok(())
    } else {
        Err(denied())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn authorize() -> Result<(), CustodyError> {
    Err(denied())
}
