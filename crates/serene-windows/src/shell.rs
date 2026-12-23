//! One quiet thread for the shortcut, the tray icon and watching for your keys
//! while a task runs.
use crate::{draw, marks};
use serene_core::{Control, Phase, Window};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::SeqCst};
use std::sync::{mpsc, Arc, OnceLock};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// The shortcut or the tray icon.
    Toggle,
    Show,
    Settings,
    ShortcutTaken(usize),
    /// Esc, or Stop in the menu, while the microphone is on.
    StopListening,
    Quit,
}

pub const SHORTCUTS: [(&str, HOT_KEY_MODIFIERS, VIRTUAL_KEY); 4] = [
    ("Ctrl + Space", MOD_CONTROL, VK_SPACE),
    ("Ctrl + Shift + Space", HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0), VK_SPACE),
    ("Ctrl + Alt + Space", HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0), VK_SPACE),
    ("Ctrl + Alt + F", HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0), VIRTUAL_KEY(b'F' as u16)),
];

pub const AIS: [&str; 6] = ["On this PC", "ChatGPT", "Claude", "Gemini", "Ollama", "Antigravity"];
/// Where some of them are in that list.
pub const CLAUDE: usize = 2;
pub const GEMINI: usize = 3;
pub const OLLAMA: usize = 4;
pub const ANTIGRAVITY: usize = 5;

const TRAY: u32 = WM_APP + 1;
const WATCH: u32 = WM_APP + 2;
const SHORTCUT: u32 = WM_APP + 3;
const SHOW: u32 = WM_APP + 5;
const CLASS: windows::core::PCWSTR = w!("SereneListener");

static LAST_FRONT: AtomicIsize = AtomicIsize::new(0);
static LISTENER: AtomicIsize = AtomicIsize::new(0);
static TASKBAR: AtomicU32 = AtomicU32::new(0);
static LISTENING: AtomicBool = AtomicBool::new(false);
static CONTROL: OnceLock<Arc<Control>> = OnceLock::new();

struct Local {
    tell: Rc<dyn Fn(Signal)>,
    icon: HICON,
    hook: Option<HHOOK>,
    task: bool,
    held: [bool; 256],
}
thread_local!(static LOCAL: RefCell<Option<Local>> = const { RefCell::new(None) });

#[derive(Clone, Copy)]
pub struct Shell(isize);

impl Shell {
    fn post(&self, m: u32, a: usize) {
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), m, WPARAM(a), LPARAM(0)) };
    }
    /// Watches your keyboard only while a task runs, so typing can pause it.
    pub fn watch(&self, on: bool) {
        self.post(WATCH, on as usize)
    }
    /// While the microphone is on, Esc turns it off from any app.
    pub fn listening(&self, on: bool) {
        LISTENING.store(on, SeqCst);
        self.post(WATCH, 2)
    }
    pub fn shortcut(&self, i: usize) {
        self.post(SHORTCUT, i)
    }
    pub fn quit(&self) {
        self.post(WM_CLOSE, 0)
    }
}

pub fn is_listening() -> bool {
    LISTENING.load(SeqCst)
}

/// Gives the keyboard back to the window somebody came from.
pub fn give_back(bar: isize) {
    let to = HWND(last_front().0 as *mut _);
    if bar_in_front(bar) && !to.is_invalid() {
        let _ = unsafe { SetForegroundWindow(to) };
    }
}

/// Call before quitting. Without this the icon lingers in the tray.
pub fn remove_icon() {
    let h = HWND(LISTENER.load(SeqCst) as *mut _);
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &tray_data(h, HICON::default())) };
}

/// False if Serene is already running. That one comes to the front instead.
pub fn only_one() -> bool {
    unsafe {
        let made = CreateMutexW(None, false, w!("Local\\SereneRunning"));
        if made.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        if let Ok(h) = FindWindowW(CLASS, None) {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = PostMessageW(Some(h), SHOW, WPARAM(0), LPARAM(0));
        }
        false
    }
}

