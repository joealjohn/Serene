//! The real mouse, keyboard and buttons.
use crate::marks::Marks;
use serene_core::assist::Icon;
use serene_core::notes::{Notes, Pc};
use std::sync::{Arc, Mutex};
use serene_core::{Frame, Chord, ClickKind, Desktop, Found, Item, Key, Picture, Rect, Tab, View, Window};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type Try<T> = Result<T, String>;

/// Marks Serene's own input, so it isn't mistaken for yours.
pub const OURS: usize = 0x4644_4956;

const NO_INPUT: &str = "Windows blocked that. The app may be running as administrator.";

/// Make one on the thread that runs tasks, and keep it there.
pub struct WinDesktop {
    pub(crate) uia: Option<IUIAutomation>,
    marks: Marks,
    last: Option<(Vec<i32>, IUIAutomationElement)>,
    /// The screen as the AI last saw it.
    shot: Option<crate::screen::Shot>,
    glance: Vec<u8>,
    /// The window it switched to, when what they wanted was open already.
    pub(crate) went: Option<Window>,
    pub(crate) next_new: bool,
    pub(crate) all_new: bool,
    /// What was open before the last opening.
    pub(crate) were: Vec<Window>,
    names: Option<(std::time::Instant, Vec<String>)>,
    memory: Option<serene_core::memory::Memory>,
    notes: Option<Arc<Mutex<Notes>>>,
    weather: Option<fn(&str) -> Try<String>>,
}

fn hwnd(w: Window) -> HWND {
    HWND(w.0 as *mut _)
}

fn process_of(w: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
    pid
}

fn elevated(process: HANDLE) -> windows::core::Result<bool> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let mut info = TOKEN_ELEVATION::default();
        let mut n = 0;
        let r = GetTokenInformation(token, TokenElevation, Some(&mut info as *mut _ as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut n);
        let _ = CloseHandle(token);
        r.map(|_| info.TokenIsElevated != 0)
    }
}

fn pressed(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}

/// Wait for the person to let go, so their Shift doesn't change what Serene types.
fn let_go(keys: &[VIRTUAL_KEY], what: &str) -> Try<()> {
    let until = Instant::now() + Duration::from_secs(3);
    while keys.iter().any(|k| pressed(*k)) {
        if Instant::now() > until {
            return Err(format!("Let go of {what}, then ask again."));
        }
        sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn keys_free() -> Try<()> {
    let_go(&[VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN], "the keyboard")
}

fn send(inputs: &[INPUT]) -> Try<()> {
    let n = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if n as usize == inputs.len() {
        Ok(())
    } else {
        Err(NO_INPUT.into())
    }
}

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OURS } } }
}

/// Windows only lets a program come to the front after it had input. This key does nothing.
pub(crate) fn nudge() {
    let k = VIRTUAL_KEY(0xE8);
    let _ = send(&[key(k, 0, KEYBD_EVENT_FLAGS(0)), key(k, 0, KEYEVENTF_KEYUP)]);
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32, dx: i32, dy: i32) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: OURS } } }
}

/// Moving and clicking go to Windows as one piece, so nothing can slip in between.
fn move_to(x: i32, y: i32) -> INPUT {
    let (vx, vy, vw, vh) = unsafe {
        (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
    };
    let to = |v: i32, start: i32, size: i32| (((v - start) as i64 * 65536 + 32768) / size.max(1) as i64) as i32;
    mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, 0, to(x, vx, vw), to(y, vy, vh))
}

fn vk(k: Key) -> (VIRTUAL_KEY, bool) {
    match k {
        Key::Char('=') => (VK_OEM_PLUS, false),
        Key::Char('-') => (VK_OEM_MINUS, false),
        Key::Char(c) => {
            // Use the keyboard layout of the app that will get the key.
            let code = unsafe { VkKeyScanExW(c as u16, GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None))) };
            let plain = c.to_ascii_uppercase() as u16;
            (VIRTUAL_KEY(if code == -1 { plain } else { code as u16 & 0xff }), false)
        }
        Key::Enter => (VK_RETURN, false),
        Key::Tab => (VK_TAB, false),
        Key::Escape => (VK_ESCAPE, false),
        Key::Space => (VK_SPACE, false),
        Key::Backspace => (VK_BACK, false),
        Key::Delete => (VK_DELETE, true),
        Key::Home => (VK_HOME, true),
        Key::End => (VK_END, true),
        Key::PageUp => (VK_PRIOR, true),
        Key::PageDown => (VK_NEXT, true),
        Key::Left => (VK_LEFT, true),
        Key::Right => (VK_RIGHT, true),
        Key::VolumeUp => (VK_VOLUME_UP, true),
        Key::VolumeDown => (VK_VOLUME_DOWN, true),
        Key::Mute => (VK_VOLUME_MUTE, true),
        Key::PlayPause => (VK_MEDIA_PLAY_PAUSE, true),
        Key::NextTrack => (VK_MEDIA_NEXT_TRACK, true),
        Key::PreviousTrack => (VK_MEDIA_PREV_TRACK, true),
        Key::Up => (VK_UP, true),
        Key::Down => (VK_DOWN, true),
        Key::F(n) => (VIRTUAL_KEY(VK_F1.0 + n as u16 - 1), false),
    }
}

/// “&Save as… (Ctrl+S)” → “save as”
fn plain(name: &str) -> String {
    let mut s = name.replace('&', "").to_lowercase();
    if let (Some(i), true) = (s.rfind(" ("), s.ends_with(')')) {
        s.truncate(i);
    }
    s.trim().trim_end_matches(['…', '.', ':']).trim().to_string()
}

