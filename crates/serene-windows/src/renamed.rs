//! Serene was called FreeDive before. The installer moves what FreeDive left on the PC
//! over to Serene, once, and takes the old app off.
use crate::{login, secret, wide};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

pub const OLD: &str = "FreeDive";

/// Asks a running FreeDive to quit, and waits a few seconds for it.
pub fn close_old() {
    let until = Instant::now() + Duration::from_secs(6);
    while let Ok(h) = unsafe { FindWindowW(w!("FreeDiveListener"), None) } {
        let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if Instant::now() > until {
            return;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// FreeDive's settings, history, voiceprint, local AI and Claude key go over to Serene.
/// Returns whether there was anything to move.
pub fn move_data(roaming: &Path, local: &Path) -> bool {
    let mut moved = move_folders(roaming, local);
    let (old, new) = (format!("{OLD} Claude API key"), "Serene Claude API key");
    if let Some(key) = secret::load(&old) {
        if secret::load(new).is_some() || secret::save(new, &key).is_ok() {
            secret::forget(&old);
            moved = true;
        }
    }
    moved
}

/// The folders only, without the key. FreeDive's files win over Serene's, which can
/// only be from before it was installed.
fn move_folders(roaming: &Path, local: &Path) -> bool {
    let mut moved = false;
    for base in [roaming, local] {
        let (old, new) = (base.join(OLD), base.join("Serene"));
        let Ok(all) = std::fs::read_dir(&old) else { continue };
        let _ = std::fs::create_dir_all(&new);
        for e in all.flatten() {
            let to = new.join(e.file_name());
            if to.is_dir() {
                let _ = std::fs::remove_dir_all(&to);
            } else {
                let _ = std::fs::remove_file(&to);
            }
            moved |= std::fs::rename(e.path(), &to).is_ok();
        }
        // Only goes if it's empty, so nothing that couldn't move is lost.
        let _ = std::fs::remove_dir(&old);
    }
    moved
}

/// Whether FreeDive is installed in this folder of programs.
pub fn old_installed(programs: &Path) -> bool {
    programs.join(OLD).join(format!("{OLD}.exe")).is_file()
}

/// Whether FreeDive had a desktop shortcut, and started with Windows, so Serene does too.
pub fn old_choices(desktop: &Path) -> (bool, bool) {
    (desktop.join(format!("{OLD}.lnk")).is_file(), login::is_on(OLD))
}

/// The old app, its shortcuts, its start with Windows and its place in the list of apps.
/// Only the files FreeDive made itself.
pub fn remove_old(programs: &Path, start_menu: &Path, desktop: &Path) {
    let folder = programs.join(OLD);
    for f in [format!("{OLD}.exe"), format!("Uninstall {OLD}.exe")] {
        let _ = std::fs::remove_file(folder.join(f));
    }
    let _ = std::fs::remove_dir(&folder);
    for l in [start_menu.join(format!("{OLD}.lnk")), desktop.join(format!("{OLD}.lnk"))] {
        let _ = std::fs::remove_file(l);
    }
    login::set_for(OLD, None);
    // Windows can hold the list open for a moment, so it tries a few times.
    let key = wide(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{OLD}"));
    for _ in 0..10 {
        if unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &key) }.is_ok() || !listed() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Whether FreeDive is still in the list of installed apps.
fn listed() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let key = wide(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{OLD}"));
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, w!("DisplayName"), RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn moves_what_freedive_saved() {
        let t = std::env::temp_dir().join(format!("serene-renamed-{}", std::process::id()));
        let (roaming, local) = (t.join("roaming"), t.join("local"));
        std::fs::create_dir_all(roaming.join("FreeDive")).unwrap();
        std::fs::create_dir_all(local.join("FreeDive").join("local-ai")).unwrap();
        std::fs::create_dir_all(roaming.join("Serene")).unwrap();
        std::fs::write(roaming.join("FreeDive").join("settings.json"), "mine").unwrap();
        // Made by Serene before it was installed, so the old one wins.
        std::fs::write(roaming.join("Serene").join("settings.json"), "new").unwrap();
        std::fs::write(local.join("FreeDive").join("local-ai").join("model.bin"), "big").unwrap();
        assert!(super::move_folders(&roaming, &local));
        assert_eq!(std::fs::read_to_string(roaming.join("Serene").join("settings.json")).unwrap(), "mine");
        assert!(local.join("Serene").join("local-ai").join("model.bin").is_file());
        assert!(!roaming.join("FreeDive").exists() && !local.join("FreeDive").exists());
        // Nothing to move the second time.
        assert!(!super::move_folders(&roaming, &local));
        std::fs::remove_dir_all(t).unwrap();
    }
}