fn useful(h: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if h.is_invalid() || pid == std::process::id() || !IsWindowVisible(h).as_bool() {
            return false;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(h, &mut name) as usize;
        let name = String::from_utf16_lossy(&name[..n]);
        // The taskbar and its popups are how you got here, not what you were using.
        !["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland", "ForegroundStaging", "XamlExplorerHostIslandWindow"]
            .contains(&name.as_str())
    }
}

/// The window somebody was using before they came to Serene.
pub fn last_front() -> Window {
    let now = unsafe { GetForegroundWindow() };
    if useful(now) {
        LAST_FRONT.store(now.0 as isize, SeqCst);
    }
    let h = HWND(LAST_FRONT.load(SeqCst) as *mut _);
    Window(if useful(h) { h.0 as isize } else { 0 })
}

unsafe extern "system" fn front_changed(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    if useful(h) {
        LAST_FRONT.store(h.0 as isize, SeqCst);
    }
}

fn tell(s: Signal) {
    // Let go of LOCAL first: showing a window can bring a key press in here.
    let f = LOCAL.with_borrow(|l| l.as_ref().map(|l| l.tell.clone()));
    if let Some(f) = f {
        f(s)
    }
}

unsafe extern "system" fn on_key(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
    // Ignore the keys Serene presses itself, but not an on-screen keyboard.
    if code >= 0 && k.dwExtraInfo != crate::desktop::OURS {
        let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let i = (k.vkCode & 255) as usize;
        let again = LOCAL.with_borrow_mut(|l| l.as_mut().is_some_and(|l| std::mem::replace(&mut l.held[i], down)));
        let vk = VIRTUAL_KEY(k.vkCode as u16);
        let only_modifier = [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_CAPITAL].contains(&vk);
        // A question that's open takes Esc as a no, and you can go on talking.
        if down && !again && vk == VK_ESCAPE && is_listening() && CONTROL.get().is_none_or(|c| c.phase() != Phase::Asking) {
            if let Some(c) = CONTROL.get() {
                c.stop();
            }
            tell(Signal::StopListening);
            return LRESULT(1);
        }
        if down && !again && !only_modifier && CONTROL.get().is_some_and(|c| c.user_key(vk == VK_ESCAPE)) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// Watches keys while a task runs or the microphone is on, and never otherwise.
fn watch(task: Option<bool>) {
    let (on, hooked) = LOCAL.with_borrow_mut(|l| {
        l.as_mut().map_or((false, false), |l| {
            l.task = task.unwrap_or(l.task);
            (l.task || is_listening(), l.hook.is_some())
        })
    });
    if on == hooked {
        return;
    }
    unsafe {
        if let Some(h) = LOCAL.with_borrow_mut(|l| l.as_mut().and_then(|l| l.hook.take())) {
            let _ = UnhookWindowsHookEx(h);
        }
        if on {
            // Enter may still be down from sending the request. That isn't typing.
            let held = std::array::from_fn(|i| GetAsyncKeyState(i as i32) < 0);
            let module = GetModuleHandleW(None).map(|m| m.into()).ok();
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0).ok();
            LOCAL.with_borrow_mut(|l| {
                if let Some(l) = l {
                    (l.held, l.hook) = (held, hook);
                }
            });
        }
    }
}

fn tray_data(h: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: icon,
        ..Default::default()
    };
    for (o, c) in d.szTip.iter_mut().zip("Serene".encode_utf16()) {
        *o = c;
    }
    d
}

