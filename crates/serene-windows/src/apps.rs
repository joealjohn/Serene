//! Opens apps from the Start menu's own list, and a fixed set of folders. A name
//! is never treated as a path, a web address or a command.
use crate::wide;
use windows::core::{GUID, PWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Display name, and the id Windows starts it by.
pub type App = (String, String);

const OTHER_NAMES: &[(&str, &str)] = &[
    ("chrome", "google chrome"),
    ("edge", "microsoft edge"),
    ("vs code", "visual studio code"),
    ("vscode", "visual studio code"),
    ("word", "microsoft word"),
    ("excel", "microsoft excel"),
    ("powerpoint", "microsoft powerpoint"),
    ("teams", "microsoft teams"),
];

/// Finds the one app somebody means, or says why it can't.
pub fn resolve<'a>(apps: &'a [App], want: &str) -> Result<&'a App, String> {
    let want = want.trim().to_lowercase();
    let other = OTHER_NAMES.iter().find(|(a, _)| *a == want).map(|(_, b)| *b);
    let usable = || apps.iter().filter(|(n, _)| !n.to_lowercase().contains("uninstall"));
    // Speech comes out as “note pad” or “you tube” now and then.
    let joined = |t: &str| t.split_whitespace().collect::<String>();
    let exact = |w: &str| usable().find(|(n, _)| n.to_lowercase() == w).or_else(|| usable().find(|(n, _)| joined(&n.to_lowercase()) == joined(w)));
    if let Some(a) = exact(&want).or_else(|| other.and_then(exact)) {
        return Ok(a);
    }
    let spaced = |n: &str| format!(" {} ", n.to_lowercase());
    let tests: [Box<dyn Fn(&str) -> bool>; 2] =
        [Box::new(|n| spaced(n).starts_with(&format!(" {want} "))), Box::new(|n| spaced(n).contains(&format!(" {want} ")))];
    for test in tests {
        let mut hits: Vec<&App> = usable().filter(|(n, _)| test(n)).collect();
        hits.dedup_by(|a, b| a.0 == b.0);
        match hits[..] {
            [] => {}
            [one] => return Ok(one),
            _ => {
                let names: Vec<&str> = hits.iter().take(3).map(|a| a.0.as_str()).collect();
                return Err(format!("Which one: {}?", names.join(", ")));
            }
        }
    }
    // “chorme” is close enough, if only one app fits.
    let near = |n: &str| serene_core::command::slip(&want, n);
    let full = OTHER_NAMES.iter().find(|(a, _)| near(a)).map(|(_, b)| *b);
    let mut close = usable().filter(|(n, _)| {
        let n = n.to_lowercase();
        want.chars().count() >= 4 && (near(&n) || full == Some(n.as_str()))
    });
    match (close.next(), close.next()) {
        (Some(one), None) => Ok(one),
        _ => Err(format!("I can’t find an app called “{want}”.")),
    }
}

/// What a name stands for on this PC.
#[derive(Clone, Debug, PartialEq)]
pub enum Goal {
    App(App),
    /// A website, by its address.
    Site(String),
}

/// An installed app comes before the website of the same name. “Claude app” means
/// only the app, and “Claude website” only the site.
pub fn choose(apps: &[App], want: &str) -> Result<Goal, String> {
    use serene_core::site;
    let want = want.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let want = ["the ", "my "].iter().find_map(|p| want.strip_prefix(p)).unwrap_or(&want);
    let without = |ends: &[&str]| ends.iter().find_map(|e| want.strip_suffix(e)).map(str::trim);
    if let Some(name) = without(&[" website", " web site", " site", " web page"]) {
        return site::address(name).map(Goal::Site).ok_or_else(|| format!("I don’t know a website called “{name}”."));
    }
    let app_only = without(&[" desktop app", " windows app", " application", " app"]);
    let name = app_only.unwrap_or(want);
    let found = match site::known(name) {
        // “Google” isn't Google Chrome, but “Outlook” is Outlook (classic).
        Some(_) if app_only.is_none() => {
            let plain = |n: &str| {
                let n = n.to_lowercase();
                let n = n.split(" (").next().unwrap_or("").trim_start_matches("microsoft ").to_string();
                n.split_whitespace().collect::<String>()
            };
            let heard = site::hear(name).to_lowercase();
            apps.iter().find(|(n, _)| plain(n) == plain(&heard)).ok_or_else(String::new)
        }
        // Some apps have “app” in their own name.
        _ => resolve(apps, want).or_else(|_| resolve(apps, name)),
    };
    match found {
        Ok(app) => Ok(Goal::App(app.clone())),
        Err(_) if app_only.is_some() => Err(format!("There’s no app called “{name}” on this PC.")),
        Err(why) => site::address(name).map(Goal::Site).ok_or(why),
    }
}

fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn list() -> windows::core::Result<Vec<App>> {
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(&wide("shell:AppsFolder"), None)?;
        let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut apps = vec![];
        loop {
            let mut item = [None];
            let mut got = 0;
            let _ = all.Next(&mut item, Some(&mut got));
            let [Some(i)] = item else { break };
            if let (Ok(n), Ok(id)) = (i.GetDisplayName(SIGDN_NORMALDISPLAY), i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) {
                apps.push((take(n), take(id)));
            }
        }
        Ok(apps)
    }
}

/// The shell wants its own kind of thread, so each request gets one.
pub(crate) fn on_shell_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let out = f();
        CoUninitialize();
        out
    })
    .join()
    .map_err(|_| "Windows couldn’t open that.".to_string())
}

pub fn installed() -> Vec<App> {
    on_shell_thread(|| list().unwrap_or_default()).unwrap_or_default()
}

fn start(verb: &str, file: &str) -> Result<(), String> {
    start_with(verb, file, "")
}

fn start_with(verb: &str, file: &str, args: &str) -> Result<(), String> {
    let (verb, file, args) = (wide(verb), wide(file), wide(args));
    let code = unsafe { ShellExecuteW(None, &verb, &file, &args, None, SW_SHOWNORMAL).0 as usize };
    if code > 32 {
        Ok(())
    } else {
        Err("Windows couldn’t open that.".into())
    }
}

/// One of the folders everybody has, which can be opened by name.
pub fn is_folder(name: &str) -> bool {
    folder(&name.trim().to_lowercase()).is_some()
}

fn folder(name: &str) -> Option<(&'static str, GUID)> {
    Some(match name {
        "desktop" => ("Desktop", FOLDERID_Desktop),
        "documents" => ("Documents", FOLDERID_Documents),
        "downloads" => ("Downloads", FOLDERID_Downloads),
        "pictures" => ("Pictures", FOLDERID_Pictures),
        "music" => ("Music", FOLDERID_Music),
        "videos" => ("Videos", FOLDERID_Videos),
        _ => return None,
    })
}

pub(crate) fn default_browser() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe {
        AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, &wide("http"), &wide("open"), Some(PWSTR(buf.as_mut_ptr())), &mut n).ok().ok()?;
    }
    let s = String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]);
    (!s.is_empty()).then_some(s)
}

/// Everything except plain letters and digits is escaped, so a search can never
/// turn into another address or a browser option.
fn search_address(query: &str) -> String {
    let mut a = String::from("https://www.google.com/search?q=");
    for b in query.bytes() {
        if b.is_ascii_alphanumeric() {
            a.push(b as char)
        } else {
            a.push_str(&format!("%{b:02X}"))
        }
    }
    a
}

/// Returns the name of the browser it used.
pub fn search(query: &str, browser: Option<&str>) -> Result<String, String> {
    visit(&search_address(query), browser)
}

/// Opens a page in a new tab. Only web addresses, never files or options.
pub fn visit(address: &str, browser: Option<&str>) -> Result<String, String> {
    if !address.starts_with("https://") || address.contains([' ', '"']) {
        return Err("That isn’t a web address I can open.".into());
    }
    let (address, browser) = (address.to_string(), browser.map(str::to_string));
    on_shell_thread(move || {
        let Some(b) = browser else { return start("open", &address).map(|_| "Your browser".into()) };
        let (exe, name) = match b.as_str() {
            "chrome" | "google chrome" => ("chrome.exe", "Chrome"),
            "edge" | "microsoft edge" => ("msedge.exe", "Edge"),
            "firefox" => ("firefox.exe", "Firefox"),
            "brave" => ("brave.exe", "Brave"),
            "opera" => ("opera.exe", "Opera"),
            _ => return Err(format!("I can’t search with {b}.")),
        };
        start_with("open", exe, &address).map(|_| name.to_string()).map_err(|_| format!("I can’t find {name} on this PC."))
    })?
}

/// One of the named folders: what it's called, and where it is on this PC.
pub(crate) fn folder_at(name: &str) -> Option<(&'static str, String)> {
    let (label, id) = folder(name)?;
    unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) }.ok().map(|p| (label, take(p)))
}

/// Opened in its own way, rather than from the Start menu.
pub(crate) fn is_special(want: &str) -> bool {
    folder(want).is_some() || ["files", "file explorer", "explorer", "finder", "settings", "windows settings", "browser", "web browser", "internet"].contains(&want)
}

pub(crate) fn find(want: &str) -> Result<Goal, String> {
    let want = want.to_string();
    on_shell_thread(move || choose(&list().map_err(|_| "Windows didn’t share its list of apps.".to_string())?, &want))?
}