const CLICKABLE: &[UIA_CONTROLTYPE_ID] = &[
    UIA_ButtonControlTypeId,
    UIA_CheckBoxControlTypeId,
    UIA_ComboBoxControlTypeId,
    UIA_EditControlTypeId,
    UIA_HyperlinkControlTypeId,
    UIA_ListItemControlTypeId,
    UIA_MenuItemControlTypeId,
    UIA_RadioButtonControlTypeId,
    UIA_TabItemControlTypeId,
    UIA_TreeItemControlTypeId,
    UIA_DataItemControlTypeId,
    UIA_SplitButtonControlTypeId,
];

/// Windows can press these by itself, without the mouse.
const DIRECT: &[UIA_CONTROLTYPE_ID] = &[UIA_ButtonControlTypeId, UIA_HyperlinkControlTypeId, UIA_MenuItemControlTypeId, UIA_SplitButtonControlTypeId];

/// The biggest page is the one you're reading. Sidebars have small ones.
fn page(hits: &[Hit]) -> Option<Rect> {
    hits.iter().filter(|h| h.role == UIA_DocumentControlTypeId).map(|h| h.rect).max_by_key(|r| r.w as i64 * r.h as i64)
}

fn within(r: Rect, p: Rect) -> bool {
    let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
    x >= p.x && y >= p.y && x < p.x + p.w && y < p.y + p.h
}

fn rect(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

fn value(el: &IUIAutomationElement) -> Option<String> {
    unsafe {
        if el.CurrentIsPassword().map_or(true, |b| b.as_bool()) {
            return None;
        }
        let v = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?.CurrentValue().ok()?;
        Some(String::from_utf16_lossy(&v))
    }
}

pub(crate) fn runtime_id(e: &IUIAutomationElement) -> Vec<i32> {
    unsafe {
        let Ok(a) = e.GetRuntimeId() else { return vec![] };
        let mut out = vec![];
        if let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(a, 1), SafeArrayGetUBound(a, 1)) {
            for i in lo..=hi {
                let mut v = 0i32;
                if SafeArrayGetElement(a, &i, &mut v as *mut _ as *mut _).is_ok() {
                    out.push(v);
                }
            }
        }
        let _ = SafeArrayDestroy(a);
        out
    }
}

#[derive(Clone)]
struct Hit {
    el: IUIAutomationElement,
    name: String,
    role: UIA_CONTROLTYPE_ID,
    rect: Rect,
}

/// The one thing on the screen with exactly this name, or nothing. “The cart
/// button” is Cart. This decides alone, so there's no room for a guess.
fn exactly(hits: Vec<Hit>, want: &str) -> Option<Hit> {
    let want = plain(want);
    let want = want.strip_prefix("the ").or_else(|| want.strip_prefix("my ")).unwrap_or(&want);
    let short = [" button", " tab", " link"].iter().find_map(|e| want.strip_suffix(e)).filter(|w| w.len() > 1);
    let named = |n: &str| hits.iter().any(|h| CLICKABLE.contains(&h.role) && plain(&h.name) == n);
    let want = if named(want) { want } else { short.filter(|s| named(s))? }.to_string();
    choose(hits, &want).ok().filter(|h| CLICKABLE.contains(&h.role) && plain(&h.name) == want)
}

/// Picks one control, or says why not. It never guesses between two.
fn choose(hits: Vec<Hit>, want: &str) -> Try<Hit> {
    let want = plain(want);
    let padded = format!(" {want} ");
    let clickable = |h: &Hit| CLICKABLE.contains(&h.role);
    let rules: [Box<dyn Fn(&Hit) -> bool>; 3] = [
        Box::new(|h| clickable(h) && plain(&h.name) == want),
        Box::new(|h| plain(&h.name) == want),
        Box::new(|h| clickable(h) && format!(" {} ", plain(&h.name)).contains(&padded)),
    ];
    for rule in rules {
        let mut fit: Vec<usize> = (0..hits.len()).filter(|i| rule(&hits[*i])).collect();
        // The same thing can be listed twice, once inside the other.
        fit.dedup_by(|a, b| {
            let (p, q) = (hits[*a].rect, hits[*b].rect);
            let inside = p.x >= q.x && p.y >= q.y && p.x + p.w <= q.x + q.w && p.y + p.h <= q.y + q.h;
            // Of a row and the link in it, the link is what opens.
            if inside && DIRECT.contains(&hits[*a].role) {
                *b = *a;
            }
            inside
        });
        // A search box and its button share a name. “Click search” is the button.
        let pressed: Vec<usize> = fit.iter().copied().filter(|i| hits[*i].role != UIA_EditControlTypeId).collect();
        if pressed.len() == 1 {
            fit = pressed;
        }
        match fit.len() {
            0 => {}
            1 => return Ok(hits.into_iter().nth(fit[0]).unwrap()),
            n => return Err(format!("I found {n} things called “{want}”, so I didn’t guess.")),
        }
    }
    Err(format!("I can’t find “{want}” in this window."))
}

impl WinDesktop {
    /// What somebody named, if exactly one thing is called that. `pressed` leaves
    /// out files and other rows, where one click only selects.
    pub fn exact(&mut self, w: Window, name: &str, pressed: bool) -> Option<Found> {
        self.uia().ok()?;
        let browser = self.is_browser(w);
        let hits = self.all(w).ok()?;
        let hit = match page(&hits).filter(|_| browser) {
            Some(p) => {
                let (inner, outer): (Vec<Hit>, Vec<Hit>) = hits.into_iter().partition(|h| within(h.rect, p));
                // Named twice on the page, so it isn't the toolbar's.
                if inner.iter().any(|h| plain(&h.name) == plain(name)) { exactly(inner, name) } else { exactly(inner, name).or_else(|| exactly(outer, name)) }
            }
            None => exactly(hits, name),
        }?;
        if pressed && ![UIA_ButtonControlTypeId, UIA_HyperlinkControlTypeId, UIA_TabItemControlTypeId].contains(&hit.role) {
            return None;
        }
        Some(Found { id: runtime_id(&hit.el), name: hit.name, role: hit.role.0, rect: hit.rect })
    }