fn make_icon() -> windows::core::Result<HICON> {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16) as u32;
        let colour = marks::bitmap(&draw::icon(size))?;
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: BOOL(1), hbmMask: mask, hbmColor: colour, ..Default::default() });
        let _ = DeleteObject(colour.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

fn set_shortcut(h: HWND, i: usize) {
    let (_, mods, key) = SHORTCUTS[i.min(SHORTCUTS.len() - 1)];
    let ok = unsafe {
        let _ = UnregisterHotKey(Some(h), 1);
        RegisterHotKey(Some(h), 1, mods | MOD_NOREPEAT, key.0 as u32).is_ok()
    };
    if !ok {
        tell(Signal::ShortcutTaken(i));
    }
}

/// Right click on the tray icon. Every choice is in the settings in the bar.
fn menu(h: HWND) -> windows::core::Result<()> {
    let working = CONTROL.get().is_some_and(|c| c.phase() != Phase::Idle);
    let busy = working || is_listening();
    let picked = unsafe {
        let m = CreatePopupMenu()?;
        AppendMenuW(m, MF_STRING, 1, if busy { w!("Stop") } else { w!("Ask Serene") })?;
        AppendMenuW(m, MF_STRING, 2, w!("Settings"))?;
        AppendMenuW(m, MF_SEPARATOR, 0, None)?;
        AppendMenuW(m, MF_STRING, 3, w!("Quit Serene"))?;
        let mut p = POINT::default();
        GetCursorPos(&mut p)?;
        // Without this the menu stays open when you click elsewhere.
        let _ = SetForegroundWindow(h);
        let picked = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
        let _ = PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        picked.0
    };
    match picked {
        1 if busy => {
            if let Some(c) = CONTROL.get() {
                c.stop()
            }
            if is_listening() {
                tell(Signal::StopListening);
            }
        }
        1 => tell(Signal::Show),
        2 => tell(Signal::Settings),
        3 => tell(Signal::Quit),
        _ => {}
    }
    Ok(())
}

unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    match m {
        WM_HOTKEY => {
            last_front();
            tell(Signal::Toggle);
        }
        TRAY => match b.0 as u32 {
            WM_LBUTTONUP => tell(Signal::Toggle),
            WM_RBUTTONUP => {
                let _ = menu(h);
            }
            _ => {}
        },
        WATCH => watch((a.0 < 2).then_some(a.0 == 1)),
        SHORTCUT => set_shortcut(h, a.0),
        SHOW => tell(Signal::Show),
        WM_CLOSE => tell(Signal::Quit),
        _ => {
            // Explorer restarted, and forgot the icon.
            if m != 0 && m == TASKBAR.load(SeqCst) {
                let icon = LOCAL.with_borrow(|l| l.as_ref().map(|l| l.icon)).unwrap_or_default();
                let _ = Shell_NotifyIconW(NIM_ADD, &tray_data(h, icon));
            }
            return DefWindowProcW(h, m, a, b);
        }
    }
    LRESULT(0)
}

pub fn start(control: Arc<Control>, shortcut: usize, signal: impl Fn(Signal) + Send + 'static) -> Result<Shell, String> {
    let _ = CONTROL.set(control);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        let made = (|| {
            let module = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
            TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), SeqCst);
            CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!("Serene"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None)
        })();
        let h = match made {
            Ok(h) => h,
            Err(e) => {
                let _ = tx.send(Err(e.message()));
                return;
            }
        };
        LISTENER.store(h.0 as isize, SeqCst);
        let icon = make_icon().unwrap_or_default();
        LOCAL.set(Some(Local { tell: Rc::new(signal), icon, hook: None, task: false, held: [false; 256] }));
        last_front();
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front_changed), 0, 0, WINEVENT_OUTOFCONTEXT);
        let _ = Shell_NotifyIconW(NIM_ADD, &tray_data(h, icon));
        let _ = tx.send(Ok(Shell(h.0 as isize)));
        set_shortcut(h, shortcut);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    });
    rx.recv().map_err(|e| e.to_string())?
}

/// The bar draws its own outline and shadow. Let the desktop show through the
/// rest, and turn off the corners and line Windows adds.
pub fn plain_window(h: isize) {
    use windows::Win32::Graphics::Dwm::*;
    let all = windows::Win32::UI::Controls::MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
    let square = DWMWCP_DONOTROUND.0;
    let none: u32 = 0xFFFF_FFFE;
    let h = HWND(h as *mut _);
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(h, &all);
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &square as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &none as *const _ as *const _, 4);
    }
    no_buttons(h);
}

