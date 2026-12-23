//! What's open already: windows, browser tabs and folders. Everything comes from
//! Windows itself, so it works with any app, browser and language.
use crate::apps::Goal;
use crate::desktop::WinDesktop;
use serene_core::{site, Desktop, Found, Tab as OpenTab, Window};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::core::{Interface, BOOL, GUID, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Open {
    pub window: Window,
    pub title: String,
    /// “c:\program files\…\chrome.exe”
    pub path: String,
    /// The name Windows groups it by in the taskbar, when it has one.
    pub app: String,
}

impl Open {
    /// “chrome”
    pub fn program(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe")
    }

    /// A website that was installed as an app has no tabs.
    fn is_browser(&self) -> bool {
        crate::desktop::BROWSERS.contains(&self.program()) && !self.app.contains("_crx_")
    }
}

fn hwnd(w: Window) -> HWND {
    HWND(w.0 as *mut _)
}

fn title(h: HWND) -> String {
    let mut t = [0u16; 400];
    let n = unsafe { GetWindowTextW(h, &mut t) } as usize;
    String::from_utf16_lossy(&t[..n])
}

fn class(h: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut name) } as usize;
    String::from_utf16_lossy(&name[..n])
}

fn is_folder_window(o: &Open) -> bool {
    class(hwnd(o.window)) == "CabinetWClass"
}

fn path_of(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let (mut path, mut n) = ([0u16; 1024], 1024);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        String::from_utf16_lossy(&path[..if ok { n as usize } else { 0 }]).to_lowercase()
    }
}

fn app_of(h: HWND, pid: u32) -> String {
    const ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    unsafe {
        let own = SHGetPropertyStoreForWindow::<IPropertyStore>(h).and_then(|s| s.GetValue(&ID)).map(|v| v.to_string()).unwrap_or_default();
        if !own.is_empty() {
            return own.to_lowercase();
        }
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let (mut id, mut n) = ([0u16; 256], 256);
        let ok = windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId(p, &mut n, Some(PWSTR(id.as_mut_ptr()))) == ERROR_SUCCESS;
        let _ = CloseHandle(p);
        String::from_utf16_lossy(&id[..if ok { (n as usize).saturating_sub(1) } else { 0 }]).to_lowercase()
    }
}

/// Every window somebody could switch to, the last used first.
pub fn windows() -> Vec<Open> {
    unsafe extern "system" fn add(h: HWND, all: LPARAM) -> BOOL {
        (*(all.0 as *mut Vec<HWND>)).push(h);
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize)) };
    all.into_iter().filter_map(read).collect()
}

fn read(h: HWND) -> Option<Open> {
    unsafe {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        let tool = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        if !IsWindowVisible(h).as_bool() || cloaked != 0 || tool || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return None;
        }
        let name = title(h);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if name.is_empty() || pid == std::process::id() || class(h) == "Progman" {
            return None;
        }
        Some(Open { window: Window(h.0 as isize), title: name, path: path_of(pid), app: app_of(h, pid) })
    }
}

/// Is this a window of that app? `id` is how the Start menu starts it.
fn is_app(o: &Open, name: &str, id: &str) -> bool {
    let (name, id) = (name.to_lowercase(), id.to_lowercase());
    if !o.app.is_empty() && o.app == id {
        return true;
    }
    if id.contains('\\') {
        // “{folder}\VideoLAN\VLC\vlc.exe”, where the folder differs from PC to PC.
        let tail = if id.starts_with('{') { &id[id.find('\\').unwrap_or(0)..] } else { &id[..] };
        return tail.len() > 1 && o.path.ends_with(tail);
    }
    // An app from the Store always says which one it is.
    if o.app.contains("_crx_") || id.contains("_crx_") || (o.app.contains('!') && id.contains('!')) {
        return false;
    }
    let p = match o.program() {
        "winword" => "word",
        "powerpnt" => "powerpoint",
        "msedge" => "edge",
        "msaccess" => "access",
        "windowsterminal" => "terminal",
        p => p,
    };
    let words: Vec<&str> = name.split_whitespace().collect();
    p.len() > 2 && (0..words.len()).any(|i| words[i..].concat() == p)
}