    pub fn new(marks: Marks) -> Self {
        let uia = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let made: Option<IUIAutomation> = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok();
            // A frozen app must not freeze Serene.
            if let Some(Ok(two)) = made.as_ref().map(|u| u.cast::<IUIAutomation2>()) {
                let _ = two.SetConnectionTimeout(2000);
                let _ = two.SetTransactionTimeout(3000);
            }
            made
        };
        WinDesktop { uia, marks, last: None, shot: None, glance: vec![], went: None, next_new: false, all_new: false, were: vec![], names: None, memory: None, notes: None, weather: None }
    }

    fn uia(&self) -> Try<&IUIAutomation> {
        self.uia.as_ref().ok_or_else(|| "Windows isn’t sharing button names right now.".into())
    }

    /// What they ask to remember, and who knows the weather.
    pub fn keep(&mut self, notes: Arc<Mutex<Notes>>, weather: fn(&str) -> Try<String>) {
        (self.notes, self.weather) = (Some(notes), Some(weather));
    }

    /// Learns about apps, and keeps that in this file.
    pub fn learn_in(&mut self, file: std::path::PathBuf) {
        self.memory = Some(serene_core::memory::Memory::open(file));
    }

    fn all(&self, w: Window) -> windows::core::Result<Vec<Hit>> {
        Ok(self.all_and_icons(w)?.0)
    }

    /// Everything with a name, and what can be clicked but has none, with what its app
    /// calls it.
    fn all_and_icons(&self, w: Window) -> windows::core::Result<(Vec<Hit>, Vec<(String, Rect)>)> {
        let mut icons = vec![];
        let Some(uia) = &self.uia else { return Ok((vec![], icons)) };
        unsafe {
            let cache = uia.CreateCacheRequest()?;
            for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId, UIA_ValueIsReadOnlyPropertyId, UIA_IsValuePatternAvailablePropertyId, UIA_HelpTextPropertyId, UIA_AutomationIdPropertyId] {
                cache.AddProperty(p)?;
            }
            let shown = uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
            let real = uia.CreatePropertyCondition(UIA_IsControlElementPropertyId, &VARIANT::from(true))?;
            let both = uia.CreateAndCondition(&shown, &real)?;
            let found = uia.ElementFromHandle(hwnd(w))?.FindAllBuildCache(TreeScope_Descendants, &both, &cache)?;
            let mut out = vec![];
            for i in 0..found.Length()? {
                let Ok(el) = found.GetElement(i) else { continue };
                let (Ok(name), Ok(role), Ok(r)) = (el.CachedName(), el.CachedControlType(), el.CachedBoundingRectangle()) else { continue };
                let (mut name, mut role, r) = (String::from_utf16_lossy(&name), role, rect(r));
                // Editors call their page a document. So do web pages, but those are read-only.
                if role == UIA_DocumentControlTypeId && !el.GetCachedPropertyValue(UIA_ValueIsReadOnlyPropertyId).is_ok_and(|v| bool::try_from(&v).unwrap_or(false)) {
                    role = UIA_EditControlTypeId;
                }
                // A search box with suggestions is still a box to type in.
                let is = |p| el.GetCachedPropertyValue(p).is_ok_and(|v| bool::try_from(&v).unwrap_or(false));
                if role == UIA_ComboBoxControlTypeId && is(UIA_IsValuePatternAvailablePropertyId) && !is(UIA_ValueIsReadOnlyPropertyId) {
                    role = UIA_EditControlTypeId;
                }
                if role == UIA_EditControlTypeId && name.trim().is_empty() {
                    name = "Text box".into();
                }
                if role == UIA_DocumentControlTypeId && name.trim().is_empty() {
                    name = "Page".into();
                }
                if name.trim().is_empty() && kind(role).is_some() {
                    // The words that show when the pointer rests on it are as good as a name.
                    name = el.CachedHelpText().map(|h| String::from_utf16_lossy(&h)).unwrap_or_default().trim().chars().take(60).collect();
                }
                if !name.trim().is_empty() && r.w > 0 && r.h > 0 {
                    out.push(Hit { el, name, role, rect: r });
                } else if kind(role).is_some() && (10..=90).contains(&r.w) && (10..=90).contains(&r.h) {
                    icons.push((el.CachedAutomationId().map(|i| String::from_utf16_lossy(&i)).unwrap_or_default(), r));
                }
            }
            Ok((out, icons))
        }
    }

    /// What each icon without a name is known by, and the best guess for its name.
    fn icons(&self, hits: &[Hit], nameless: Vec<(String, Rect)>) -> Vec<Icon> {
        let mut out: Vec<Icon> = vec![];
        let mut twins: Vec<String> = vec![];
        for (id, rect) in nameless {
            let holds = |r: Rect| r.x >= rect.x && r.y >= rect.y && r.x + r.w <= rect.x + rect.w && r.y + r.h <= rect.y + rect.h;
            // What has a name inside it is in the list already.
            if out.len() >= 60 || out.iter().any(|o| o.rect == rect) || hits.iter().any(|h| h.role != UIA_TextControlTypeId && kind(h.role).is_some() && holds(h.rect)) {
                continue;
            }
            let words = hits.iter().find(|h| holds(h.rect)).map(|h| h.name.trim().chars().take(40).collect::<String>());
            let named = from_id(&id);
            let looks = || self.shot.as_ref().and_then(|s| s.looks(rect));
            let Some(key) = named.as_ref().map(|_| format!("id:{id}")).or_else(looks) else { continue };
            // The same looks twice, such as a row of dots, says nothing about which one it is.
            if out.iter().any(|o| o.key == key) {
                twins.push(key);
                continue;
            }
            out.push(Icon { key, name: words.or(named).unwrap_or_default(), rect });
        }
        out.retain(|o| !twins.contains(&o.key));
        out
    }

    /// The smallest thing at this spot, going through the window's own list.
    fn inside(&self, w: Window, x: i32, y: i32) -> Option<Found> {
        let over = |r: Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
        let hits: Vec<Hit> = self.all(w).ok()?.into_iter().filter(|h| over(h.rect)).collect();
        let small = |h: &&Hit| h.rect.w as i64 * h.rect.h as i64;
        let hit = hits.iter().filter(|h| CLICKABLE.contains(&h.role)).min_by_key(small).or_else(|| hits.iter().min_by_key(small))?;
        Some(Found { id: runtime_id(&hit.el), name: hit.name.clone(), role: hit.role.0, rect: hit.rect })
    }

    fn at_point(&self, x: i32, y: i32) -> HWND {
        unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) }
    }

    /// Like `at_point`, after the bar has moved if it was there.
    fn behind_bar(&self, x: i32, y: i32) -> HWND {
        let top = self.at_point(x, y);
        if process_of(top) != std::process::id() {
            return top;
        }
        crate::shell::make_way(top.0 as isize, (x, y));
        self.at_point(x, y)
    }

    /// Is the app we're using really what's visible at this spot?
    fn uncovered(&self, w: Window, x: i32, y: i32) -> Try<()> {
        let top = process_of(self.behind_bar(x, y));
        if top == process_of(hwnd(w)) {
            Ok(())
        } else if top == std::process::id() {
            Err("The Serene bar is in the way. Drag it aside, then ask again.".into())
        } else {
            Err("Another window is in the way, so I didn’t click.".into())
        }
    }
}

