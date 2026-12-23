//! Puts Serene on the PC, and takes it off again. Only for the person who
//! runs it, and only files it made itself are ever deleted.
use serene_windows::{login, secret};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, GUID, HSTRING};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const APP: &str = "Serene.exe";
pub const REMOVER: &str = "Uninstall Serene.exe";
const LINK: &str = "Serene.lnk";
/// The same name as in the app.
const CLAUDE_KEY: &str = "Serene Claude API key";
const SPEECH: &str = "ggml-base-q5_1.bin";

/// Where everything goes. Tests use folders of their own.
#[derive(Clone)]
pub struct Places {
    pub folder: PathBuf,
    pub start_menu: PathBuf,
    pub desktop: PathBuf,
    pub settings: PathBuf,
    pub data: PathBuf,
    /// The entry in Windows' list of installed apps.
    pub entry: String,
    pub login: String,
    pub claude_key: String,
    /// False in tests, so a Serene somebody is using is never closed.
    pub real: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choices {
    pub desktop: bool,
    pub login: bool,
    pub listen: bool,
    pub shortcut: usize,
    pub ai: usize,
}

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}

impl Places {
    pub fn real() -> Option<Self> {
        let local = known(&FOLDERID_LocalAppData)?;
        Some(Places {
            folder: local.join("Programs").join("Serene"),
            start_menu: known(&FOLDERID_Programs)?,
            desktop: known(&FOLDERID_Desktop)?,
            settings: known(&FOLDERID_RoamingAppData)?.join("Serene"),
            data: local.join("Serene"),
            entry: "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Serene".into(),
            login: login::NAME.into(),
            claude_key: CLAUDE_KEY.into(),
            real: true,
        })
    }

    pub fn app(&self) -> PathBuf {
        self.folder.join(APP)
    }

    pub fn installed(&self) -> bool {
        self.app().is_file()
    }

    /// Serene is here already, or FreeDive, its old name: an update, with the choices kept.
    pub fn updating(&self) -> bool {
        self.installed() || self.real && self.folder.parent().is_some_and(serene_windows::renamed::old_installed)
    }

    fn file(&self) -> PathBuf {
        self.settings.join("settings.json")
    }

    fn saved(&self) -> Map<String, Value> {
        // Until it's moved over, what FreeDive saved before it was called Serene.
        let old = self.settings.parent().map(|r| r.join(serene_windows::renamed::OLD).join("settings.json"));
        let file = if self.real && !self.file().is_file() { old.unwrap_or(self.file()) } else { self.file() };
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Serene's own choice about moving smoothly, if there is one.
    pub fn smooth(&self) -> Option<bool> {
        self.saved().get("smooth")?.as_bool()
    }

    /// What was chosen before, or what suits most people.
    pub fn choices(&self) -> Choices {
        let s = self.saved();
        let n = |k: &str, most: usize| s.get(k).and_then(Value::as_u64).map(|n| n as usize).filter(|n| *n < most).unwrap_or(0);
        // FreeDive's choices, before it was called Serene.
        let (desk, starts) = if self.real { serene_windows::renamed::old_choices(&self.desktop) } else { (false, false) };
        Choices {
            desktop: !self.installed() || self.desktop.join(LINK).is_file() || desk,
            login: login::is_on(&self.login) || starts,
            listen: s.get("listen").and_then(Value::as_bool).unwrap_or(true),
            shortcut: n("shortcut", serene_windows::shell::SHORTCUTS.len()),
            ai: n("ai", serene_windows::shell::AIS.len()),
        }
    }
}

/// Asks a running Serene to quit, and waits for it.
fn close_app() -> Result<(), String> {
    let until = Instant::now() + Duration::from_secs(6);
    while let Ok(h) = unsafe { FindWindowW(w!("SereneListener"), None) } {
        let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if Instant::now() > until {
            return Err("Serene is still open. Quit it from its menu, then try again.".into());
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    Ok(())
}

/// Windows may hold on to a file for a moment after its app quits.
fn patiently<T>(real: bool, mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut left = if real { 25 } else { 1 };
    loop {
        match f() {
            Err(e) if left > 1 && e.kind() != std::io::ErrorKind::NotFound => {
                left -= 1;
                std::thread::sleep(Duration::from_millis(120));
            }
            other => return other,
        }
    }
}

fn link(at: &Path, to: &Path) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(to.as_os_str()))?;
        l.SetWorkingDirectory(&HSTRING::from(to.parent().unwrap_or(to).as_os_str()))?;
        l.SetDescription(&HSTRING::from("Your computer, by voice"))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

fn set_text(key: &str, name: &str, text: &str) -> bool {
    let t: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(t.as_ptr() as *const _), (t.len() * 2) as u32) == ERROR_SUCCESS }
}

fn set_number(key: &str, name: &str, n: u32) -> bool {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_DWORD.0, Some(&n as *const u32 as *const _), 4) == ERROR_SUCCESS }
}

