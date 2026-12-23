//! Keeps a key in Windows Credential Manager, under your own Windows account.
use crate::wide;
use windows::core::PWSTR;
use windows::Win32::Security::Credentials::*;

/// A password for once, that nobody can guess.
pub fn random() -> String {
    let part = || windows::core::GUID::new().map_or(0, |g| g.to_u128());
    format!("{:032x}{:032x}", part(), part())
}

pub fn save(name: &str, key: &str) -> Result<(), String> {
    let mut target: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut blob = key.as_bytes().to_vec();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    let saved = unsafe { CredWriteW(&c, 0) };
    blob.fill(0);
    saved.map_err(|_| "Windows couldn’t save the key.".into())
}

pub fn load(name: &str) -> Option<String> {
    unsafe {
        let mut c = std::ptr::null_mut();
        CredReadW(&wide(name), CRED_TYPE_GENERIC, None, &mut c).ok()?;
        let key = std::slice::from_raw_parts((*c).CredentialBlob, (*c).CredentialBlobSize as usize).to_vec();
        CredFree(c as *const _);
        String::from_utf8(key).ok().filter(|k| !k.is_empty())
    }
}

pub fn forget(name: &str) {
    let _ = unsafe { CredDeleteW(&wide(name), CRED_TYPE_GENERIC, None) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn saves_loads_and_forgets() {
        let name = format!("Serene test {}", std::process::id());
        assert_eq!(super::load(&name), None);
        super::save(&name, "not-a-real-key").unwrap();
        assert_eq!(super::load(&name).as_deref(), Some("not-a-real-key"));
        super::forget(&name);
        assert_eq!(super::load(&name), None);
    }
}