impl Desktop for WinDesktop {
    fn foreground(&mut self) -> Window {
        Window(unsafe { GetForegroundWindow() }.0 as isize)
    }

    fn is_ours(&mut self, w: Window) -> bool {
        process_of(hwnd(w)) == std::process::id()
    }

    fn activate(&mut self, w: Window) -> Try<()> {
        unsafe {
            if !IsWindow(Some(hwnd(w))).as_bool() {
                return Err("That window is closed.".into());
            }
            if IsIconic(hwnd(w)).as_bool() {
                let _ = ShowWindow(hwnd(w), SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd(w));
        }
        Ok(())
    }

    fn check(&mut self, w: Window) -> Try<()> {
        let blocked = unsafe {
            !elevated(GetCurrentProcess()).unwrap_or(false)
                && match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_of(hwnd(w))) {
                    Ok(p) => {
                        // Not being allowed to look means the same thing.
                        let e = elevated(p).unwrap_or(true);
                        let _ = CloseHandle(p);
                        e
                    }
                    Err(_) => true,
                }
        };
        if blocked {
            Err("This app runs as administrator, so Serene can’t control it.".into())
        } else {
            Ok(())
        }
    }

    fn open(&mut self, name: &str) -> Try<String> {
        self.open_or_switch(name)
    }

    fn find(&mut self, w: Window, name: &str) -> Try<Found> {
        self.uia()?;
        let browser = self.is_browser(w);
        let mut result = Err(String::new());
        // Browsers only start sharing their buttons once somebody asks.
        for pause in [0, 250, 600] {
            sleep(Duration::from_millis(pause));
            result = match self.all(w) {
                // What's on the page comes before the browser's own buttons.
                Ok(hits) => match page(&hits).filter(|_| browser) {
                    Some(p) => {
                        let (inner, outer): (Vec<Hit>, Vec<Hit>) = hits.into_iter().partition(|h| within(h.rect, p));
                        choose(inner, name).or_else(|e| if e.starts_with("I can’t find") { choose(outer, name) } else { Err(e) })
                    }
                    None => choose(hits, name),
                },
                Err(_) => Err("This app didn’t answer. Try again in a moment.".into()),
            };
            if result.is_ok() || result.as_ref().is_err_and(|e| e.starts_with("I found")) {
                break;
            }
        }
        let hit = result?;
        let id = runtime_id(&hit.el);
        self.last = Some((id.clone(), hit.el));
        Ok(Found { id, name: hit.name, role: hit.role.0, rect: hit.rect })
    }

    fn pointer(&mut self) -> (i32, i32) {
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        (p.x, p.y)
    }

    fn at(&mut self, w: Window, x: i32, y: i32) -> Try<Option<Found>> {
        // This is also used for where the mouse is, so the bar stays.
        if process_of(self.at_point(x, y)) != process_of(hwnd(w)) {
            return Err("The pointer isn’t over the app you’re using.".into());
        }
        let uia = self.uia()?;
        unsafe {
            // Windows can answer with an invisible window that clicks go through.
            let first = uia.ElementFromPoint(POINT { x, y }).ok().filter(|e| e.CurrentProcessId().is_ok_and(|p| p as u32 == process_of(hwnd(w))));
            let Some(first) = first else { return Ok(self.inside(w, x, y)) };
            let read = |e: &IUIAutomationElement| Found {
                id: runtime_id(e),
                name: e.CurrentName().map(|n| String::from_utf16_lossy(&n)).unwrap_or_default(),
                role: e.CurrentControlType().map(|r| r.0).unwrap_or_default(),
                rect: e.CurrentBoundingRectangle().map(rect).unwrap_or_default(),
            };
            // The words on a button sit inside it. Report the button.
            let mut now = Some(first.clone());
            for _ in 0..4 {
                let Some(e) = now else { break };
                let f = read(&e);
                if CLICKABLE.iter().any(|c| c.0 == f.role) {
                    // In File Explorer, the name and date are boxes inside a row.
                    let row = (f.role == UIA_EditControlTypeId.0).then(|| uia.ControlViewWalker().and_then(|w| w.GetParentElement(&e)).ok()).flatten().map(|p| read(&p));
                    let row = row.filter(|r| [UIA_ListItemControlTypeId.0, UIA_DataItemControlTypeId.0].contains(&r.role) && !r.name.trim().is_empty());
                    return Ok(Some(row.unwrap_or(f)));
                }
                now = uia.ControlViewWalker().and_then(|w| w.GetParentElement(&e)).ok();
            }
            Ok(Some(read(&first)))
        }
    }