/// Windows draws its own small buttons on any window that could have them, even
/// through the bar. The window library asks for them again whenever something
/// about the window changes, so they're taken out of every such request.
fn no_buttons(h: HWND) {
    static BEFORE: AtomicIsize = AtomicIsize::new(0);
    unsafe extern "system" fn without(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
        unsafe {
            if m == WM_STYLECHANGING && a.0 as i32 == GWL_STYLE.0 {
                (*(b.0 as *mut STYLESTRUCT)).styleNew &= !(WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0;
            }
            // Windows paints an old frame with a title on windows that have a shape
            // of their own. The last two are its messages for that, without a name.
            if matches!(m, WM_NCPAINT | 0xAE | 0xAF) {
                return LRESULT(0);
            }
            // -1 means the same, without painting the frame.
            let b = if m == WM_NCACTIVATE { LPARAM(-1) } else { b };
            let done = CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(BEFORE.load(SeqCst)), h, m, a, b);
            // A press alone isn't a drag. It has to move.
            if m == WM_MOVING && !DRAGGED.swap(true, SeqCst) {
                let _ = InvalidateRect(Some(h), None, false);
            } else if m == WM_EXITSIZEMOVE && dragged() {
                dropped(h);
            }
            done
        }
    }
    unsafe {
        BEFORE.store(GetWindowLongPtrW(h, GWLP_WNDPROC), SeqCst);
        SetWindowLongPtrW(h, GWLP_WNDPROC, without as *const () as isize);
        // Goes through the function above.
        SetWindowLongPtrW(h, GWL_STYLE, GetWindowLongPtrW(h, GWL_STYLE));
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Only this part of the bar's window is there: left, top, right, bottom.
/// Clicks next to it go to the app behind.
/// The first row always goes: the window library leaves it to Windows, which
/// paints it white.
pub fn cut_bar(h: isize, [l, t, r, b]: [i32; 4]) {
    unsafe {
        // Windows owns the region after this.
        SetWindowRgn(HWND(h as *mut _), Some(CreateRectRgn(l, t.max(1), r, b)), true);
    }
}

/// The bar isn't in its usual place.
pub fn aside() -> bool {
    ASIDE.load(SeqCst)
}

/// Lets the bar go back to its usual place. Says whether it was away.
pub fn come_home() -> bool {
    ASIDE.swap(false, SeqCst)
}

/// Somebody put the bar in a place of its own.
static DRAGGED: AtomicBool = AtomicBool::new(false);

pub fn dragged() -> bool {
    DRAGGED.load(SeqCst)
}

/// Close enough to the top middle to snap back into the notch.
fn near_home(bar: (i32, i32, i32, i32), area: (i32, i32, i32, i32)) -> bool {
    let off = (bar.0 + bar.2 - area.0 - area.2).abs() / 2;
    bar.1 - area.1 <= (bar.2 - bar.0) / 9 && off <= (area.2 - area.0) / 4
}

/// The bar was let go. Near the top it slides back into the notch.
fn dropped(h: HWND) {
    let Some((r, a)) = place(h) else { return };
    if near_home(r, a) {
        slide(h, (r.0, r.1), ((a.0 + a.2 - r.2 + r.0) / 2, a.1 - 1));
        ASIDE.store(false, SeqCst);
        DRAGGED.store(false, SeqCst);
        let _ = unsafe { InvalidateRect(Some(h), None, false) };
    }
}

/// The window and the usable part of its screen, as (left, top, right, bottom).
fn place(h: HWND) -> Option<((i32, i32, i32, i32), (i32, i32, i32, i32))> {
    let (mut r, mut info) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
    unsafe {
        GetWindowRect(h, &mut r).ok()?;
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info).ok().ok()?;
    }
    let a = info.rcWork;
    Some(((r.left, r.top, r.right, r.bottom), (a.left, a.top, a.right, a.bottom)))
}

fn slide(h: HWND, from: (i32, i32), to: (i32, i32)) {
    // A long way takes a little longer.
    let far = (to.0 - from.0).abs().max((to.1 - from.1).abs());
    let steps = if animations_on() { (far / 60).clamp(9, 16) } else { 1 };
    for i in 1..=steps {
        let part = 1.0 - (1.0 - i as f32 / steps as f32).powi(3);
        let at = |a: i32, b: i32| a + ((b - a) as f32 * part).round() as i32;
        let _ = unsafe { SetWindowPos(h, None, at(from.0, to.0), at(from.1, to.1), 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER) };
        if i < steps {
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }
}

/// The bar moved aside for a click. It goes home when the task is over.
static ASIDE: AtomicBool = AtomicBool::new(false);

/// Where it was before, for a bar that somebody put in a place of their own.
static CAME_FROM: std::sync::Mutex<(i32, i32)> = std::sync::Mutex::new((0, 0));

/// How far below the top of its window the middle of the blob is, as a part of
/// the window's width. Sideways it's in the middle.
pub const BLOB_AT: f32 = 37.0 / 468.0;

/// Where the bar's window goes so that the blob sits in a corner at the bottom,
/// and not on the spot. Most of the window is empty and can leave the screen.
/// Everything is (left, top, right, bottom).
fn corner(bar: (i32, i32, i32, i32), area: (i32, i32, i32, i32), spot: (i32, i32)) -> (i32, i32) {
    let (wide, high) = (bar.2 - bar.0, bar.3 - bar.1);
    let (edge, down) = (wide / 9, (wide as f32 * BLOB_AT) as i32);
    let top = area.3 - edge - down;
    let at = [area.2 - edge - wide / 2, area.0 + edge - wide / 2].map(|left| (left, top));
    let covers = |(l, t): (i32, i32)| spot.0 >= l - edge && spot.0 < l + wide + edge && spot.1 >= t - edge && spot.1 < t + high + edge;
    if covers(at[0]) { at[1] } else { at[0] }
}

/// Moves the bar off a spot that's about to be clicked. It turns into a small
/// blob in a corner. Pictures of the screen leave the bar out, so an AI can't
/// know that it's in the way.
pub fn make_way(h: isize, spot: (i32, i32)) {
    let h = HWND(h as *mut _);
    let was = ASIDE.swap(true, SeqCst);
    if let Some((r, a)) = place(h) {
        if !was {
            *CAME_FROM.lock().unwrap_or_else(|e| e.into_inner()) = (r.0, r.1);
        }
        let _ = unsafe { InvalidateRect(Some(h), None, false) };
        slide(h, (r.0, r.1), corner(r, a, spot));
    }
}

/// Back to the place of its own.
pub fn go_back(h: isize) {
    let (x, y) = *CAME_FROM.lock().unwrap_or_else(|e| e.into_inner());
    let _ = unsafe { SetWindowPos(HWND(h as *mut _), None, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER) };
}

/// Whether the bar should be on the screen. It may still be opening or closing.
static WANTED: AtomicBool = AtomicBool::new(true);

pub fn wanted() -> bool {
    WANTED.load(SeqCst)
}

/// Takes the bar off the screen, unless somebody opened it again meanwhile.
pub fn hide_bar(h: isize) {
    let bar = HWND(h as *mut _);
    if !wanted() {
        ASIDE.store(false, SeqCst);
        let _ = unsafe { ShowWindow(bar, SW_HIDE) };
        if wanted() {
            show_bar(h, true);
        }
    }
}

/// The bar comes by itself, and the keyboard stays where it is. The first time a window
/// shows, Windows can put it in front all the same, a moment later.
pub fn show_by_itself(h: isize) {
    show_bar_quietly(h);
    for _ in 0..20 {
        give_back(h);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A start out of sight. The window library shows every window after its first picture,
/// so it's hidden right after that, and then `next` runs. Nothing here waits for a second
/// picture: Windows may never ask for one while the window is off the screen.
pub fn start_hidden(h: isize, next: impl FnOnce() + Send + 'static) {
    WANTED.store(false, SeqCst);
    std::thread::spawn(move || {
        let seen = || unsafe { IsWindowVisible(HWND(h as *mut _)) }.as_bool();
        let tick = std::time::Duration::from_millis(15);
        // Somebody can call it meanwhile, and then it stays.
        for _ in 0..400 {
            if wanted() || seen() {
                break;
            }
            std::thread::sleep(tick);
        }
        hide_bar(h);
        next();
        for _ in 0..100 {
            std::thread::sleep(tick);
            if wanted() {
                return;
            }
            if seen() {
                hide_bar(h);
            }
        }
    });
}

/// Shows the bar directly, because a hidden window can't redraw itself. To hide
/// it, this only starts the closing. The bar calls [`hide_bar`] when it's shut.
pub fn show_bar(h: isize, on: bool) {
    WANTED.store(on, SeqCst);
    if !on && !animations_on() {
        return hide_bar(h);
    }
    if !on {
        // The next key belongs to the app behind already.
        give_back(h);
    }
    let h = HWND(h as *mut _);
    unsafe {
        if !on {
            let _ = InvalidateRect(Some(h), None, false);
        } else {
            let _ = ShowWindow(h, SW_SHOW);
            // A question needs the keyboard, so Ctrl + Enter can't land in another app.
            for _ in 0..3 {
                let _ = SetForegroundWindow(h);
                if GetForegroundWindow() == h {
                    break;
                }
                crate::desktop::nudge();
            }
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

/// Shows the bar without taking the keyboard from somebody who is typing.
pub fn show_bar_quietly(h: isize) {
    WANTED.store(true, SeqCst);
    let h = HWND(h as *mut _);
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(Some(h), None, false);
    }
}

pub fn bar_in_front(h: isize) -> bool {
    let h = HWND(h as *mut _);
    unsafe { GetForegroundWindow() == h && IsWindowVisible(h).as_bool() }
}

/// 0 follows Windows, 1 is off and 2 is on.
static MOTION: AtomicU32 = AtomicU32::new(0);

/// What somebody chose in Serene. Without a choice it does what Windows does.
pub fn set_motion(on: Option<bool>) {
    MOTION.store(on.map_or(0, |on| 1 + on as u32), SeqCst);
}

/// Windows has a setting for people who don't want things to move. Serene's
/// own setting goes first.
pub fn animations_on() -> bool {
    let chosen = MOTION.load(SeqCst);
    if chosen > 0 {
        return chosen == 2;
    }
    let mut on = BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default()) };
    on.as_bool()
}

/// Sets the window's size in real pixels. The bar fills only its first `used`
/// rows, and those stay on the screen. `home` puts it at the top middle of the
/// screen the mouse is on, like a notch.
pub fn place_bar(h: isize, width: i32, height: i32, used: i32, home: bool) {
    let home = home && !ASIDE.load(SeqCst);
    let h = HWND(h as *mut _);
    unsafe {
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return;
        }
        let (mut x, mut top) = ((r.left + r.right - width) / 2, r.top);
        let mut p = POINT { x: (r.left + r.right) / 2, y: r.top + 1 };
        if home {
            let _ = GetCursorPos(&mut p);
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            let a = info.rcWork;
            if home {
                (x, top) = ((a.left + a.right - width) / 2, a.top);
            }
            x = x.clamp(a.left, (a.right - width).max(a.left));
            top = top.clamp(a.top, (a.bottom - used).max(a.top));
            if home {
                // Its first row is cut off, so the second one touches the edge.
                top -= 1;
            }
        }
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, top, width, height, SWP_NOACTIVATE);
    }
}

#[cfg(test)]
mod aside_tests {
    use super::{corner, near_home, BLOB_AT};

    #[test]
    fn only_a_drop_near_the_top_snaps_back() {
        let area = (0, 0, 1920, 1040);
        let at = |x: i32, y: i32| near_home((x, y, x + 585, y + 93), area);
        assert!(at(667, -1) && at(700, 40) && at(400, 60) && at(667, -30));
        assert!(!at(667, 120) && !at(0, 0) && !at(1335, 0) && !at(667, 900));
    }

    #[test]
    fn the_blob_is_in_a_corner_and_off_the_spot() {
        for (area, wide) in [((0, 0, 1920, 1040), 585), ((-1280, 40, 0, 1000), 468), ((0, 0, 1366, 728), 468)] {
            let high = wide / 5;
            let top = area.1;
            for y in (area.1..area.3).step_by(11) {
                for x in (area.0..area.2).step_by(13) {
                    let (l, t) = corner((area.0 + 300, top, area.0 + 300 + wide, top + high), area, (x, y));
                    let blob = (l + wide / 2, t + (wide as f32 * BLOB_AT) as i32);
                    let room = wide / 10;
                    assert!(blob.0 - room >= area.0 && blob.0 + room <= area.2 && blob.1 + room <= area.3, "{x}, {y}: {blob:?}");
                    assert!(x < l || x >= l + wide || y < t || y >= t + high, "{x}, {y} is covered");
                }
            }
        }
    }
}