/// `me` is this installer, which is also what removes Serene later.
/// `step` hears how far it is, from 0 to 1.
pub fn install(p: &Places, c: Choices, app: &[u8], me: &Path, step: &dyn Fn(f32, &str)) -> Result<(), String> {
    if app.is_empty() {
        return Err("This installer has no Serene in it. Download it again.".into());
    }
    let full = |what: &'static str| move |e: std::io::Error| format!("{what} ({e})");
    if p.real {
        step(0.05, "Closing Serene");
        serene_windows::renamed::close_old();
        close_app()?;
        // What FreeDive saved before it was called Serene.
        if let (Some(roaming), Some(local)) = (p.settings.parent(), p.data.parent()) {
            serene_windows::renamed::move_data(roaming, local);
        }
    }
    step(0.15, "Copying Serene");
    std::fs::create_dir_all(&p.folder).map_err(full("Windows didn’t let me make the Serene folder."))?;
    // Write beside it first, so a crash can't leave half an app.
    let new = p.folder.join("Serene.new");
    std::fs::write(&new, app).map_err(full("I couldn’t write Serene. Is the disk full?"))?;
    patiently(p.real, || std::fs::rename(&new, p.app())).map_err(full("I couldn’t replace the old Serene. Close it, then try again."))?;
    step(0.55, "Copying Serene");
    let remover = p.folder.join(REMOVER);
    if me != remover {
        std::fs::copy(me, &remover).map_err(full("I couldn’t finish copying."))?;
    }
    step(0.75, "Adding shortcuts");
    let wrong = |e: windows::core::Error| format!("I couldn’t add a shortcut. ({})", e.message());
    std::fs::create_dir_all(&p.start_menu).map_err(full("I couldn’t open the Start menu folder."))?;
    link(&p.start_menu.join(LINK), &p.app()).map_err(wrong)?;
    if c.desktop {
        link(&p.desktop.join(LINK), &p.app()).map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(p.desktop.join(LINK));
    }
    let size = ((app.len() as u64 + std::fs::metadata(&remover).map_or(0, |m| m.len())) / 1024) as u32;
    let quoted = format!("\"{}\" --remove", remover.display());
    let listed = set_text(&p.entry, "DisplayName", "Serene")
        && set_text(&p.entry, "DisplayVersion", env!("CARGO_PKG_VERSION"))
        && set_text(&p.entry, "Publisher", "Serene")
        && set_text(&p.entry, "DisplayIcon", &p.app().display().to_string())
        && set_text(&p.entry, "InstallLocation", &p.folder.display().to_string())
        && set_text(&p.entry, "UninstallString", &quoted)
        && set_number(&p.entry, "EstimatedSize", size)
        && set_number(&p.entry, "NoModify", 1)
        && set_number(&p.entry, "NoRepair", 1);
    if !listed {
        return Err("I couldn’t add Serene to Windows’ list of apps.".into());
    }
    if !login::set_for(&p.login, c.login.then(|| p.app()).as_deref()) {
        return Err("I couldn’t change whether Serene starts with Windows.".into());
    }
    step(0.9, "Saving your choices");
    save(p, c).map_err(full("I couldn’t save your choices."))?;
    if p.real {
        if let Some(programs) = p.folder.parent() {
            serene_windows::renamed::remove_old(programs, &p.start_menu, &p.desktop);
        }
    }
    remember_models(p, me);
    step(1.0, "Done");
    Ok(())
}

/// Anything else that's saved there stays as it is.
fn save(p: &Places, c: Choices) -> std::io::Result<()> {
    let mut s = p.saved();
    s.insert("listen".into(), json!(c.listen));
    s.insert("shortcut".into(), json!(c.shortcut));
    s.insert("ai".into(), json!(c.ai));
    std::fs::create_dir_all(&p.settings)?;
    let new = p.file().with_extension("new");
    std::fs::write(&new, serde_json::to_vec_pretty(&Value::Object(s))?)?;
    std::fs::rename(new, p.file())
}

/// If the local AI is in a folder near the installer, Serene uses that one, so
/// nobody downloads it twice.
fn remember_models(p: &Places, me: &Path) {
    if p.data.join("local-ai").join(SPEECH).is_file() {
        return;
    }
    if let Some(near) = me.ancestors().skip(1).map(|a| a.join("local-ai")).find(|a| a.join(SPEECH).is_file()) {
        let _ = std::fs::create_dir_all(&p.data);
        let _ = std::fs::write(p.data.join("local-ai.txt"), near.display().to_string());
    }
}