    fn mark(&mut self, f: &Found) {
        self.marks.show(f.rect);
    }

    fn click(&mut self, w: Window, f: &Found) -> Try<()> {
        let el = match &self.last {
            Some((id, el)) if *id == f.id => el.clone(),
            _ => return Err(format!("{} changed, so I didn’t click.", f.name)),
        };
        unsafe {
            if !el.CurrentIsEnabled().is_ok_and(|b| b.as_bool()) {
                return Err(format!("{} is turned off right now.", f.name));
            }
            // A text box only needs the cursor, so the mouse can stay where it is.
            if f.role == UIA_EditControlTypeId.0 && el.SetFocus().is_ok() {
                sleep(Duration::from_millis(60));
                if el.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()) {
                    self.marks.pressed();
                    return Ok(());
                }
            }
            if DIRECT.iter().any(|r| r.0 == f.role) {
                if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                    self.marks.pressed();
                    return match p.Invoke() {
                        Ok(()) => Ok(()),
                        // The button was pressed, and the app is busy showing something.
                        Err(e) if e.code().0 as u32 == UIA_E_TIMEOUT => Ok(()),
                        // Never press twice: it may have worked.
                        Err(_) => Err(format!("{} didn’t respond. Check the app before trying again.", f.name)),
                    };
                }
            }
        }
        let (x, y) = (f.rect.x + f.rect.w / 2, f.rect.y + f.rect.h / 2);
        self.uncovered(w, x, y)?;
        self.marks.pressed();
        self.click_at(x, y, ClickKind::Single)
    }

    fn glimpse(&mut self, r: Rect) -> Vec<u8> {
        crate::screen::glance(r).unwrap_or_default()
    }

    fn click_at(&mut self, x: i32, y: i32, kind: ClickKind) -> Try<()> {
        let_go(&[VK_LBUTTON, VK_RBUTTON], "the mouse button")?;
        keys_free()?;
        let back = self.pointer();
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let left = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP];
        let right = [MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP];
        let buttons = if (kind == ClickKind::Right) != swapped { right } else { left };
        send(&[move_to(x, y)])?;
        // Some pages only make a button ready once the pointer is over it, and miss
        // a press that's over at once. Longer than this, and the page may move meanwhile.
        sleep(Duration::from_millis(12));
        self.marks.pressed();
        for _ in 0..if kind == ClickKind::Double { 2 } else { 1 } {
            let down = send(&[mouse(buttons[0], 0, 0, 0)]);
            sleep(Duration::from_millis(8));
            // Always let go, whatever happened.
            send(&[mouse(buttons[1], 0, 0, 0)]).and(down)?;
        }
        if back != (x, y) {
            // Give the app a moment to see where the click was, then put the mouse back.
            sleep(Duration::from_millis(40));
            let _ = unsafe { SetCursorPos(back.0, back.1) };
        }
        Ok(())
    }

    fn scroll(&mut self, w: Window, amount: i32) -> Try<()> {
        keys_free()?;
        let (x, y) = self.pointer();
        let wheel = mouse(MOUSEEVENTF_WHEEL, -amount, 0, 0);
        if process_of(self.at_point(x, y)) == process_of(hwnd(w)) {
            return send(&[wheel]);
        }
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd(w), &mut r) }.map_err(|_| "That window is closed.".to_string())?;
        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        self.uncovered(w, cx, cy)?;
        send(&[move_to(cx, cy), wheel])?;
        sleep(Duration::from_millis(12));
        let _ = unsafe { SetCursorPos(x, y) };
        Ok(())
    }

    fn frame(&mut self, w: Window, f: Frame) -> Try<()> {
        let what = match f {
            Frame::Minimize => SC_MINIMIZE,
            Frame::Maximize => SC_MAXIMIZE,
            Frame::Close => SC_CLOSE,
        };
        unsafe { PostMessageW(Some(hwnd(w)), WM_SYSCOMMAND, WPARAM(what as usize), LPARAM(0)) }.map_err(|_| "That window didn’t answer.".to_string())
    }

    fn press(&mut self, c: Chord) -> Try<()> {
        keys_free()?;
        let held: Vec<VIRTUAL_KEY> = [(c.ctrl, VK_CONTROL), (c.alt, VK_MENU), (c.shift, VK_SHIFT), (c.win, VK_LWIN)]
            .into_iter()
            .filter_map(|(on, k)| on.then_some(k))
            .collect();
        let (k, extended) = vk(c.key);
        let scan = |k: VIRTUAL_KEY| unsafe { MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_VSC) as u16 };
        let ext = if extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
        let mut all: Vec<INPUT> = held.iter().map(|k| key(*k, scan(*k), KEYBD_EVENT_FLAGS(0))).collect();
        all.push(key(k, scan(k), ext));
        all.push(key(k, scan(k), ext | KEYEVENTF_KEYUP));
        all.extend(held.iter().rev().map(|k| key(*k, scan(*k), KEYEVENTF_KEYUP)));
        send(&all)
    }

    fn type_char(&mut self, c: char) -> Try<()> {
        keys_free()?;
        let mut units = [0u16; 2];
        let all: Vec<INPUT> = c
            .encode_utf16(&mut units)
            .iter()
            .flat_map(|u| [key(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE), key(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)])
            .collect();
        send(&all)
    }

    fn label(&mut self, text: &str) {
        self.marks.label(text);
    }

    fn search(&mut self, query: &str, browser: Option<&str>) -> Try<String> {
        self.went = None;
        crate::apps::search(query, browser)
    }

    fn visit(&mut self, address: &str, browser: Option<&str>) -> Try<String> {
        self.remember_windows();
        let new = std::mem::take(&mut self.next_new) || self.all_new;
        self.went = None;
        if !new && serene_core::site::is_home(address) && self.switch_to_site(address, browser) {
            return Ok("Your browser".into());
        }
        crate::apps::visit(address, browser)
    }

    fn fresh(&mut self) {
        self.next_new = true;
    }

    fn switched(&mut self) -> Option<Window> {
        self.went
    }

    fn go(&mut self, w: Window, address: &str) -> bool {
        self.went = None;
        if self.all_new || self.foreground() != w || !self.is_browser(w) {
            return false;
        }
        let Ok(hits) = self.all(w) else { return false };
        let Some(p) = page(&hits) else { return false };
        let Some(bar) = hits.iter().filter(|h| h.role == UIA_EditControlTypeId && h.rect.y + h.rect.h <= p.y + 4).max_by_key(|h| h.rect.w) else { return false };
        let put = || -> windows::core::Result<()> {
            unsafe {
                bar.el.SetFocus()?;
                bar.el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?.SetValue(&windows::core::BSTR::from(address))
            }
        };
        if put().is_err() {
            return false;
        }
        sleep(Duration::from_millis(60));
        // The browser may have finished the address with one from its history.
        let same = value(&bar.el).as_deref() == Some(address);
        let here = unsafe { bar.el.CurrentHasKeyboardFocus() }.is_ok_and(|b| b.as_bool()) && self.foreground() == w;
        if !same || !here || self.press(Chord::new(Key::Enter)).is_err() {
            return false;
        }
        self.went = Some(w);
        true
    }

    fn address(&mut self, w: Window) -> Option<String> {
        let hits = self.all(w).ok()?;
        let p = page(&hits)?;
        // The address bar is the widest box above the page.
        let bar = hits.iter().filter(|h| h.role == UIA_EditControlTypeId && h.rect.y + h.rect.h <= p.y + 4).max_by_key(|h| h.rect.w)?;
        value(&bar.el)
    }

    fn clicked(&mut self) -> bool {
        // Every button, even after one of them was found.
        [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().fold(false, |any, k| unsafe { GetAsyncKeyState(k.0 as i32) } != 0 || any)
    }

    fn text_in(&mut self, w: Window, f: &Found) -> Option<String> {
        self.again(w, f).ok()?;
        value(&self.last.as_ref()?.1)
    }

    fn is_browser(&mut self, w: Window) -> bool {
        BROWSERS.contains(&program(hwnd(w)).to_lowercase().as_str())
    }

    fn tabs(&mut self, w: Window) -> Vec<(Found, bool)> {
        self.open_tabs(w)
    }

    fn all_tabs(&mut self) -> Vec<Tab> {
        self.every_tab()
    }

    fn titles(&mut self) -> Vec<String> {
        crate::already::other_titles()
    }

    fn app_names(&mut self) -> Vec<String> {
        // Reading them takes a moment, and they rarely change.
        if self.names.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(600)) {
            let all = crate::apps::installed().into_iter().map(|a| a.0).filter(|n| n.chars().count() < 30 && !n.to_lowercase().contains("uninstall")).collect::<Vec<String>>();
            // Nobody says the company as well.
            let short: Vec<String> = all.iter().filter_map(|n| n.strip_prefix("Google ").or_else(|| n.strip_prefix("Microsoft "))).filter(|n| n.len() > 3).map(String::from).collect();
            let all = all.into_iter().chain(short).collect();
            self.names = Some((std::time::Instant::now(), all));
        }
        self.names.as_ref().map(|n| n.1.clone()).unwrap_or_default()
    }

    fn pc(&mut self, p: &Pc) -> Try<String> {
        use crate::pc::*;
        match p {
            Pc::Volume(l) => return volume(*l).map(|n| format!("The volume is {n} % now.")),
            Pc::Brightness(l) => return brightness(*l).map(|n| format!("The brightness is {n} % now.")),
            Pc::Lock => return lock().map(|_| "The PC is locked.".into()),
            Pc::Status => return Ok(status()),
            Pc::Weather(place) => return self.weather.ok_or("there is no weather here")?(place),
            _ => {}
        }
        let all = self.notes.as_ref().ok_or("nothing can be remembered here")?;
        let mut n = all.lock().unwrap_or_else(|e| e.into_inner());
        match p {
            Pc::Remind { when, every, text } => n.remind(when, *every, text, &now()),
            Pc::Unremind(what) => n.unremind(what),
            Pc::Remember(fact) => n.remember(fact),
            Pc::Forget(what) => n.forget(what),
            _ => Ok(n.reminders()),
        }
    }

    fn notes(&mut self) -> String {
        self.notes.as_ref().map(|n| n.lock().unwrap_or_else(|e| e.into_inner()).told(&crate::pc::now())).unwrap_or_default()
    }

    fn memory(&mut self) -> Option<&mut serene_core::memory::Memory> {
        let m = self.memory.as_mut()?;
        if serene_core::memory::LEARN.load(std::sync::atomic::Ordering::SeqCst) {
            return Some(m);
        }
        m.forget_all();
        None
    }

    fn top_window(&mut self) -> Option<Window> {
        crate::already::windows().into_iter().map(|o| o.window).find(|w| !self.is_ours(*w))
    }

    fn open_titles(&mut self) -> Vec<String> {
        crate::already::windows().into_iter().map(|o| o.title.chars().take(60).collect()).take(15).collect()
    }

    fn raise_new(&mut self) -> bool {
        self.raise()
    }

    fn window_called(&mut self, name: &str) -> Option<(Window, String)> {
        self.open_window(name)
    }

    fn to_front(&mut self, w: Window) -> bool {
        self.foreground() == w || (unsafe { IsWindow(Some(hwnd(w))) }.as_bool() && self.bring(w))
    }

    fn show_tab(&mut self, w: Window, tab: &Found) -> bool {
        self.choose_tab(w, tab)
    }

    fn has_tabs(&mut self, w: Window) -> bool {
        self.is_browser(w) || ["explorer", "windowsterminal"].contains(&program(hwnd(w)).to_lowercase().as_str())
    }

    fn again(&mut self, w: Window, f: &Found) -> Try<Found> {
        let hits = self.all(w).map_err(|_| "This app didn’t answer. Try again in a moment.".to_string())?;
        // Two things can share a name, so the id has to match too.
        let hit = hits.into_iter().filter(|h| h.name == f.name && h.role.0 == f.role).find(|h| runtime_id(&h.el) == f.id);
        let hit = hit.ok_or_else(|| format!("{} isn’t there any more.", f.name))?;
        self.last = Some((f.id.clone(), hit.el));
        Ok(Found { id: f.id.clone(), name: hit.name, role: hit.role.0, rect: hit.rect })
    }

    fn view(&mut self, w: Window) -> Try<View> {
        let (hits, nameless) = self.all_and_icons(w).map_err(|_| "This app didn’t answer.".to_string())?;
        let icons = self.icons(&hits, nameless);
        let page = if self.is_browser(w) { page(&hits) } else { None };
        let mut items: Vec<Item> = vec![];
        let texts = hits.iter().filter(|h| h.role == UIA_TextControlTypeId).take(600).map(|h| (h.name.clone(), h.rect)).collect();
        for h in hits {
            let Some(kind) = kind(h.role) else { continue };
            if items.iter().any(|i| i.found.name == h.name && i.found.rect == h.rect) {
                continue;
            }
            items.push(Item { kind, found: Found { id: runtime_id(&h.el), name: h.name, role: h.role.0, rect: h.rect } });
            if items.len() == 400 {
                break;
            }
        }
        let mut title = [0u16; 200];
        let n = unsafe { GetWindowTextW(hwnd(w), &mut title) } as usize;
        Ok(View { app: program(hwnd(w)), title: String::from_utf16_lossy(&title[..n]), items, page, texts, icons })
    }

    fn picture(&mut self, w: Window) -> Try<Picture> {
        crate::picture::of(hwnd(w)).ok_or_else(|| "I couldn’t take a picture of that window.".into())
    }

    fn is_terminal(&mut self, w: Window) -> bool {
        let mut name = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd(w), &mut name) } as usize;
        let class = String::from_utf16_lossy(&name[..n]);
        ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "mintty", "PuTTY"].contains(&class.as_str())
            || ["wezterm-gui", "alacritty", "kitty", "powershell_ise"].contains(&program(hwnd(w)).to_lowercase().as_str())
    }

    fn screen(&mut self, w: Window) -> Try<Rect> {
        let shot = crate::screen::take(hwnd(w)).ok_or("I couldn’t look at that window.")?;
        let area = shot.area;
        self.shot = Some(shot);
        Ok(area)
    }

    fn shown(&mut self) -> Try<Picture> {
        let shot = self.shot.as_ref().ok_or("I couldn’t take a picture of that window.")?;
        Ok(Picture { png: shot.packed().ok_or("I couldn’t take a picture of that window.")?, area: shot.area })
    }

    fn written(&mut self) -> Option<String> {
        let el = unsafe { self.uia.as_ref()?.GetFocusedElement() }.ok()?;
        // A web page answers with its address, which isn't something written.
        let role = unsafe { el.CurrentControlType() }.ok()?;
        [UIA_EditControlTypeId, UIA_ComboBoxControlTypeId].contains(&role).then(|| value(&el)).flatten()
    }

    fn moving(&mut self, first: bool) -> bool {
        // Only the window in use. A video in another one never stops.
        let Some(a) = self.shot.as_ref().map(|s| s.area) else { return false };
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(GetForegroundWindow(), &mut r) };
        let (x, y) = (r.left.max(a.x), r.top.max(a.y));
        let part = Rect { x, y, w: r.right.min(a.x + a.w) - x, h: r.bottom.min(a.y + a.h) - y };
        let part = if part.w > 50 && part.h > 50 { part } else { a };
        let Some(now) = crate::screen::glance(part) else { return false };
        let was = std::mem::replace(&mut self.glance, now);
        first || crate::screen::moved(&was, &self.glance)
    }

    fn shows(&mut self, w: Window, name: &str) -> bool {
        let p = program(hwnd(w)).to_lowercase();
        let p = p.strip_prefix("ms").unwrap_or(&p);
        p.len() > 2 && name.to_lowercase().replace(' ', "").contains(p) || (name == "your browser" && self.is_browser(w))
    }

    fn changed(&mut self, x: i32, y: i32) -> bool {
        self.shot.as_ref().is_some_and(|s| s.changed(x, y))
    }

    fn window_at(&mut self, x: i32, y: i32) -> Window {
        Window(self.behind_bar(x, y).0 as isize)
    }

    fn hover(&mut self, x: i32, y: i32) -> Try<()> {
        send(&[move_to(x, y)])
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Try<()> {
        let_go(&[VK_LBUTTON, VK_RBUTTON], "the mouse button")?;
        keys_free()?;
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let (down, up) = if swapped { (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP) } else { (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP) };
        self.marks.pressed();
        send(&[move_to(from.0, from.1), mouse(down, 0, 0, 0)])?;
        // Apps only see a drag if the mouse travels.
        let mut moved = Ok(());
        for i in 1..=16 {
            sleep(Duration::from_millis(14));
            let on = |a: i32, b: i32| a + (b - a) * i / 16;
            moved = moved.and(send(&[move_to(on(from.0, to.0), on(from.1, to.1))]));
        }
        sleep(Duration::from_millis(60));
        // Always let go, whatever happened on the way.
        send(&[mouse(up, 0, 0, 0)]).and(moved)
    }

    fn scroll_at(&mut self, w: Window, at: Option<(i32, i32)>, amount: i32) -> Try<()> {
        let Some((x, y)) = at else { return self.scroll(w, amount) };
        keys_free()?;
        self.uncovered(w, x, y)?;
        let back = self.pointer();
        send(&[move_to(x, y), mouse(MOUSEEVENTF_WHEEL, -amount, 0, 0)])?;
        sleep(Duration::from_millis(12));
        let _ = unsafe { SetCursorPos(back.0, back.1) };
        Ok(())
    }

    fn copy(&mut self, r: Rect) -> Try<()> {
        let shot = crate::screen::take(HWND(self.foreground().0 as *mut _)).ok_or("I couldn’t take a picture of the screen.")?;
        crate::screen::to_clipboard(&shot.part(r).ok_or("That part isn’t on the screen.")?).ok_or_else(|| "I couldn’t copy the picture.".into())
    }

    fn focused(&mut self) -> Option<String> {
        unsafe { self.uia.as_ref()?.GetFocusedElement().ok()?.CurrentName().ok().map(|n| String::from_utf16_lossy(&n)) }
    }

    fn on_button(&mut self) -> bool {
        let role = unsafe { self.uia.as_ref().and_then(|u| u.GetFocusedElement().ok()).and_then(|e| e.CurrentControlType().ok()) };
        role.is_some_and(|r| CLICKABLE.contains(&r) && ![UIA_EditControlTypeId, UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId].contains(&r))
    }

    fn in_password(&mut self) -> bool {
        unsafe {
            let Some(e) = self.uia.as_ref().and_then(|u| u.GetFocusedElement().ok()) else { return false };
            e.CurrentIsPassword().is_ok_and(|p| p.as_bool())
        }
    }

    fn is_editor(&mut self, w: Window) -> bool {
        ["notepad", "winword", "wordpad", "soffice", "soffice.bin", "excel", "powerpnt", "mspaint", "onenote"].contains(&program(hwnd(w)).to_lowercase().as_str())
    }

    fn holds_files(&mut self, w: Window) -> bool {
        program(hwnd(w)).eq_ignore_ascii_case("explorer")
    }
}