fn is_settings(want: &str) -> bool {
    ["settings", "windows settings"].contains(&want)
}

/// The whole title, or as much of it as an AI gets to see.
fn title_is(title: &str, want: &str) -> bool {
    let whole = title.trim().to_lowercase();
    whole == want || (want.chars().count() >= 40 && whole.starts_with(want))
}

/// “Budget.xlsx - Excel” has the parts “budget.xlsx”, “budget” and “excel”.
fn called(title: &str, want: &str) -> bool {
    if title_is(title, want) {
        return true;
    }
    site::parts_of(title).iter().any(|p| p == want || p.rsplit_once('.').is_some_and(|(name, end)| name == want && end.len() < 6))
}

/// The address of a folder window, as a path.
fn folder_path(url: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe { PathCreateFromUrlW(&crate::wide(url), PWSTR(buf.as_mut_ptr()), &mut n, 0) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..n as usize]).trim_end_matches('\\').to_lowercase())
}

/// Windows of File Explorer that show this folder in any of their tabs.
fn folder_windows(path: &str) -> Vec<Window> {
    let path = path.trim_end_matches('\\').to_lowercase();
    let found = crate::apps::on_shell_thread(move || unsafe {
        let mut out: Vec<isize> = vec![];
        let Ok(all) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else { return out };
        for i in 0..all.Count().unwrap_or(0) {
            let Ok(b) = all.Item(&VARIANT::from(i)).and_then(|d| d.cast::<IWebBrowser2>()) else { continue };
            let here = b.LocationURL().ok().and_then(|u| folder_path(&String::from_utf16_lossy(&u)));
            if let (true, Ok(h)) = (here.as_ref() == Some(&path), b.HWND()) {
                out.push(h.0 as isize);
            }
        }
        out.dedup();
        out
    });
    found.unwrap_or_default().into_iter().map(Window).collect()
}

/// A private window is nobody's business.
fn private(title: &str) -> bool {
    let t = title.to_lowercase();
    ["(incognito)", "inprivate", "(private)", "private browsing"].iter().any(|p| t.contains(p))
}

/// What else is open besides browsers, from front to back.
pub(crate) fn other_titles() -> Vec<String> {
    windows().into_iter().filter(|o| !o.is_browser() && !private(&o.title)).take(15).map(|o| o.title.chars().take(60).collect()).collect()
}

struct Tab {
    el: IUIAutomationElement,
    name: String,
}

impl Tab {
    fn chosen(&self) -> bool {
        unsafe { self.el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).and_then(|p| p.CurrentIsSelected()) }.is_ok_and(|b| b.as_bool())
    }

    fn choose(&self) -> bool {
        unsafe {
            self.el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).and_then(|p| p.Select()).is_ok()
                || self.el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|p| p.Invoke()).is_ok()
        }
    }
}