/// `everything` also deletes the choices, the Claude key and the local AI.
pub fn remove(p: &Places, me: &Path, everything: bool) -> Result<(), String> {
    if p.real {
        close_app()?;
    }
    if p.installed() {
        patiently(p.real, || std::fs::remove_file(p.app())).map_err(|e| format!("I couldn’t delete Serene. Close it, then try again. ({e})"))?;
    }
    login::set_for(&p.login, None);
    for l in [p.start_menu.join(LINK), p.desktop.join(LINK)] {
        let _ = std::fs::remove_file(l);
    }
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&p.entry));
    }
    if everything {
        let _ = std::fs::remove_file(p.file());
        let _ = std::fs::remove_dir(&p.settings);
        let _ = std::fs::remove_file(p.data.join("local-ai.txt"));
        // This folder is Serene's own. Models kept anywhere else stay.
        let _ = std::fs::remove_dir_all(p.data.join("local-ai"));
        let _ = std::fs::remove_dir(&p.data);
        secret::forget(&p.claude_key);
        if p.real {
            secret::forget("Serene Gemini API key");
        }
    }
    // A running program can't delete itself, but it can be moved out of the way.
    let remover = p.folder.join(REMOVER);
    if me == remover {
        let _ = std::fs::rename(&remover, std::env::temp_dir().join(format!("Serene-removed-{}.exe", std::process::id())));
    } else {
        let _ = std::fs::remove_file(&remover);
    }
    // Only goes if it's empty, so nobody loses a file they put there.
    let _ = std::fs::remove_dir(&p.folder);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(name: &str) -> (PathBuf, Places) {
        let t = std::env::temp_dir().join(format!("serene-setup-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        for d in ["menu", "desktop"] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        let id = format!("Serene test {} {name}", std::process::id());
        let p = Places {
            folder: t.join("app"),
            start_menu: t.join("menu"),
            desktop: t.join("desktop"),
            settings: t.join("settings"),
            data: t.join("data"),
            entry: format!("Software\\{id}"),
            login: id.clone(),
            claude_key: id,
            real: false,
        };
        (t, p)
    }

    fn listed(p: &Places) -> bool {
        unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(&p.entry), w!("UninstallString"), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
    }

    const PICKED: Choices = Choices { desktop: true, login: true, listen: false, shortcut: 2, ai: 1 };

    #[test]
    fn installs_updates_and_removes() {
        let (t, p) = places("whole");
        let me = t.join("setup.exe");
        std::fs::write(&me, "installer").unwrap();
        // Something saved by an older Serene must survive.
        std::fs::create_dir_all(&p.settings).unwrap();
        std::fs::write(p.file(), r#"{"ask_always":true,"ai":0}"#).unwrap();
        assert!(!p.installed());
        let seen = std::cell::RefCell::new(vec![]);
        install(&p, PICKED, b"app one", &me, &|n, _| seen.borrow_mut().push(n)).unwrap();
        assert!(seen.borrow().windows(2).all(|w| w[0] <= w[1]) && seen.borrow().last() == Some(&1.0));
        assert_eq!(std::fs::read(p.app()).unwrap(), b"app one");
        assert!(p.start_menu.join(LINK).is_file() && p.desktop.join(LINK).is_file() && listed(&p) && login::is_on(&p.login));
        assert_eq!(p.choices(), PICKED);
        assert_eq!(p.saved()["ask_always"], true);

        // An update, with other choices.
        let other = Choices { desktop: false, login: false, ..PICKED };
        install(&p, other, b"app two", &me, &|_, _| {}).unwrap();
        assert_eq!(std::fs::read(p.app()).unwrap(), b"app two");
        assert!(!p.desktop.join(LINK).exists() && !login::is_on(&p.login));
        assert_eq!(p.choices(), other);

        // Somebody's own file in the folder is never deleted.
        std::fs::write(p.folder.join("mine.txt"), "keep").unwrap();
        remove(&p, &me, false).unwrap();
        assert!(!p.installed() && !listed(&p) && !p.start_menu.join(LINK).exists() && !p.folder.join(REMOVER).exists());
        assert!(p.folder.join("mine.txt").is_file() && p.file().is_file());
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn removes_everything_only_when_asked() {
        let (t, p) = places("everything");
        // The models are next to the installer, outside Serene's own folder.
        let near = t.join("local-ai");
        std::fs::create_dir_all(&near).unwrap();
        std::fs::write(near.join(SPEECH), "model").unwrap();
        let me = t.join("setup.exe");
        std::fs::write(&me, "installer").unwrap();
        install(&p, PICKED, b"app", &me, &|_, _| {}).unwrap();
        assert_eq!(std::fs::read_to_string(p.data.join("local-ai.txt")).unwrap(), near.display().to_string());
        std::fs::create_dir_all(p.data.join("local-ai")).unwrap();
        std::fs::write(p.data.join("local-ai").join("big.bin"), "x").unwrap();
        remove(&p, &p.folder.join(REMOVER), true).unwrap();
        assert!(!p.folder.exists() && !p.settings.exists() && !p.data.exists());
        assert!(near.join(SPEECH).is_file(), "models kept somewhere else stay");
        std::fs::remove_dir_all(t).unwrap();
        let _ = std::fs::remove_file(std::env::temp_dir().join(format!("Serene-removed-{}.exe", std::process::id())));
    }

    #[test]
    fn says_what_is_wrong() {
        let (t, p) = places("wrong");
        assert!(install(&p, PICKED, b"", &t, &|_, _| {}).unwrap_err().contains("no Serene in it"));
        assert!(!p.folder.exists() && !listed(&p));
        std::fs::remove_dir_all(t).unwrap();
    }
}