pub(crate) const BROWSERS: &[&str] = &["chrome", "msedge", "firefox", "brave", "opera", "vivaldi"];

/// “chrome”, “explorer”
fn program(w: HWND) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_of(w)) else { return String::new() };
        let (mut path, mut n) = ([0u16; 1024], 1024);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(path.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        let path = String::from_utf16_lossy(&path[..if ok { n as usize } else { 0 }]);
        path.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_string()
    }
}

/// “SettingsButton” is “settings”. Nothing for an id that a computer made up.
fn from_id(id: &str) -> Option<String> {
    let mut words = String::new();
    let mut before = ' ';
    for c in id.chars() {
        if c.is_ascii_digit() || !c.is_ascii() || c == ':' || c == '{' {
            return None;
        }
        if c.is_uppercase() && before.is_lowercase() {
            words.push(' ');
        }
        words.push(if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' });
        before = c;
    }
    let all: Vec<&str> = words.split_whitespace().filter(|w| !matches!(*w, "part" | "btn" | "button" | "icon" | "id" | "img" | "image" | "ctl" | "control")).collect();
    let t = all.join(" ");
    // “fjkdq” isn't a word either.
    (all.iter().any(|w| w.len() > 2 && w.contains(['a', 'e', 'i', 'o', 'u', 'y'])) && t.len() <= 40).then_some(t)
}

#[allow(non_upper_case_globals)]
fn kind(role: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    Some(match role {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => "button",
        UIA_CheckBoxControlTypeId => "checkbox",
        UIA_ComboBoxControlTypeId => "dropdown",
        UIA_EditControlTypeId => "text box",
        UIA_HyperlinkControlTypeId => "link",
        UIA_ListItemControlTypeId | UIA_DataItemControlTypeId | UIA_TreeItemControlTypeId => "item",
        UIA_MenuItemControlTypeId => "menu",
        UIA_RadioButtonControlTypeId => "option",
        UIA_TabItemControlTypeId => "tab",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::plain;

    /// Only reads, and prints numbers: what it finds in the open windows, and how fast.
    #[test]
    #[ignore = "looks at the windows that are open"]
    fn icons_in_the_open_windows() {
        use super::*;
        unsafe extern "system" fn each(w: HWND, all: LPARAM) -> windows::core::BOOL {
            let mut r = RECT::default();
            unsafe {
                if IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() && GetWindowRect(w, &mut r).is_ok() && r.right - r.left > 400 && r.bottom - r.top > 300 {
                    (*(all.0 as *mut Vec<Window>)).push(Window(w.0 as isize));
                }
            }
            true.into()
        }
        crate::init();
        let mut all: Vec<Window> = vec![];
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
        let mut d = WinDesktop::new(Marks::start());
        for w in all.into_iter().take(8) {
            if d.screen(w).is_err() {
                continue;
            }
            let (mut times, mut v) = (vec![], View::default());
            for _ in 0..3 {
                let t = std::time::Instant::now();
                v = d.view(w).unwrap_or_default();
                times.push(t.elapsed().as_millis());
            }
            println!("{}: {} things, {} icons without a name, {} of them named by the app, ms {times:?}", v.app, v.items.len(), v.icons.len(), v.icons.iter().filter(|i| !i.name.is_empty()).count());
        }
    }

    #[test]
    fn makes_a_name_of_what_an_app_calls_its_icon() {
        for (id, want) in [("SettingsButton", Some("settings")), ("PART_CloseButton", Some("close")), ("btnAttachFile", Some("attach file")), ("zoom-in", Some("zoom in")), (":r1:", None), ("item42", None), ("", None), ("button", None), ("xkcd", None)] {
            assert_eq!(super::from_id(id).as_deref(), want, "{id}");
        }
    }

    #[test]
    fn reads_button_names_the_way_people_say_them() {
        for (raw, want) in [("&Save", "save"), ("Save as…", "save as"), ("Save (Ctrl+S)", "save"), ("Name:", "name"), ("(none)", "(none)")] {
            assert_eq!(plain(raw), want);
        }
    }
}