impl WinDesktop {
    /// The tabs of a window. A web page can have things it calls tabs too.
    fn tab_items(&self, w: Window) -> Vec<Tab> {
        let Some(uia) = &self.uia else { return vec![] };
        let read = || -> windows::core::Result<Vec<Tab>> {
            unsafe {
                let tabs = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0))?;
                let found = uia.ElementFromHandle(hwnd(w))?.FindAll(TreeScope_Descendants, &tabs)?;
                let up = uia.ControlViewWalker()?;
                let mut out = vec![];
                for i in 0..found.Length()? {
                    let el = found.GetElement(i)?;
                    let mut above = up.GetParentElement(&el).ok();
                    let mut page = false;
                    while let Some(a) = above.filter(|_| !page) {
                        page = a.CurrentControlType().is_ok_and(|t| t == UIA_DocumentControlTypeId);
                        above = up.GetParentElement(&a).ok();
                    }
                    if !page {
                        let name = el.CurrentName().map(|n| String::from_utf16_lossy(&n)).unwrap_or_default();
                        out.push(Tab { el, name });
                    }
                }
                Ok(out)
            }
        };
        let first = read().unwrap_or_default();
        if !first.is_empty() {
            return first;
        }
        // Browsers only start sharing once somebody asks.
        sleep(Duration::from_millis(200));
        read().unwrap_or_default()
    }

    /// Every tab of a window from left to right, and whether it's the one that shows.
    pub(crate) fn open_tabs(&self, w: Window) -> Vec<(Found, bool)> {
        let found = |t: &Tab| Found { id: crate::desktop::runtime_id(&t.el), name: t.name.clone(), role: UIA_TabItemControlTypeId.0, ..Default::default() };
        self.tab_items(w).iter().map(|t| (found(t), t.chosen())).collect()
    }

    /// The tabs of all browser windows. Windows lists the front one first.
    pub(crate) fn every_tab(&self) -> Vec<OpenTab> {
        let all = windows().into_iter().filter(|o| o.is_browser() && !private(&o.title)).take(8);
        all.flat_map(|o| self.open_tabs(o.window).into_iter().map(move |(found, shows)| OpenTab { window: o.window, found, shows })).collect()
    }

    /// Shows this one tab. Only a tab that surely shows counts.
    pub(crate) fn choose_tab(&self, w: Window, tab: &Found) -> bool {
        let tabs = self.tab_items(w);
        // Names change while a page loads. The id doesn't.
        let Some(t) = tabs.iter().find(|t| !tab.id.is_empty() && crate::desktop::runtime_id(&t.el) == tab.id) else { return false };
        if t.chosen() {
            return true;
        }
        t.choose();
        let until = Instant::now() + Duration::from_millis(900);
        while Instant::now() < until {
            if t.chosen() {
                return true;
            }
            sleep(Duration::from_millis(20));
        }
        false
    }

    /// Brings a window to the front. `false` if Windows doesn't let it.
    pub(crate) fn bring(&mut self, w: Window) -> bool {
        let h = hwnd(w);
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            for _ in 0..4 {
                let _ = SetForegroundWindow(h);
                for _ in 0..6 {
                    if GetForegroundWindow() == h {
                        self.went = Some(w);
                        return true;
                    }
                    sleep(Duration::from_millis(15));
                }
                crate::desktop::nudge();
            }
        }
        false
    }

    /// Switches to a tab that shows this website, if there is one.
    pub(crate) fn switch_to_site(&mut self, address: &str, browser: Option<&str>) -> bool {
        let wanted = |o: &Open| match browser.map(|b| b.trim_start_matches("google ").trim_start_matches("microsoft ")) {
            None => true,
            Some("edge") => o.program() == "msedge",
            Some(b) => o.program() == b,
        };
        let all: Vec<Open> = windows().into_iter().filter(|o| o.is_browser() && wanted(o) && !private(&o.title)).take(6).collect();
        // The page each window shows comes first, because that needs no switching.
        for o in &all {
            let small = unsafe { IsIconic(hwnd(o.window)) }.as_bool();
            if !small && self.address(o.window).is_some_and(|a| site::shows(address, &a)) {
                return self.bring(o.window);
            }
        }
        for o in &all {
            let tabs = self.tab_items(o.window);
            let was = tabs.iter().position(Tab::chosen);
            let mut tried = false;
            for t in tabs.iter().filter(|t| site::titled(address, &t.name)).take(4) {
                // A minimized window doesn't say which page it shows.
                if !tried && !self.bring(o.window) {
                    break;
                }
                tried = true;
                if !t.choose() {
                    continue;
                }
                // A name is only a hint. The address decides.
                let until = Instant::now() + Duration::from_millis(900);
                while Instant::now() < until {
                    if self.address(o.window).is_some_and(|a| site::shows(address, &a)) {
                        return true;
                    }
                    sleep(Duration::from_millis(40));
                }
            }
            if let (true, Some(i)) = (tried, was) {
                tabs[i].choose();
            }
        }
        self.went = None;
        false
    }

    /// Switches to an app or folder that's open. Says what it's called.
    fn switch_to(&mut self, want: &str, app: Option<&crate::apps::App>) -> Option<String> {
        if let Some((label, path)) = crate::apps::folder_at(want) {
            // Windows may call the folder something else in another language.
            let name = path.rsplit('\\').next().unwrap_or("").to_lowercase();
            let here = |t: &str| called(t, &name) || called(t, want);
            for w in folder_windows(&path) {
                // It may be in a tab behind the one that shows.
                if !here(&title(hwnd(w))) {
                    match self.tab_items(w).iter().find(|t| here(&t.name)) {
                        Some(t) if t.choose() => {}
                        _ => continue,
                    }
                }
                if self.bring(w) {
                    return Some(label.into());
                }
            }
            return None;
        }
        let all = windows();
        let (found, label) = match (want, app) {
            ("files" | "file explorer" | "explorer" | "finder", _) => (all.iter().find(|o| is_folder_window(o)), "File Explorer".to_string()),
            ("browser" | "web browser" | "internet", _) => {
                let exe = crate::apps::default_browser()?.to_lowercase();
                (all.iter().find(|o| o.path == exe && o.is_browser()), "your browser".into())
            }
            (w, _) if is_settings(w) => (all.iter().find(|o| o.app.contains("immersivecontrolpanel")), "Settings".into()),
            (_, Some((name, id))) => (all.iter().find(|o| is_app(o, name, id)), name.clone()),
            _ => return None,
        };
        let w = found?.window;
        self.bring(w).then_some(label)
    }

    /// A document or page by its name, if exactly one thing is called that.
    fn switch_to_title(&mut self, want: &str) -> Option<String> {
        if want.chars().count() < 3 {
            return None;
        }
        let mut hits: Vec<(Window, Option<Tab>, String)> = vec![];
        for o in windows() {
            let tabs = if o.is_browser() || is_folder_window(&o) || o.program() == "notepad" { self.tab_items(o.window) } else { vec![] };
            if tabs.is_empty() && called(&o.title, want) {
                hits.push((o.window, None, o.title.clone()));
            }
            for t in tabs.into_iter().filter(|t| called(&t.name, want)) {
                let name = t.name.clone();
                hits.push((o.window, Some(t), name));
            }
        }
        let [(w, tab, name)] = &hits[..] else { return None };
        let ok = self.bring(*w) && tab.as_ref().is_none_or(Tab::choose);
        ok.then(|| site::parts_of_case(name).into_iter().next().unwrap_or_default())
    }

    pub(crate) fn remember_windows(&mut self) {
        self.were = windows().into_iter().map(|o| o.window).collect();
    }

    pub(crate) fn raise(&mut self) -> bool {
        let new = windows().into_iter().map(|o| o.window).find(|w| !self.were.contains(w));
        new.is_some_and(|w| self.bring(w))
    }

    /// The window somebody means by its title, or by the name of its app.
    pub(crate) fn open_window(&self, name: &str) -> Option<(Window, String)> {
        let want = name.trim().to_lowercase();
        let bare = site::bare_name(&want);
        let all = windows();
        let app = match crate::apps::find(&want) {
            Ok(Goal::App(a)) => Some(a),
            _ => None,
        };
        let settings = is_settings(&bare);
        let hit = all
            .iter()
            .find(|o| title_is(&o.title, &want))
            .or_else(|| all.iter().find(|o| (settings && o.app.contains("immersivecontrolpanel")) || app.as_ref().is_some_and(|(n, id)| is_app(o, n, id))))
            .or_else(|| all.iter().find(|o| called(&o.title, &bare)))?;
        Some((hit.window, hit.title.clone()))
    }

    /// Opens something, or goes to it if it's open and nobody asked for a new one.
    pub(crate) fn open_or_switch(&mut self, name: &str) -> Result<String, String> {
        self.remember_windows();
        let new = std::mem::take(&mut self.next_new) || self.all_new;
        self.went = None;
        let want = name.trim().to_lowercase();
        if crate::apps::is_special(&want) {
            return match (!new).then(|| self.switch_to(&want, None)).flatten() {
                Some(label) => Ok(label),
                None => crate::apps::open(name),
            };
        }
        match crate::apps::find(&want) {
            Ok(Goal::App(app)) => match (!new).then(|| self.switch_to(&want, Some(&app))).flatten() {
                Some(label) => Ok(label),
                None => crate::apps::launch(&app),
            },
            Ok(Goal::Site(address)) => {
                if !new && self.switch_to_site(&address, None) {
                    return Ok(site::known_name(&site::bare_name(&want)));
                }
                crate::apps::visit(&address, None)
            }
            // Neither, but it may be a document or a window that's open.
            Err(why) => self.switch_to_title(&want).or_else(|| self.switch_to_title(&site::bare_name(&want))).ok_or(why),
        }
    }

    /// Goes to something that's open by its name, such as “the Gmail tab”.
    /// Never opens anything.
    pub fn go_to(&mut self, name: &str) -> Option<String> {
        self.went = None;
        let bare = site::bare_name(name);
        // “The Claude tab” is the website. “Claude” is the app, if there is one.
        let tab = name.trim().to_lowercase().ends_with(" tab");
        let app = match crate::apps::find(&bare) {
            Ok(Goal::App(a)) if !tab => Some(a),
            _ => None,
        };
        if app.is_none() && site::address(&bare).is_some_and(|a| self.switch_to_site(&a, None)) {
            return Some(site::known_name(&bare));
        }
        self.switch_to(&bare, app.as_ref()).or_else(|| self.switch_to_title(&bare))
    }

    /// Somebody said “new” or “another”, so nothing that's open counts.
    pub fn only_new(&mut self, on: bool) {
        self.all_new = on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_window_belongs_to_an_app() {
        let o = |path: &str, app: &str| Open { window: Window(1), title: "x".into(), path: path.into(), app: app.into() };
        let pf = "{6D809377-6AF0-444B-8957-A3773F02200E}";
        assert!(is_app(&o(r"d:\apps\videolan\vlc\vlc.exe", ""), "VLC media player", &format!(r"{pf}\VideoLAN\VLC\vlc.exe")));
        assert!(!is_app(&o(r"c:\x\notepad.exe", ""), "Notepad++", &format!(r"{pf}\Notepad++\notepad++.exe")));
        assert!(is_app(&o(r"c:\x\chrome.exe", "chrome.userdata.profile1"), "Google Chrome", "Chrome"));
        assert!(!is_app(&o(r"c:\x\chrome.exe", "chrome._crx_abc"), "Google Chrome", "Chrome"), "an installed website isn't Chrome");
        assert!(is_app(&o(r"c:\x\firefox.exe", ""), "Firefox", "308046B0AF4A39CB"));
        assert!(is_app(&o(r"c:\x\winword.exe", ""), "Microsoft Word", "Microsoft.Office.WINWORD.EXE.15"));
        assert!(is_app(&o(r"c:\x\code.exe", ""), "Visual Studio Code", "Microsoft.VisualStudioCode"));
        let calc = "microsoft.windowscalculator_8wekyb3d8bbwe!app";
        assert!(is_app(&o(r"c:\w\applicationframehost.exe", calc), "Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!is_app(&o(r"c:\w\applicationframehost.exe", "a_1!app"), "Calculator", "b_1!App"));
        assert!(!is_app(&o(r"c:\x\explorer.exe", ""), "Calculator", "Calc"));
    }

    #[test]
    fn knows_a_document_by_its_name() {
        for (t, want, yes) in [
            ("Budget.xlsx - Excel", "budget", true),
            ("*budget.txt - Notepad", "budget", true),
            ("Budget 2025.xlsx - Excel", "budget", false),
            ("Trip plan — Claude", "trip plan — claude", true),
            ("Trip plan — Claude", "trip", false),
            ("Trip plan - Google Docs", "trip plan", true),
        ] {
            assert_eq!(called(t, want), yes, "{t}");
        }
    }
}