pub(crate) fn launch((name, id): &App) -> Result<String, String> {
    let (name, file) = (name.clone(), format!("shell:AppsFolder\\{id}"));
    on_shell_thread(move || start("open", &file).map(|_| name))?
}

/// Returns the name of what it opened.
pub fn open(name: &str) -> Result<String, String> {
    let want = name.trim().to_lowercase();
    on_shell_thread(move || {
        if let Some((label, id)) = folder(&want) {
            let path = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) }.map(take).map_err(|_| format!("I can’t find your {label} folder."))?;
            return start("explore", &path).map(|_| label.to_string());
        }
        match want.as_str() {
            "files" | "file explorer" | "explorer" | "finder" => return start("open", "explorer.exe").map(|_| "File Explorer".into()),
            "settings" | "windows settings" => return start("open", "ms-settings:").map(|_| "Settings".into()),
            "browser" | "web browser" | "internet" => {
                let exe = default_browser().ok_or("I can’t find your browser.")?;
                return start("open", &exe).map(|_| "your browser".into());
            }
            _ => {}
        }
        let apps = list().map_err(|_| "Windows didn’t share its list of apps.".to_string())?;
        let (name, id) = match resolve(&apps, &want) {
            Ok(app) => app,
            // No such app, but there may be a website.
            Err(why) => {
                let Some(address) = serene_core::site::address(&want) else { return Err(why) };
                return start("open", &address).map(|_| "Your browser".into());
            }
        };
        start("open", &format!("shell:AppsFolder\\{id}")).map(|_| name.clone())
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_app_comes_before_its_website() {
        let apps: Vec<App> = ["Google Chrome", "Claude", "WhatsApp", "Outlook (classic)", "ChatGPT", "App Installer", "Notepad"].iter().map(|n| (n.to_string(), format!("{n}!id"))).collect();
        let get = |w: &str| match choose(&apps, w) {
            Ok(Goal::App(a)) => a.0,
            Ok(Goal::Site(s)) => s,
            Err(why) => format!("- {why}"),
        };
        for (want, got) in [
            ("Claude", "Claude"),
            ("the Claude app", "Claude"),
            ("Claude desktop app", "Claude"),
            ("Claude website", "https://claude.ai"),
            ("claude.ai", "https://claude.ai"),
            ("WhatsApp", "WhatsApp"),
            ("whatsapp web", "https://web.whatsapp.com"),
            ("chat gpt", "ChatGPT"),
            ("Outlook", "Outlook (classic)"),
            ("YouTube", "https://www.youtube.com"),
            ("Google", "https://www.google.com"),
            ("chrome", "Google Chrome"),
            ("app installer", "App Installer"),
            ("notepad app", "Notepad"),
        ] {
            assert_eq!(get(want), got, "{want}");
        }
        assert!(get("Spotify app").starts_with("- There’s no app"), "never the website instead");
        assert!(get("Dune tab").starts_with("- "));
    }

    /// Opens nothing. Says what these names would open on this PC.
    #[test]
    #[ignore = "depends on what is installed"]
    fn on_this_pc() {
        let apps = installed();
        for want in ["Claude", "WhatsApp", "ChatGPT", "Outlook", "Spotify", "YouTube", "Gmail", "Google", "Calculator", "Notepad", "Paint", "Camera", "Word", "Excel", "Settings", "Claude website", "WhatsApp Web", "Spotify app"] {
            println!("{want:15} -> {:?}", choose(&apps, want).map(|g| match g { Goal::App(a) => format!("app {}", a.0), Goal::Site(s) => s }));
        }
    }

    #[test]
    fn picks_the_app_you_mean() {
        let apps: Vec<App> = ["Google Chrome", "Uninstall Notes", "Notepad", "Notepad++", "Visual Studio Code", "Visual Studio Installer", "Paint", "Adobe Reader"]
            .iter()
            .map(|n| (n.to_string(), n.to_string()))
            .collect();
        let get = |w: &str| resolve(&apps, w).map(|a| a.0.as_str());
        assert_eq!(get("notepad"), Ok("Notepad"));
        assert_eq!(get("Chrome"), Ok("Google Chrome"));
        assert_eq!(get("vs code"), Ok("Visual Studio Code"));
        assert_eq!(get("reader"), Ok("Adobe Reader"));
        assert_eq!(get("chorme"), Ok("Google Chrome"));
        assert_eq!(get("noteapd"), Ok("Notepad"));
        assert_eq!(search_address("a&b \" --x é"), "https://www.google.com/search?q=a%26b%20%22%20%2D%2Dx%20%C3%A9");
        assert!(get("visual studio").unwrap_err().starts_with("Which one"));
        for bad in ["note", "uninstall notes", "cmd /c del", "https://example.com", "c:\\windows"] {
            assert!(get(bad).is_err(), "{bad}");
        }
    }
}
