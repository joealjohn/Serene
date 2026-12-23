//! Starting with Windows. Off until somebody turns it on.
use crate::wide;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;

/// Tells Serene that Windows started it: it shows its small bar and leaves the keyboard alone.
pub const FLAG: &str = "--login";
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub const NAME: &str = "Serene";

pub fn is_on(name: &str) -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &wide(RUN), &wide(name), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

/// True if it worked.
pub fn set(name: &str, on: bool) -> bool {
    match std::env::current_exe() {
        Ok(exe) => set_for(name, on.then_some(&exe)),
        Err(_) => false,
    }
}

/// Starts this program with Windows, or nothing.
pub fn set_for(name: &str, exe: Option<&std::path::Path>) -> bool {
    let (run, value) = (wide(RUN), wide(name));
    unsafe {
        let Some(exe) = exe else {
            return !is_on(name) || RegDeleteKeyValueW(HKEY_CURRENT_USER, &run, &value) == ERROR_SUCCESS;
        };
        let text: Vec<u16> = format!("\"{}\" {FLAG}", exe.display()).encode_utf16().chain([0]).collect();
        RegSetKeyValueW(HKEY_CURRENT_USER, &run, &value, REG_SZ.0, Some(text.as_ptr() as *const _), (text.len() * 2) as u32) == ERROR_SUCCESS
    }
}
