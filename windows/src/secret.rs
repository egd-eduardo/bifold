//! One password in the Credential Manager of Windows, which encrypts it for
//! this person on this computer.

use crate::win::*;
use bifold_core::error::{Error, Kind, Result};
use bifold_core::t;
use std::ptr::null_mut;
use windows_sys::Win32::Security::Credentials::{CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

fn refused(why: impl std::fmt::Display) -> Error {
    Error::new(Kind::PermissionDenied, t!("Bifold keeps the key to your connections in the Credential Manager of Windows, which did not open. {}", why))
}
/// The key to the saved sign-in details; made the first time.
pub fn key() -> Result<String> {
    key_named("Bifold server connections")
}
pub fn key_named(name: &str) -> Result<String> {
    let mut target = w(name);
    // SAFETY: what `CredReadW` gives is read before it is freed, and the
    // structure for `CredWriteW` points to values that outlive the call.
    unsafe {
        let mut p: *mut CREDENTIALW = null_mut();
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) != 0 {
            let c = &*p;
            let blob = if c.CredentialBlob.is_null() { &[][..] } else { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize) };
            let s = String::from_utf8(blob.to_vec());
            CredFree(p.cast());
            return s.ok().filter(|s| s.len() >= 16).ok_or_else(|| refused(bifold_core::i18n::tr("The saved key cannot be read.")));
        }
        let e = std::io::Error::last_os_error();
        // Only when there is none: a new key would make the saved connections unreadable.
        if e.raw_os_error() != Some(ERROR_NOT_FOUND as i32) {
            return Err(refused(e));
        }
        let mut random = [0u8; 32];
        if BCryptGenRandom(null_mut(), random.as_mut_ptr(), random.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0 {
            return Err(refused(bifold_core::i18n::tr("There is no source of random numbers.")));
        }
        let new: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let (mut blob, mut user) = (new.clone().into_bytes(), w("Bifold"));
        let mut c: CREDENTIALW = std::mem::zeroed();
        (c.Type, c.TargetName, c.UserName, c.Persist) = (CRED_TYPE_GENERIC, target.as_mut_ptr(), user.as_mut_ptr(), CRED_PERSIST_LOCAL_MACHINE);
        (c.CredentialBlob, c.CredentialBlobSize) = (blob.as_mut_ptr(), blob.len() as u32);
        if CredWriteW(&c, 0) == 0 {
            return Err(refused(std::io::Error::last_os_error()));
        }
        Ok(new)
    }
}
/// For the self-test, which must not leave anything behind
pub fn forget(name: &str) -> bool {
    unsafe { CredDeleteW(w(name).as_ptr(), CRED_TYPE_GENERIC, 0) != 0 }
}
