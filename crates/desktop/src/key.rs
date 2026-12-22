//! What the app logs in with, kept by Windows' Credential Manager.

use windows::{
    Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
    },
    core::{HSTRING, PWSTR, Result},
};

use crate::site;

fn name() -> HSTRING {
    HSTRING::from(format!("Stompbox {}", site::address()))
}

pub fn read() -> Option<String> {
    let mut found = std::ptr::null_mut();
    unsafe {
        CredReadW(&name(), CRED_TYPE_GENERIC, None, &mut found).ok()?;
        let bytes = std::slice::from_raw_parts((*found).CredentialBlob, (*found).CredentialBlobSize as usize).to_vec();
        CredFree(found.cast());
        String::from_utf8(bytes).ok()
    }
}

pub fn save(key: &str) -> Result<()> {
    let name = name();
    let mut bytes = key.as_bytes().to_vec();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_ptr().cast_mut()),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&credential, 0) }
}

pub fn delete() {
    // Fails when there is none, which is fine.
    let _ = unsafe { CredDeleteW(&name(), CRED_TYPE_GENERIC, None) };
}
