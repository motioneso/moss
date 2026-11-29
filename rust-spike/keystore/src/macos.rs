//! Explicit legacy Keychain access for a restored desktop instance.
use super::*;
use core_foundation::{
    array::{CFArray, CFArrayRef},
    base::{CFType, CFTypeRef, TCFType},
    data::CFData,
    dictionary::CFDictionary,
    string::{CFString, CFStringRef},
};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use security_framework_sys::{
    item::{kSecAttrAccount, kSecAttrService, kSecClass, kSecClassGenericPassword, kSecValueData},
    keychain_item::SecItemAdd,
};
use std::{ffi::CString, os::unix::ffi::OsStrExt, path::PathBuf, ptr};

// These macOS APIs are not exposed by security-framework-sys. References returned by
// Create are owned and released by CFType; the arrays retain their elements.
#[link(name = "Security", kind = "framework")]
extern "C" {
    fn SecTrustedApplicationCreateFromPath(
        path: *const libc::c_char,
        application: *mut CFTypeRef,
    ) -> i32;
    fn SecAccessCreate(
        descriptor: CFStringRef,
        applications: CFArrayRef,
        access: *mut CFTypeRef,
    ) -> i32;
    static kSecAttrAccess: CFStringRef;
}

#[derive(Default)]
pub struct KeychainStore {
    programs: Vec<PathBuf>,
}

fn map(error: security_framework::base::Error) -> CustodyError {
    match error.code() {
        -25308 | -25293 => CustodyError::Locked,
        -25300 => CustodyError::NoMaster,
        code => CustodyError::Unavailable(format!("Keychain error {code}")),
    }
}

fn check(code: i32) -> Result<(), CustodyError> {
    if code == 0 {
        Ok(())
    } else {
        Err(map(security_framework::base::Error::from_code(code)))
    }
}

impl KeychainStore {
    pub fn for_restore(install: &std::path::Path) -> Self {
        Self {
            programs: ["moss-db", "moss-server"]
                .iter()
                .map(|name| install.join(name))
                .collect(),
        }
    }

    fn access(&self) -> Result<CFType, CustodyError> {
        let mut applications = Vec::new();
        // NULL here identifies the running app, not every application. Each other
        // entry is an Apple trusted-application code identity, not just a path ACL.
        // Apple's TrustedApplication uses its designated requirement (legacy hash
        // for unsigned code); no team-wide partition or allow-all grant is added.
        let mut current = ptr::null();
        // SAFETY: output points to storage for an owned Security reference.
        unsafe {
            check(SecTrustedApplicationCreateFromPath(
                ptr::null(),
                &mut current,
            ))?;
            applications.push(CFType::wrap_under_create_rule(current));
        }
        for path in &self.programs {
            let path = path.canonicalize().map_err(|_| {
                CustodyError::Unavailable("An installed Moss program is missing".into())
            })?;
            let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
                CustodyError::Unavailable("Invalid installed Moss program path".into())
            })?;
            let mut application = ptr::null();
            // SAFETY: path is NUL terminated; successful Create returns an owned reference.
            unsafe {
                check(SecTrustedApplicationCreateFromPath(
                    path.as_ptr(),
                    &mut application,
                ))?;
                applications.push(CFType::wrap_under_create_rule(application));
            }
        }
        let applications = CFArray::from_CFTypes(&applications);
        let label = CFString::new("Moss restored instance");
        let mut access = ptr::null();
        // SAFETY: both inputs live through Create; access owns the returned object.
        unsafe {
            check(SecAccessCreate(
                label.as_concrete_TypeRef(),
                applications.as_concrete_TypeRef(),
                &mut access,
            ))?;
            Ok(CFType::wrap_under_create_rule(access))
        }
    }
}

impl OsKeyStore for KeychainStore {
    fn probe(&self) -> Result<(), CustodyError> {
        match get_generic_password("moss-master-key-probe", "probe") {
            Ok(_) => Ok(()),
            Err(error) if error.code() == -25300 => Ok(()),
            Err(error) => Err(map(error)),
        }
    }
    fn store_master(&mut self, service: &str, master: &MasterKey) -> Result<(), CustodyError> {
        if self.programs.is_empty() {
            return set_generic_password(service, service, master.bytes()).map_err(map);
        }
        let access = self.access()?;
        // SAFETY: these constants are CFStrings exported by Security. The dictionary
        // retains the access and password objects through SecItemAdd. Add once with
        // the ACL attached; never update another instance's key or access settings.
        unsafe {
            let pairs = [
                (
                    CFString::wrap_under_get_rule(kSecClass),
                    CFString::wrap_under_get_rule(kSecClassGenericPassword).into_CFType(),
                ),
                (
                    CFString::wrap_under_get_rule(kSecAttrService),
                    CFString::new(service).into_CFType(),
                ),
                (
                    CFString::wrap_under_get_rule(kSecAttrAccount),
                    CFString::new(service).into_CFType(),
                ),
                (CFString::wrap_under_get_rule(kSecAttrAccess), access),
                (
                    CFString::wrap_under_get_rule(kSecValueData),
                    CFData::from_buffer(master.bytes()).into_CFType(),
                ),
            ];
            let query = CFDictionary::from_CFType_pairs(&pairs);
            check(SecItemAdd(query.as_concrete_TypeRef(), ptr::null_mut()))
        }
    }

    fn load_master(&self, service: &str) -> Result<MasterKey, CustodyError> {
        let bytes = get_generic_password(service, service).map_err(map)?;
        let bytes: [u8; 32] = bytes
            .try_into()
            .map_err(|_| CustodyError::Damaged("master key has the wrong size".into()))?;
        Ok(MasterKey::from_bytes(bytes))
    }
    fn delete_master(&mut self, service: &str) -> Result<(), CustodyError> {
        match delete_generic_password(service, service) {
            Ok(()) => Ok(()),
            Err(error) if error.code() == -25300 => Ok(()),
            Err(error) => Err(map(error)),
        }
    }
}
