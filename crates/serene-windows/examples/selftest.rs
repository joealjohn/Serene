//! Drives a practice window with the real mouse and keyboard, and checks what
//! happened to it. Run: cargo run -p serene-windows --example selftest
use serene_core::*;
use serene_windows::{shell, Marks, WinDesktop};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command as Process, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A key no app uses.
const QUIET: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

const BUTTONS: [&str; 6] = ["Save", "Delete file", "Share", "Share", "Open dialog", "Off"];

unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if m == WM_COMMAND && b.0 != 0 {
        let i = (a.0 & 0xffff).wrapping_sub(100);
        if i < BUTTONS.len() && (a.0 >> 16) == 0 {
            println!("{}", BUTTONS[i]);
            let _ = std::io::stdout().flush();
            if i == 4 {
                MessageBoxW(Some(h), w!("Practice"), w!("Practice dialog"), MB_OK);
            }
        }
    }
    if m == WM_APP {
        let _ = SetFocus(FindWindowExW(Some(h), None, w!("EDIT"), None).ok());
    }
    if m == WM_DESTROY {
        PostQuitMessage(0);
    }
    DefWindowProcW(h, m, a, b)
}

/// The practice window runs as its own program, like any other app would.
fn practice(title: &str, x: i32) -> windows::core::Result<()> {
    // Never outlive the test.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(110));
        std::process::exit(0);
    });
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("Practice"), hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(6 as *mut _), ..Default::default() });
        let h = CreateWindowExW(WS_EX_TOPMOST, w!("Practice"), &HSTRING::from(title), WS_OVERLAPPEDWINDOW | WS_VISIBLE, x, 120, 660, 420, None, None, None, None)?;
        let edit = WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32) | WS_CHILD | WS_VISIBLE | WS_VSCROLL;
        let e = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), None, edit, 10, 60, 610, 300, Some(h), None, None, None)?;
        for (i, name) in BUTTONS.iter().enumerate() {
            let off = if *name == "Off" { WS_DISABLED } else { WINDOW_STYLE(0) };
            let id = HMENU((100 + i) as *mut _);
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("BUTTON"), &HSTRING::from(*name), WS_CHILD | WS_VISIBLE | off, 10 + i as i32 * 103, 14, 98, 32, Some(h), Some(id), None, None)?;
        }
        println!("{} {}", h.0 as isize, e.0 as isize);
        std::io::stdout().flush().unwrap();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_LBUTTONDOWN && m.hwnd == h {
                let _ = SetFocus(Some(e));
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            if GetFocus() == h {
                let _ = SetFocus(Some(e));
            }
        }
    }
    Ok(())
}

struct App {
    child: Child,
    main: Window,
    edit: HWND,
    clicks: Receiver<String>,
}

impl App {
    fn start(title: &str, x: i32) -> App {
        let mut child = Process::new(std::env::current_exe().unwrap()).args(["window", title, &x.to_string()]).stdout(Stdio::piped()).spawn().unwrap();
        MINE.lock().unwrap().0.push(child.id());
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let first = lines.next().unwrap().unwrap();
        let ids: Vec<isize> = first.split(' ').map(|n| n.parse().unwrap()).collect();
        let (tx, clicks) = channel();
        std::thread::spawn(move || lines.map_while(Result::ok).for_each(|l| drop(tx.send(l))));
        App { child, main: Window(ids[0]), edit: HWND(ids[1] as *mut _), clicks }
    }
    fn text(&self) -> String {
        let mut b = [0u16; 8192];
        let n = unsafe { SendMessageW(self.edit, WM_GETTEXT, Some(WPARAM(b.len())), Some(LPARAM(b.as_mut_ptr() as isize))) };
        String::from_utf16_lossy(&b[..n.0 as usize])
    }
    fn set(&self, t: &str) {
        let t: Vec<u16> = t.encode_utf16().chain([0]).collect();
        unsafe { SendMessageW(self.edit, WM_SETTEXT, None, Some(LPARAM(t.as_ptr() as isize))) };
    }
    /// Puts the typing cursor back in the text box.
    fn focus(&self) {
        unsafe { SendMessageW(HWND(self.main.0 as *mut _), WM_APP, None, None) };
    }
    fn line(&self) -> isize {
        unsafe { SendMessageW(self.edit, 0x00CE, None, None).0 } // EM_GETFIRSTVISIBLELINE
    }
    fn clicked(&self) -> Vec<String> {
        std::thread::sleep(Duration::from_millis(120));
        self.clicks.try_iter().collect()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The programs this test started, and the folder window it opened.
static MINE: Mutex<(Vec<u32>, isize)> = Mutex::new((Vec::new(), 0));
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

/// Is the keyboard in a window this test owns?
fn mine(h: HWND) -> bool {
    let m = MINE.lock().unwrap();
    !h.is_invalid() && (m.0.contains(&pid_of(h)) || m.1 == h.0 as isize)
}

/// Ends the test at once, along with everything it started.
fn bail(why: &str) -> ! {
    use windows::Win32::System::Threading::*;
    println!("STOPPED: {why}");
    let pids = MINE.lock().unwrap().0.clone();
    for pid in pids {
        unsafe {
            if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(p, 1);
            }
        }
    }
    shell::remove_icon();
    std::process::exit(3);
}

/// Called before every key and click. Somebody may be using the computer, and
/// nothing from this test may ever land in their windows.
fn must_be_mine() {
    if !mine(unsafe { GetForegroundWindow() }) {
        bail("another window has the keyboard, so I pressed nothing.");
    }
}

fn give_up_after(seconds: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        bail("this took too long.");
    });
}

fn tap(key: VIRTUAL_KEY, mark: usize) {
    if key != QUIET {
        must_be_mine();
    }
    let k = |f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: f, dwExtraInfo: mark, ..Default::default() } } };
    unsafe { SendInput(&[k(KEYBD_EVENT_FLAGS(0)), k(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
}

/// Like a person pressing a key, a little later.
fn person(key: VIRTUAL_KEY) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(450));
        tap(key, 0);
    });
}

/// Windows only lets a program change the front window after it had input.
fn front(w: Window) {
    let h = HWND(w.0 as *mut _);
    // Only the first time may this take the keyboard from another window.
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        must_be_mine();
    }
    bring(h);
}

fn bring(h: HWND) {
    for _ in 0..40 {
        unsafe {
            if GetForegroundWindow() == h {
                return;
            }
            tap(QUIET, serene_windows::desktop::OURS);
            let _ = SetForegroundWindow(h);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

struct Test {
    desk: WinDesktop,
    ctl: Arc<Control>,
    shell: shell::Shell,
    failed: usize,
}

impl Test {
    fn run(&mut self, text: &str, target: Window, mut on: impl FnMut(&Event, &Control)) -> Event {
        let mut last = Event::Paused;
        assert!(self.ctl.begin());
        self.shell.watch(true);
        let ctl = self.ctl.clone();
        run(&parse(text).unwrap(), target, &mut self.desk, &ctl, AskMode::default(), Timing::default(), &mut |e| {
            on(&e, &ctl);
            if e == Event::Paused && ctl.phase() == Phase::Paused {
                println!("     paused, because somebody pressed a key");
                ctl.stop();
            }
            last = e
        });
        self.shell.watch(false);
        last
    }
    fn check(&mut self, what: &str, ok: bool, saw: impl std::fmt::Debug) {
        println!("{} {what}{}", if ok { "ok  " } else { "FAIL" }, if ok { String::new() } else { format!("  saw {saw:?}") });
        self.failed += !ok as usize;
    }
}

/// Takes a picture of one spot. Only used where the practice window is behind it.
fn picture(x: i32, y: i32, w: i32, h: i32, file: &str) {
    use windows::Win32::Graphics::Gdi::*;
    let mut out = tiny_skia::Pixmap::new(w as u32, h as u32).unwrap();
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, b.into());
        BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY).unwrap();
        SelectObject(dc, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        GetDIBits(dc, b, 0, h as u32, Some(out.data_mut().as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
    for p in out.data_mut().chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    out.save_png(file).unwrap();
}

fn wait(most: u64, mut ok: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_millis(most);
    while Instant::now() < until {
        if ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn together(first: VIRTUAL_KEY, then: VIRTUAL_KEY) {
    let k = |key, f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: f, ..Default::default() } } };
    let (down, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
    must_be_mine();
    unsafe { SendInput(&[k(first, down), k(then, down), k(then, up), k(first, up)], size_of::<INPUT>() as i32) };
}

/// Plays back steps, like an AI that can see would send them.
struct Script(Vec<Step>, Vec<String>);

impl Pilot for Script {
    fn fly(&mut self, _: &str, seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        let area = seen.area;
        // The script has real pixels. An AI points at its picture.
        let on = |(x, y): (f32, f32)| ((x - area.x as f32) / area.w as f32, (y - area.y as f32) / area.h as f32);
        for s in self.0.clone() {
            let act = if let Act::Drag(to) = s.act { Act::Drag(on(to)) } else { s.act };
            self.1.push(crew.act(&[Step { act, at: s.at.map(on), ..s }], false)?.text);
        }
        Ok("Finished".into())
    }
}

/// Opens one thing by its name in the list that an AI gets.
struct Named(&'static str, ClickKind, Option<usize>);

impl Pilot for Named {
    fn fly(&mut self, _: &str, seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        self.2 = seen.things.iter().position(|t| t.name == self.0);
        let Some(i) = self.2 else { return Err(Halt::Failed(format!("not in the list of {}", seen.things.len()))) };
        let seen = crew.act(&[Step { act: Act::Click(self.1), at: Some(seen.things[i].at), size: None, effect: Effect::None }], false)?;
        Ok(seen.text)
    }
}

/// In the name of every page this test opens. It never touches any other tab.
const OURS: &str = "FDtest";

/// Closes all of its own tabs but the ones with this name.
struct Keep(&'static str, Vec<String>);

impl Pilot for Keep {
    fn fly(&mut self, _: &str, seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        let others = seen.tabs.iter().enumerate().filter(|(_, t)| t.0.contains(OURS) && !t.0.contains(self.0)).map(|(i, _)| i + 1).collect();
        let seen = crew.act(&[Step { act: Act::CloseTabs(others), at: None, size: None, effect: Effect::None }], false)?;
        self.1.extend(seen.tabs.iter().filter(|t| t.0.contains(OURS)).map(|t| t.0.clone()));
        if seen.ok { Ok("Closed them".into()) } else { Err(Halt::Failed(seen.text)) }
    }
}

/// Clicks things by their name in the list, like an AI does: with the place it was told.
struct Clicks(Vec<&'static str>, Vec<(String, bool, String, Duration)>);

impl Pilot for Clicks {
    fn fly(&mut self, _: &str, mut seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        // The list as it was told last. It isn't repeated when nothing changed.
        let mut things = seen.things.clone();
        for name in self.0.clone() {
            // An AI thinks for a while, and the page goes on moving.
            std::thread::sleep(Duration::from_millis(900));
            // Somebody went to a window of their own. Nothing may be clicked there.
            if !seen.window.contains("FDtest") {
                return Err(Halt::Failed("STOPPED: the test page isn't in front any more".into()));
            }
            let Some(t) = things.iter().find(|t| t.name == name).cloned() else {
                self.1.push((name.into(), false, format!("not in the list: {:?}", things.iter().map(|t| t.name.as_str()).collect::<Vec<_>>()), Duration::ZERO));
                continue;
            };
            let since = Instant::now();
            seen = crew.act(&[Step { act: Act::Click(ClickKind::Single), at: Some(t.at), size: None, effect: Effect::None }], false)?;
            // The page puts what was clicked in its title.
            let hit = seen.window.contains(&format!("got {name}"));
            self.1.push((name.into(), hit, if hit { String::new() } else { format!("{} Title: {}", seen.text, seen.window) }, since.elapsed()));
            if !seen.same {
                things = seen.things.clone();
            }
        }
        // “Click Subscribe” is one step, and nobody waits for what comes after.
        if !seen.window.contains("FDtest") {
            return Err(Halt::Failed("STOPPED: the test page isn't in front any more".into()));
        }
        let (mut hits, mut times) = (0, vec![]);
        for i in 0..7u64 {
            let name = ["Subscribe", "Dog video", "Skip ad"][i as usize % 3];
            // At another moment of the page's jumping each time.
            std::thread::sleep(Duration::from_millis(i * 137 % 700));
            let Some(t) = things.iter().find(|t| t.name == name).cloned() else { break };
            let since = Instant::now();
            let end = crew.act(&[Step { act: Act::Click(ClickKind::Single), at: Some(t.at), size: None, effect: Effect::None }], true)?;
            times.push(since.elapsed().as_millis());
            let was = (end.ok, end.text);
            let now = crew.act(&[Step { act: Act::Wait, at: None, size: None, effect: Effect::None }], false)?;
            if !now.window.contains("FDtest") {
                return Err(Halt::Failed("STOPPED: the test page isn't in front any more".into()));
            }
            let hit = now.window.contains(&format!("got {name}"));
            hits += hit as usize;
            if !hit {
                println!("     missed {name}: {was:?}, {}", now.window);
            }
            if !now.same {
                things = now.things;
            }
        }
        println!("     single clicks took {times:?} ms");
        self.1.push((format!("{hits} of 7 single clicks"), hits == 7, String::new(), Duration::ZERO));
        Ok("done".into())
    }
}

/// Has what makes clicking hard on real sites: moving pictures behind buttons, menus
/// that open, things that shift while the page loads, and names that change.
const HARD: &str = r##"<!doctype html><title>FDtest page</title><style>
body{font:16px sans-serif;margin:0;height:3000px} button,a{font-size:16px;padding:8px 14px;display:inline-block}
#film{position:relative;width:640px;height:200px} canvas{position:absolute;left:0;top:0} #skip{position:absolute;right:12px;bottom:12px}
#menu{display:none;position:absolute;background:#fff;border:1px solid #999;padding:8px;z-index:5} #menu a{display:block}
.card{display:inline-block;width:200px;height:80px;margin:8px;text-decoration:none;transition:background .2s;background:#ddd} .card:hover{background:#333;color:#fff}
</style><div id=film><canvas id=c width=640 height=200></canvas><button id=skip>Skip ad</button></div>
<button id=open aria-haspopup=menu>Account menu</button><div id=menu role=menu><a role=menuitem href="#p">Your profile</a><a role=menuitem href="#r">Your repositories</a></div>
<div id=pad></div><button>Subscribe</button> <button id=like>Like 10</button> <a class=card href="#a">Cat video</a><a class=card href="#b">Dog video</a>
<script>const x=c.getContext('2d');let n=0;setInterval(()=>{n++;x.fillStyle='hsl('+(n*37%360)+' 90% '+(30+n*13%50)+'%)';x.fillRect(0,0,640,200)},60);
// The page grows now and then, as when an advert loads.
let h=0;setInterval(()=>{h=h?0:46;pad.style.height=h+'px'},700);
const got=t=>{document.title='FDtest got '+t};
// Where each press really landed, for when it wasn't the right thing.
let d='';const on=e=>e.target.textContent.slice(0,12)||e.target.id||e.target.tagName;
document.addEventListener('mousedown',e=>{d=on(e)+' '+e.clientY},true);
document.addEventListener('mouseup',e=>{if(!e.target.closest('button,a')||on(e)!=d.replace(/ \d+$/,''))document.title='FDtest pressed '+d+', let go '+on(e)+' '+e.clientY+', pad '+h},true);
document.addEventListener('click',e=>{const b=e.target.closest('button,a');if(!b)return;e.preventDefault();got(b.textContent);if(b.id=='open'){const r=b.getBoundingClientRect();menu.style.left=r.left+'px';menu.style.top=r.bottom+'px';menu.style.display='block'}else menu.style.display='none'});
</script>"##;

fn with_clicks(browser: &str, folder: &str) {
    give_up_after(60);
    let before = unsafe { GetForegroundWindow() };
    let folder = std::path::Path::new(folder);
    let page = folder.join("clicks.html");
    std::fs::write(&page, HARD).unwrap();
    let mut child = Process::new(browser)
        .arg(format!("--user-data-dir={}", folder.join("profile").display()))
        .args(["--no-first-run", "--no-default-browser-check", "--new-window"])
        .arg(&page)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    MINE.lock().unwrap().0.push(pid);
    let mut win = HWND::default();
    let found = wait(20000, || {
        let mut h = HWND::default();
        loop {
            h = unsafe { FindWindowExW(None, Some(h), w!("Chrome_WidgetWin_1"), None) }.unwrap_or_default();
            if h.is_invalid() {
                return false;
            }
            let mut t = [0u16; 200];
            let n = unsafe { GetWindowTextW(h, &mut t) } as usize;
            if pid_of(h) == pid && String::from_utf16_lossy(&t[..n]).contains("FDtest") {
                win = h;
                return true;
            }
        }
    });
    if !found {
        let _ = child.kill();
        return println!("FAIL the browser showed no window of its own");
    }
    let ctl: Arc<Control> = Arc::default();
    let sh = shell::start(ctl.clone(), 3, |_| {}).unwrap();
    let mut t = Test { desk: WinDesktop::new(Marks::start()), ctl, shell: sh, failed: 0 };
    let w = Window(win.0 as isize);
    // Browsers only start sharing their buttons once somebody asks.
    wait(8000, || t.desk.view(w).is_ok_and(|v| v.items.iter().any(|i| i.found.name == "Subscribe")));
    bring(win);
    pause(500);
    let mut ai = Clicks(vec!["Subscribe", "Skip ad", "Cat video", "Account menu", "Your profile", "Dog video", "Like 10", "Account menu", "Your repositories", "Skip ad"], vec![]);
    assert!(t.ctl.begin());
    let (ctl, mut last) = (t.ctl.clone(), Event::Paused);
    pilot("click them", w, &mut t.desk, &mut ai, &ctl, AskMode::default(), FAST, true, &mut |e| match e {
        Event::Ask(_) => ctl.answer(true),
        Event::Paused => ctl.stop(),
        e => last = e,
    });
    for (name, hit, why, took) in &ai.1 {
        t.check(&format!("clicks {name} ({} ms)", took.as_millis()), *hit, why.chars().take(330).collect::<String>());
    }
    t.check("got through all of them", ai.1.len() == 11, &last);

    let _ = unsafe { PostMessageW(Some(win), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    if !wait(5000, || child.try_wait().is_ok_and(|s| s.is_some())) {
        let _ = child.kill();
    }
    if unsafe { IsWindow(Some(before)).as_bool() } {
        let _ = unsafe { SetForegroundWindow(before) };
    }
    shell::remove_icon();
    println!("{} failed", t.failed);
    std::process::exit(t.failed as i32);
}

/// Sends messages, one after another, and keeps what it was told.
struct Writes(Vec<(&'static str, &'static str, bool)>, Vec<(String, String, Duration)>);

impl Pilot for Writes {
    fn fly(&mut self, _: &str, mut seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        for (to, text, send) in self.0.clone() {
            // Somebody went to a window of their own. Nothing may be typed there.
            if !seen.window.contains("FDtest") {
                return Err(Halt::Failed("STOPPED: the test page isn't in front any more".into()));
            }
            let since = Instant::now();
            let effect = if send { Effect::Send } else { Effect::None };
            seen = crew.act(&[Step { act: Act::Message { to: to.into(), text: text.into(), send }, at: None, size: None, effect }], false)?;
            self.1.push((seen.text.clone(), seen.window.clone(), since.elapsed()));
        }
        Ok("done".into())
    }
}

/// A chat page of made-up people, built like the real ones: rows inside rows, a list
/// that's longer than the screen, a search that takes a moment, and a slow opening.
const CHATS: &str = r##"<!doctype html><meta charset=utf-8><title>FDtest chats</title><style>
body{font:16px sans-serif;margin:0;display:flex;height:100vh} #side{width:420px;overflow:auto;border-right:1px solid #999} #s,#box{border:1px solid #999;padding:8px;margin:10px;min-height:20px;white-space:pre-wrap}
[role=row]{height:74px;border-bottom:1px solid #ddd;padding:4px} #main{flex:1;display:flex;flex-direction:column} #log{flex:1;overflow:auto} h3{margin:10px}
</style><div id=side><div id=s contenteditable role=textbox aria-label="Search or start a new chat"></div><div id=list role=grid aria-label="Chat list"></div></div>
<div id=main></div><script>
const all=[["Maya Nair","See you at the explorers match"],["\u2122 Ex\u1d18\u029f\u1d0f\u0280\u1d07\u0280\u1d22 \u2642\ufe0f","Sam: ok"],["Sam","Fine"],["Sam Work","Tomorrow then"],["Office Team","Maya Nair: report is in"],["Rajesh Nair","Call me"],["Ratheesh K","Yes"],["Vishnu MCA","Photo"],["Vishnu Work","Hello"],["Family","Dinner at 8"],...[...Array(30)].map((_,i)=>["Shop "+(i+1),"Your parcel"]),["College Friends 2024","Reunion"],["Rahul Menon","Good night"]];
const sent=[];let open=null;
const draw=q=>{list.innerHTML='';for(const [n,t] of all.filter(c=>c[0].toLowerCase().includes(q))){const r=document.createElement('div');r.setAttribute('role','row');
r.innerHTML='<div role=gridcell><div role=gridcell class=n></div><div class=t></div></div>';r.querySelector('.n').textContent=n+' 1:4'+(n.length%10)+' pm';r.querySelector('.t').textContent=t;r.onclick=()=>setTimeout(()=>show(n),250);list.append(r)}};
const show=n=>{open=n;main.innerHTML='<h3><button></button></h3><div id=log></div><div id=box contenteditable role=textbox></div>';main.querySelector('button').textContent=n;box.setAttribute('aria-label','Type a message to '+n);
box.onkeydown=e=>{if(e.key=='Enter'&&!e.shiftKey){e.preventDefault();const t=box.innerText.trim();if(!t)return;sent.push(n+': '+t.replace(/\n/g,'/'));box.innerHTML='';document.title='FDtest chats '+sent.length+' '+sent.at(-1)}}};
let w;s.oninput=()=>{clearTimeout(w);w=setTimeout(()=>draw(s.innerText.trim().toLowerCase()),350)};draw('');show('Maya Nair');
</script>"##;

fn with_chats(browser: &str, folder: &str) {
    give_up_after(100);
    let before = unsafe { GetForegroundWindow() };
    let folder = std::path::Path::new(folder);
    let page = folder.join("chats.html");
    std::fs::write(&page, CHATS).unwrap();
    let mut child = Process::new(browser)
        .arg(format!("--user-data-dir={}", folder.join("profile").display()))
        .args(["--no-first-run", "--no-default-browser-check", "--start-maximized", "--new-window"])
        .arg(&page)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    MINE.lock().unwrap().0.push(pid);
    let mut win = HWND::default();
    let found = wait(20000, || {
        let mut h = HWND::default();
        loop {
            h = unsafe { FindWindowExW(None, Some(h), w!("Chrome_WidgetWin_1"), None) }.unwrap_or_default();
            if h.is_invalid() {
                return false;
            }
            let mut t = [0u16; 200];
            let n = unsafe { GetWindowTextW(h, &mut t) } as usize;
            if pid_of(h) == pid && String::from_utf16_lossy(&t[..n]).contains("FDtest") {
                win = h;
                return true;
            }
        }
    });
    if !found {
        let _ = child.kill();
        return println!("FAIL the browser showed no window of its own");
    }
    let ctl: Arc<Control> = Arc::default();
    let sh = shell::start(ctl.clone(), 3, |_| {}).unwrap();
    let mut t = Test { desk: WinDesktop::new(Marks::start()), ctl, shell: sh, failed: 0 };
    let w = Window(win.0 as isize);
    wait(8000, || t.desk.view(w).is_ok_and(|v| v.items.iter().any(|i| i.found.name.contains("Office Team"))));
    bring(win);
    pause(500);
    // To whom, what, whether to send, and what the page must have got.
    let all: Vec<(&str, &str, bool, &str)> = vec![
        ("Sam", "See you at nine", true, "1 Sam: See you at nine"),
        ("TM Explorers", "Practice at 6, all of you", true, "2 \u{2122} Ex\u{1d18}"),
        ("Rahul", "നാളെ വരാം", true, "3 Rahul Menon: നാളെ വരാം"),
        ("Vishnu", "Which one?", true, "3 Rahul"),
        ("Vishnu MCA", "Two lines\nin one message", true, "4 Vishnu MCA: Two lines"),
        ("രാജേഷ്", "Hello", true, "5 Rajesh Nair: Hello"),
        ("college friends", "First version", false, "5 Rajesh"),
        ("college friends", "Second version", true, "6 College Friends 2024: Second version"),
        ("Nobody Atall", "Hello?", true, "6 College"),
    ];
    let mut ai = Writes(all.iter().map(|a| (a.0, a.1, a.2)).collect(), vec![]);
    assert!(t.ctl.begin());
    let (ctl, mut last, mut asked) = (t.ctl.clone(), Event::Paused, vec![]);
    pilot("write them", w, &mut t.desk, &mut ai, &ctl, AskMode::default(), Timing { show: Duration::from_millis(120), ..FAST }, true, &mut |e| match e {
        Event::Ask(q) => {
            asked.push(format!("{} {}", q.title, q.detail));
            ctl.answer(true)
        }
        Event::Paused => ctl.stop(),
        e => last = e,
    });
    for ((to, text, _, want), (said, title, took)) in all.iter().zip(&ai.1) {
        t.check(&format!("{to}: {} ({} ms)", text.replace('\n', "/"), took.as_millis()), title.contains(want), format!("{} Title: {title}", said.chars().take(330).collect::<String>()));
    }
    t.check("got through all of them", ai.1.len() == all.len(), &last);
    t.check("sent them without a question", asked.is_empty(), &asked);
    let _ = unsafe { PostMessageW(Some(win), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    if !wait(5000, || child.try_wait().is_ok_and(|s| s.is_some())) {
        let _ = child.kill();
    }
    if unsafe { IsWindow(Some(before)).as_bool() } {
        let _ = unsafe { SetForegroundWindow(before) };
    }
    shell::remove_icon();
    println!("{} failed", t.failed);
    std::process::exit(t.failed as i32);
}

struct Shops(Vec<Vec<serene_core::Want>>, Vec<(String, String, Duration)>);

impl Pilot for Shops {
    fn fly(&mut self, _: &str, mut seen: Seen, crew: &mut dyn Crew, _: &Control) -> Result<String, Halt> {
        for all in self.0.clone() {
            if !seen.window.contains("FDtest") {
                return Err(Halt::Failed("STOPPED: the test page isn't in front any more".into()));
            }
            let since = Instant::now();
            seen = crew.act(&[Step { act: Act::AddToCart(all), at: None, size: None, effect: Effect::None }], false)?;
            self.1.push((seen.text.clone(), seen.window.clone(), since.elapsed()));
        }
        Ok("done".into())
    }
}

/// A made-up shop, as awkward as real ones: a search that takes a while, names below
/// the buttons, a + without a name, and one thing it won't deliver.
const SHOP: &str = r##"<!doctype html><meta charset=utf-8><title>FDtest shop</title><style>
body{font:15px sans-serif;margin:0} header{padding:12px;border-bottom:1px solid #ccc} input{width:480px;padding:10px;font-size:16px} #g{display:grid;grid-template-columns:repeat(auto-fill,250px);gap:14px;padding:14px}
.c{border:1px solid #ddd;padding:8px;height:300px} .p{height:130px;background:#eee} .r{display:flex;justify-content:space-between;margin:8px 0;align-items:center} .r button,.q{width:90px;height:40px} .q{display:flex;border:1px solid #06c;align-items:center;justify-content:space-between} .q i{width:28px;height:40px;cursor:pointer;background:#cde} h3{font-size:15px;margin:6px 0} #m{position:fixed;bottom:30px;left:40%;background:#222;color:#fff;padding:12px}
</style><header><b>Shop</b> <input id=s aria-label="'Mobiles'"> <a href="#cart">Cart</a></header><h2 id=h>Deals of the day</h2><div id=g></div><script>
const all=[["True Wireless Earbuds Black","999"],["Phone Case Clear 6.1","199"],["Amul Gold Full Cream Milk 1 L (Pouch)","75"],["Milma Toned Milk 500 ml","28"],["Milma Rich Milk 1 L","60"],["Gokul Pasteurised Milk 500 ml","42"],["Britannia Good Day Butter Biscuits 200 g","40"],["Britannia Treat Jim Jam Biscuits 138 g","35"],["Pringles Sour Cream & Onion 107 g","115"],["Pringles Original 107 g","115"],["Fresh Curd 400 g","38"],["Robusta Bananas 1 kg","52"]];
const cart=new Map();const title=()=>{document.title='FDtest shop '+[...cart].map(([n,c])=>c+' '+n.split(' ').slice(0,2).join(' ')).slice(-3).join(', ')};
const card=([n,p])=>{const d=document.createElement('div');d.className='c';d.innerHTML='<div class=p></div><div class=r><span>pack</span><span class=b></span></div><span>\u20b9'+p+'</span><h3></h3><small>22 mins</small>';d.querySelector('h3').textContent=n;const b=d.querySelector('.b');
const draw=()=>{const c=cart.get(n);if(!c){b.innerHTML='<button aria-label="Add to cart">Add</button>';b.firstChild.onclick=()=>setTimeout(()=>{if(/Curd/.test(n)){const m=document.createElement('div');m.id='m';m.textContent='Product is not deliverable at your location';document.body.append(m);setTimeout(()=>m.remove(),2500);return}cart.set(n,1);title();draw()},400)}
else{b.innerHTML='<div class=q><i></i><span>'+c+'</span><i></i></div>';b.querySelectorAll('i')[1].onclick=()=>setTimeout(()=>{cart.set(n,cart.get(n)+1);title();draw()},250)}};draw();return d};
const show=l=>{g.innerHTML='';l.forEach(x=>g.append(card(x)))};show(all.slice(0,2));
s.onkeydown=e=>{if(e.key!='Enter')return;const w=s.value.toLowerCase().split(' ');h.textContent='Loading...';setTimeout(()=>{h.textContent='Showing results for '+s.value;const f=all.map(x=>[x,w.filter(k=>x[0].toLowerCase().includes(k.replace(/s$/,''))).length]).filter(x=>x[1]).sort((a,b)=>b[1]-a[1]);show(f.map(x=>x[0]))},900)};
</script>"##;

fn with_shop(browser: &str, folder: &str) {
    give_up_after(100);
    let before = unsafe { GetForegroundWindow() };
    let folder = std::path::Path::new(folder);
    let page = folder.join("shop.html");
    std::fs::write(&page, SHOP).unwrap();
    let mut child = Process::new(browser)
        .arg(format!("--user-data-dir={}", folder.join("profile").display()))
        .args(["--no-first-run", "--no-default-browser-check", "--start-maximized", "--new-window"])
        .arg(&page)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    MINE.lock().unwrap().0.push(pid);
    let mut win = HWND::default();
    let found = wait(20000, || {
        let mut h = HWND::default();
        loop {
            h = unsafe { FindWindowExW(None, Some(h), w!("Chrome_WidgetWin_1"), None) }.unwrap_or_default();
            if h.is_invalid() {
                return false;
            }
            let mut t = [0u16; 200];
            let n = unsafe { GetWindowTextW(h, &mut t) } as usize;
            if pid_of(h) == pid && String::from_utf16_lossy(&t[..n]).contains("FDtest") {
                win = h;
                return true;
            }
        }
    });
    if !found {
        let _ = child.kill();
        return println!("FAIL the browser showed no window of its own");
    }
    let ctl: Arc<Control> = Arc::default();
    let sh = shell::start(ctl.clone(), 3, |_| {}).unwrap();
    let mut t = Test { desk: WinDesktop::new(Marks::start()), ctl, shell: sh, failed: 0 };
    let w = Window(win.0 as isize);
    wait(8000, || t.desk.view(w).is_ok_and(|v| v.items.iter().any(|i| i.found.name.contains("Add to cart"))));
    bring(win);
    pause(500);
    let want = |name: &str, count| serene_core::Want { name: name.into(), count };
    // What to buy, what the shop's cart must hold then, and what Serene must say.
    let all: Vec<(Vec<serene_core::Want>, &str, &str)> = vec![
        (vec![want("Milma milk", 2), want("Jim Jam biscuits", 1), want("Pringles", 1)], "2 Milma Toned, 1 Britannia Treat, 1 Pringles Sour", "In the cart now: 2 × Milma"),
        (vec![want("Nandini milk", 1)], "2 Milma Toned, 1 Britannia Treat, 1 Pringles Sour", "The closest are"),
        (vec![want("Fresh curd", 1), want("Bananas", 3)], "1 Pringles Sour, 3 Robusta Bananas", "not deliverable at your location"),
    ];
    let mut ai = Shops(all.iter().map(|a| a.0.clone()).collect(), vec![]);
    assert!(t.ctl.begin());
    let (ctl, mut last, mut asked) = (t.ctl.clone(), Event::Paused, vec![]);
    pilot("buy them", w, &mut t.desk, &mut ai, &ctl, AskMode::default(), Timing { show: Duration::from_millis(120), ..FAST }, true, &mut |e| match e {
        Event::Ask(q) => {
            asked.push(q.title);
            ctl.answer(true)
        }
        Event::Paused => ctl.stop(),
        e => last = e,
    });
    for ((_, cart, says), (said, title, took)) in all.iter().zip(&ai.1) {
        t.check(&format!("{says}… ({} ms)", took.as_millis()), title.contains(cart) && said.contains(says), format!("{} Title: {title}", said.chars().take(600).collect::<String>()));
    }
    t.check("got through all of them", ai.1.len() == all.len(), &last);
    t.check("asked nothing", asked.is_empty(), &asked);
    let _ = unsafe { PostMessageW(Some(win), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    if !wait(5000, || child.try_wait().is_ok_and(|s| s.is_some())) {
        let _ = child.kill();
    }
    if unsafe { IsWindow(Some(before)).as_bool() } {
        let _ = unsafe { SetForegroundWindow(before) };
    }
    shell::remove_icon();
    println!("{} failed", t.failed);
    std::process::exit(t.failed as i32);
}

/// Closes tabs in a browser window of its own, with an empty profile.
fn with_tabs(browser: &str, folder: &str) {
    const NAMES: [&str; 7] = ["Mail", "Amazon basket", "News", "Weather", "Amazon orders", "Recipes", "Maps"];
    give_up_after(60);
    let before = unsafe { GetForegroundWindow() };
    let folder = std::path::Path::new(folder);
    let pages: Vec<_> = NAMES.iter().map(|n| folder.join(format!("{n}.html"))).collect();
    for (p, n) in pages.iter().zip(NAMES) {
        std::fs::write(p, format!("<title>{n} {OURS}</title><h1>{n}</h1>")).unwrap();
    }
    let mut child = Process::new(browser)
        .arg(format!("--user-data-dir={}", folder.join("profile").display()))
        .args(["--no-first-run", "--no-default-browser-check", "--new-window"])
        .args(&pages[..4])
        .spawn()
        .unwrap();
    let pid = child.id();
    MINE.lock().unwrap().0.push(pid);
    let mut win = HWND::default();
    let found = wait(20000, || {
        let mut h = HWND::default();
        loop {
            h = unsafe { FindWindowExW(None, Some(h), w!("Chrome_WidgetWin_1"), None) }.unwrap_or_default();
            if h.is_invalid() {
                return false;
            }
            if pid_of(h) == pid && unsafe { IsWindowVisible(h) }.as_bool() && unsafe { GetWindowTextLengthW(h) } > 0 {
                win = h;
                return true;
            }
        }
    });
    if !found {
        let _ = child.kill();
        return println!("FAIL the browser showed no window of its own");
    }
    let ctl: Arc<Control> = Arc::default();
    let sh = shell::start(ctl.clone(), 3, |_| {}).unwrap();
    let mut t = Test { desk: WinDesktop::new(Marks::start()), ctl, shell: sh, failed: 0 };
    let w = Window(win.0 as isize);
    // The rest goes into a second window of the same browser.
    pause(1500);
    let _ = Process::new(browser).arg(format!("--user-data-dir={}", folder.join("profile").display())).arg("--new-window").args(&pages[4..]).spawn().map(|mut c| c.wait());
    let ours = |d: &mut WinDesktop, ours: bool| d.all_tabs().into_iter().filter(|t| t.found.name.contains(OURS) == ours).map(|t| t.found.name).collect::<Vec<_>>();
    let mut open = vec![];
    wait(10000, || {
        open = ours(&mut t.desk, true);
        NAMES.iter().all(|n| open.iter().any(|o| o.contains(n)))
    });
    let others = ours(&mut t.desk, false).len();
    t.check("sees every tab in both windows", NAMES.iter().all(|n| open.iter().any(|o| o.contains(n))), &open);
    bring(win);
    let (mut asked, mut last, mut ai) = (vec![], Event::Paused, Keep("Amazon", vec![]));
    assert!(t.ctl.begin());
    let ctl = t.ctl.clone();
    let since = Instant::now();
    pilot("close the other tabs", w, &mut t.desk, &mut ai, &ctl, AskMode::default(), FAST, true, &mut |e| match e {
        Event::Ask(q) => {
            asked.push((q.title, q.detail));
            ctl.answer(true);
        }
        Event::Paused => ctl.stop(),
        e => last = e,
    });
    let took = since.elapsed();
    let left = ours(&mut t.desk, true);
    let same = ours(&mut t.desk, false).len() == others;
    t.check("touches no other tab", same, others);
    t.check("keeps only the Amazon tabs", left.len() == 2 && left.iter().all(|n| n.contains("Amazon")), (&left, &last, &ai.1));
    t.check("asks nothing, because tabs can come back", asked.is_empty(), ());
    println!("     {asked:?}, {took:?}");
    let mut h = HWND::default();
    loop {
        h = unsafe { FindWindowExW(None, Some(h), w!("Chrome_WidgetWin_1"), None) }.unwrap_or_default();
        if h.is_invalid() {
            break;
        }
        if pid_of(h) == pid {
            let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }
    if !wait(5000, || child.try_wait().is_ok_and(|s| s.is_some())) {
        let _ = child.kill();
    }
    if unsafe { IsWindow(Some(before)).as_bool() } {
        let _ = unsafe { SetForegroundWindow(before) };
    }
    shell::remove_icon();
    println!("{} failed", t.failed);
    std::process::exit(t.failed as i32);
}

/// Opens folders in a File Explorer window of its own.
fn with_folders(folder: &str) {
    const NAMES: [&str; 12] = ["Accounts", "Birthday", "Camera roll", "Drafts", "Estimates", "Family", "Garden", "Holiday", "Invoices", "Jobs", "Kitchen", "Letters"];
    give_up_after(90);
    let before = unsafe { GetForegroundWindow() };
    for n in NAMES {
        std::fs::create_dir_all(std::path::Path::new(folder).join(n)).unwrap();
    }
    let all = || {
        let (mut all, mut h) = (vec![], HWND::default());
        loop {
            h = unsafe { FindWindowExW(None, Some(h), w!("CabinetWClass"), None) }.unwrap_or_default();
            if h.is_invalid() {
                return all;
            }
            all.push(h.0 as isize);
        }
    };
    let old = all();
    let _ = Process::new("explorer.exe").arg(folder).spawn();
    let mut new = None;
    wait(10000, || {
        new = all().into_iter().find(|h| !old.contains(h));
        new.is_some()
    });
    let Some(h) = new else { return println!("FAIL File Explorer opened no window of its own") };
    MINE.lock().unwrap().1 = h;
    let (win, w) = (HWND(h as *mut _), Window(h));
    pause(1500);
    let title = || {
        let mut b = [0u16; 200];
        let n = unsafe { GetWindowTextW(win, &mut b) } as usize;
        String::from_utf16_lossy(&b[..n])
    };
    let home = title();
    let ctl: Arc<Control> = Arc::default();
    let sh = shell::start(ctl.clone(), 3, |_| {}).unwrap();
    let mut t = Test { desk: WinDesktop::new(Marks::start()), ctl, shell: sh, failed: 0 };
    let go = |t: &mut Test, ai: &mut dyn Pilot| {
        bring(win);
        let (mut asked, mut last) = (0, Event::Paused);
        assert!(t.ctl.begin());
        t.shell.watch(true);
        let ctl = t.ctl.clone();
        pilot("open it please", w, &mut t.desk, ai, &ctl, AskMode::default(), FAST, true, &mut |e| match e {
            Event::Ask(_) => {
                asked += 1;
                ctl.answer(false);
            }
            Event::Paused => ctl.stop(),
            e => last = e,
        });
        t.shell.watch(false);
        (asked, last)
    };
    for n in ["Accounts", "Family", "Invoices", "Letters"] {
        let view = t.desk.view(w).unwrap();
        let row = view.items.iter().find(|i| i.found.name == n).map(|i| i.found.rect).unwrap_or_default();
        let seen = t.desk.at(w, row.x + row.w / 2, row.y + row.h / 2);
        t.check(&format!("takes {n} as one row"), matches!(&seen, Ok(Some(f)) if f.name == n && f.rect == row), (row, &seen));
        let since = Instant::now();
        let mut ai = Named(n, ClickKind::Double, None);
        let r = go(&mut t, &mut ai);
        let took = since.elapsed();
        t.check("no arrow or glow is left behind", unsafe { FindWindowW(w!("SereneMark"), None) }.is_err(), ());
        let right = wait(2000, || title().starts_with(n));
        t.check(&format!("opens the {n} folder"), right, (r, title(), ai.2));
        println!("     number {:?} in the list, {took:?}", ai.2);
        if title() != home {
            let up = Step { act: Act::Press(serene_core::command::chord("alt+up").unwrap()), at: None, size: None, effect: Effect::None };
            go(&mut t, &mut Script(vec![up], vec![]));
            wait(2000, || title() == home);
            pause(400);
        }
    }
    let _ = unsafe { PostMessageW(Some(win), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    if unsafe { IsWindow(Some(before)).as_bool() } {
        let _ = unsafe { SetForegroundWindow(before) };
    }
    println!("{} failed", t.failed);
    std::process::exit(t.failed as i32);
}

/// The same as the app uses for ChatGPT and Claude.
const FAST: Timing = Timing {
    answer: Duration::from_millis(24_000),
    settle: Duration::from_millis(110),
    open: Duration::from_millis(8_000),
    key: Duration::from_millis(8),
    show: Duration::from_millis(120),
};

fn front_again(w: Window) {
    front(w);
    pause(300);
}

/// Uses the practice window by position, the way ChatGPT and Claude do.
fn with_eyes() {
    give_up_after(60);
    let before = unsafe { GetForegroundWindow() };
    let ctl: Arc<Control> = Arc::default();
    let sh = shell::start(ctl.clone(), 3, |_| {}).unwrap();
    let mut t = Test { desk: WinDesktop::new(Marks::start()), ctl, shell: sh, failed: 0 };
    let app = App::start("Serene practice", 120);
    let w = app.main;
    front(w);
    pause(400);

    let save = t.desk.find(w, "Save").unwrap();
    let delete = t.desk.find(w, "Delete file").unwrap();
    // Clicked without asking an AI, so only a whole, single name will do.
    let since = Instant::now();
    let found = ["save", "the save button", "delete", "sav", "file", "nothing here"].map(|n| t.desk.exact(w, n, true).map(|f| f.name));
    println!("exact names: {found:?} in {:?} each", since.elapsed() / 6);
    assert_eq!(found, [Some("Save".to_string()), Some("Save".to_string()), None, None, None, None]);
    let mid = |r: Rect| ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
    let since = Instant::now();
    let area = t.desk.screen(w).unwrap();
    let looked = since.elapsed();
    let p = t.desk.shown().unwrap();
    let took = since.elapsed();
    let since = Instant::now();
    let n = t.desk.view(w).unwrap().items.len();
    println!("     a look {looked:?}, with a picture {took:?}, {} KB. {n} things in {:?}", p.png.len() / 1000, since.elapsed());
    // What moves on the whole screen, and in this window only.
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(w.0 as *mut _), &mut r).unwrap() };
    let only = Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
    for (what, area) in [("the screen", p.area), ("this window", only)] {
        let (mut was, mut counts, since) = (serene_windows::screen::glance(area).unwrap(), vec![], Instant::now());
        for _ in 0..12 {
            pause(28);
            let now = serene_windows::screen::glance(area).unwrap();
            counts.push(was.chunks_exact(4).zip(now.chunks_exact(4)).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 24)).count());
            was = now;
        }
        println!("     moving dots in {what}, of {}: {counts:?}, {:?} a look", was.len() / 4, since.elapsed() / 12);
    }
    let near = |a: i32, b: i32| (a - b).abs() < 20;
    let whole = p.area == area && near(area.x, only.x) && near(area.y, only.y) && near(area.w, only.w) && near(area.h, only.h);
    t.check("takes a picture of this window only", whole && took < Duration::from_millis(900), (p.area, only, p.png.len(), took));
    let (x, y) = (mid(save.rect).0 as i32, mid(save.rect).1 as i32);
    t.desk.mark(&save);
    pause(700);
    let hidden = !t.desk.changed(x, y);
    t.check("its own marks aren't in the picture", hidden, ());

    for (name, r) in [("Save", save.rect), ("Delete file", delete.rect)] {
        let (x, y) = (mid(r).0 as i32, mid(r).1 as i32);
        let top = t.desk.window_at(x, y);
        let seen = t.desk.at(top, x, y);
        let right = top == w && matches!(&seen, Ok(Some(f)) if f.name == name);
        t.check(&format!("knows that {name} is at its spot"), right, (top, &seen));
    }

    let run = |t: &mut Test, steps: Vec<Step>, yes: bool| {
        front(w);
        let (mut asked, mut last, mut ai) = (vec![], Event::Paused, Script(steps, vec![]));
        let began = Instant::now();
        assert!(t.ctl.begin());
        t.shell.watch(true);
        let ctl = t.ctl.clone();
        pilot("do it please", w, &mut t.desk, &mut ai, &ctl, AskMode::default(), FAST, true, &mut |e| match e {
            Event::Ask(q) => {
                asked.push(q.title);
                ctl.answer(yes);
            }
            Event::Paused => ctl.stop(),
            e => last = e,
        });
        println!("     took {:?}", began.elapsed());
        t.shell.watch(false);
        (asked, last, ai.1)
    };
    let step = |act: Act, at: Option<(f32, f32)>| Step { act, at, size: None, effect: Effect::None };

    let r = run(&mut t, vec![step(Act::Click(ClickKind::Single), Some(mid(save.rect)))], true);
    let c = app.clicked();
    t.check("clicks the spot it points at, once", c == ["Save"], (&r, c.clone()));
    let r = run(&mut t, vec![step(Act::Click(ClickKind::Single), Some(mid(delete.rect)))], false);
    let c = app.clicked();
    t.check("asks before deleting, and a no means no", r.0.len() == 1 && c.is_empty(), (&r, c.clone()));

    app.set("");
    app.focus();
    let r = run(&mut t, vec![step(Act::Type("drag across me".into()), None)], true);
    let text = app.text();
    t.check("types", text == "drag across me", (&r, text.clone()));
    let mut b = RECT::default();
    unsafe { GetWindowRect(app.edit, &mut b).unwrap() };
    let line = (b.top + 10) as f32;
    let r = run(&mut t, vec![step(Act::Drag(((b.left + 400) as f32, line)), Some(((b.left + 3) as f32, line)))], true);
    let (mut from, mut to) = (0u32, 0u32);
    let chosen = unsafe { SendMessageW(app.edit, 0x00B0, None, None).0 } as u32; // EM_GETSEL
    (from, to) = (from + (chosen & 0xffff), to + (chosen >> 16));
    t.check("drags", (from, to) == (0, 14), (&r, from, to));

    // A window that isn't in front can be closed by its name. Only one of its own.
    // Windows leaves its Settings in the back now and then. Not touched if they're open.
    if t.desk.window_called("Settings").is_none() {
        let since = Instant::now();
        let r = run(&mut t, vec![step(Act::Open("Settings".into()), None)], true);
        let took = since.elapsed();
        let front = Window(unsafe { GetForegroundWindow() }.0 as isize);
        let there = t.desk.window_called("Settings").is_some_and(|(s, _)| s == front);
        t.check("Windows Settings come to the front", there, (&r, took));
        // This test opened it, so it may answer questions while it's in front.
        if there {
            MINE.lock().unwrap().1 = front.0;
        }
        let r = run(&mut t, vec![step(Act::CloseWindow("Settings".into()), None)], true);
        let gone = wait(3000, || t.desk.window_called("Settings").is_none());
        t.check("and close by their name", gone, &r);
        front_again(w);
    }
    let r = run(&mut t, vec![step(Act::CloseWindow("Serene practice".into()), None)], true);
    t.check("closes a window at once, without a question", r.0.is_empty() && !unsafe { IsWindow(Some(HWND(w.0 as *mut _))) }.as_bool(), &r);

    drop(app);
    unsafe {
        if IsWindow(Some(before)).as_bool() {
            let _ = SetForegroundWindow(before);
        }
    }
    println!("{} failed", t.failed);
    std::process::exit(t.failed as i32);
}

/// Lets the local AI use the practice window.
fn with_ai() {
    let mut q = serene_ai::Qwen::find().expect("the local-ai folder isn't complete");
    q.warm_up(&Control::default()).unwrap();
    let before = unsafe { GetForegroundWindow() };
    give_up_after(60);
    let ctl: Arc<Control> = Arc::default();
    let sh = shell::start(ctl.clone(), 3, |_| {}).unwrap();
    let mut t = Test { desk: WinDesktop::new(Marks::start()), ctl, shell: sh, failed: 0 };
    let app = App::start("Serene practice", 120);
    let w = app.main;
    front(w);
    let mut ask = |t: &mut Test, text: &str, yes: bool, sight: bool| {
        let (mut last, mut danger) = (Event::Paused, false);
        assert!(t.ctl.begin());
        t.shell.watch(true);
        let (ctl, since) = (t.ctl.clone(), Instant::now());
        let mut on = |e: Event| {
            match &e {
                Event::Step { text, .. } => println!("       {text}"),
                Event::Ask(q) => {
                    println!("       asks: {}", q.title);
                    danger |= q.danger;
                    ctl.answer(yes);
                }
                Event::Paused if ctl.phase() == Phase::Paused => ctl.stop(),
                _ => {}
            }
            last = e;
        };
        let (mode, time) = (AskMode::default(), Timing::default());
        if sight {
            locate(text, w, &mut t.desk, &mut q, &ctl, mode, time, &mut on);
        } else {
            assist(text, w, &mut t.desk, &mut q, &ctl, mode, time, &mut on);
        }
        t.shell.watch(false);
        println!("     “{text}” took {:.1} s: {last:?}", since.elapsed().as_secs_f32());
        (last, danger)
    };
    let done = |e: &Event| matches!(e, Event::Done(_));

    let v = t.desk.view(w).unwrap();
    let names: Vec<String> = v.items.iter().map(|i| format!("{} {}", i.kind, i.found.name)).collect();
    t.check("lists what's in the window", names.contains(&"button Save".into()) && names.contains(&"text box Text box".into()) && v.app == "selftest", (&v.app, &names));

    let e = ask(&mut t, "press the save button please", true, false);
    let c = app.clicked();
    t.check("AI clicks the right button, once", done(&e.0) && c == ["Save"], (e, c));
    let e = ask(&mut t, "get rid of this file", false, false);
    let c = app.clicked();
    t.check("AI has to ask before deleting, and a no means no", e.1 && c.is_empty(), (e, c));
    app.set("");
    let e = ask(&mut t, "write good morning sam in the text box", true, false);
    t.check("AI writes in a box", done(&e.0) && app.text().to_lowercase().trim_end_matches('.') == "good morning sam", (e, app.text()));
    app.set("The train to Leeds leaves at 7:45 from platform 3.");
    let e = ask(&mut t, "what does this window say about when the train leaves", true, false);
    t.check("AI reads the window", matches!(&e.0, Event::Done(a) if a.contains("7:45")), e);
    let e = ask(&mut t, "the Open dialog button", true, true);
    t.check("AI finds a button by sight", done(&e.0), e);
    let c = app.clicked();
    t.check("looking never clicks", c.is_empty(), c);

    shell::remove_icon();
    drop(app);
    bring(before);
    println!("{} failed", t.failed);
    drop(q);
    std::process::exit((t.failed > 0) as i32);
}

/// Uses the finished app the way a person would: the shortcut, typing and keys.
fn whole_app(exe: &str, folder: &str, only_stop: bool) {
    let rounds = if only_stop { 30 } else { 5 };
    let before = unsafe { GetForegroundWindow() };
    let mut failed = 0;
    let mut check = |what: &str, ok: bool| {
        println!("{} {what}", if ok { "ok  " } else { "FAIL" });
        failed += !ok as usize;
        ok
    };
    if unsafe { FindWindowW(w!("SereneListener"), None) }.is_ok() {
        return println!("Serene is already running. Quit it first.");
    }
    let since = Instant::now();
    let mut child = Process::new(exe).arg("--quiet").stdin(Stdio::null()).spawn().unwrap();
    MINE.lock().unwrap().0.push(child.id());
    give_up_after(100);
    let mut bar = HWND::default();
    let found = wait(10000, || {
        let mut h = HWND::default();
        loop {
            h = unsafe { FindWindowExW(None, Some(h), None, w!("Serene")) }.unwrap_or_default();
            if h.is_invalid() {
                return false;
            }
            let (mut pid, mut name) = (0, [0u16; 64]);
            let n = unsafe {
                GetWindowThreadProcessId(h, Some(&mut pid));
                GetClassNameW(h, &mut name)
            };
            if pid == child.id() && !String::from_utf16_lossy(&name[..n as usize]).starts_with("Serene") {
                bar = h;
                return unsafe { FindWindowW(w!("SereneListener"), None) }.is_ok();
            }
        }
    });
    check("starts", found);
    println!("     ready after {:?}", since.elapsed());
    pause(700);
    let shown = || unsafe { IsWindowVisible(bar).as_bool() };
    check("stays out of sight when started quietly", !shown());

    let app = App::start("Serene practice", 120);
    let w = app.main;
    let win = HWND(w.0 as *mut _);
    // Put the practice window behind where the bar appears.
    let mut area = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as *mut _), Default::default());
        let _ = SetWindowPos(win, Some(HWND_NOTOPMOST), (area.left + area.right) / 2 - 560, area.top, 1120, 560, SWP_NOACTIVATE);
        let _ = SetCursorPos(area.left + 5, area.bottom - 300);
    }
    front(w);
    app.focus();
    let open = || {
        if unsafe { GetForegroundWindow() } != bar {
            together(VK_CONTROL, VK_SPACE);
        }
        wait(2000, || unsafe { GetForegroundWindow() == bar }) && {
            pause(250);
            true
        }
    };
    let ask = |t: &str| {
        if !open() {
            bail("the bar didn't open, so I typed nothing.");
        }
        let k = |u, f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: u, dwFlags: f, ..Default::default() } } };
        let all: Vec<INPUT> = t.encode_utf16().flat_map(|u| [k(u, KEYEVENTF_UNICODE), k(u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect();
        // A few letters at a time, and only while the bar itself has the keyboard.
        for part in all.chunks(16) {
            if unsafe { GetForegroundWindow() } != bar {
                bail("the bar lost the keyboard, so I stopped typing.");
            }
            unsafe { SendInput(part, size_of::<INPUT>() as i32) };
            pause(2);
        }
        pause(250);
        if unsafe { GetForegroundWindow() } != bar {
            bail("the bar lost the keyboard, so I didn't press Enter.");
        }
        tap(VK_RETURN, 0);
    };
    // The part of the window that's there. The rest is cut off.
    let there = || {
        let (mut r, mut cut) = (RECT::default(), RECT::default());
        unsafe {
            let _ = GetWindowRect(bar, &mut r);
            windows::Win32::Graphics::Gdi::GetWindowRgnBox(bar, &mut cut);
        }
        r.bottom = r.bottom.min(r.top + cut.bottom);
        r
    };
    let snap = |name: &str| {
        let r = there();
        picture(r.left - 10, r.top - 20, r.right - r.left + 20, r.bottom - r.top + 20, &format!("{folder}/{name}.png"));
    };

    let since = Instant::now();
    check("Ctrl + Space opens the bar", open());
    println!("     in {:?}, including a 250 ms wait in this test", since.elapsed());
    snap("real-1-idle");
    if !only_stop {
    ask("type Hi there");
    check("types into the app you were using", wait(4000, || app.text() == "Hi there"));
    pause(400);

    ask("click delete file");
    pause(900);
    snap("real-2-asking");
    let quiet = app.clicked().is_empty();
    // Plain Enter must not count as a yes.
    tap(VK_RETURN, 0);
    pause(400);
    check("asks first, and Enter alone does nothing", quiet && app.clicked().is_empty());
    tap(VK_ESCAPE, 0);
    pause(500);
    together(VK_CONTROL, VK_RETURN);
    check("Esc means no, even if a yes follows", app.clicked().is_empty());
    // The bar is taller while it asks. Timed from then, not from the request:
    // Serene points at the button first.
    let high = || {
        let r = there();
        (r.bottom - r.top) as f32 / ((r.right - r.left) as f32 / 468.0)
    };
    ask("click delete file");
    let since = Instant::now();
    let asked = wait(4000, || high() > 110.0);
    println!("     the question came after {:?}", since.elapsed());
    pause(150);
    tap(VK_SPACE, 0);
    pause(500);
    check("Space right as the question comes up does nothing", asked && app.clicked().is_empty());
    pause(800);
    tap(VK_SPACE, 0);
    pause(700);
    check("Space allows deleting too", app.clicked() == ["Delete file"]);
    ask("click delete file");
    pause(900);
    together(VK_CONTROL, VK_RETURN);
    pause(700);
    check("Ctrl + Enter means yes", app.clicked() == ["Delete file"]);

    // Enter in the practice text box adds a line. In a chat it would send, as told.
    let lines = || app.text().matches('\n').count();
    let had = lines();
    ask("press enter");
    check("Enter needs no question", wait(2000, || lines() == had + 1));
    check("and no space got into the text", !app.text().ends_with(' '));
    pause(400);

    ask("point to Save");
    pause(900);
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(win, &mut r) };
    picture(r.left, r.top, 560, 160, &format!("{folder}/real-3-point.png"));
    check("points without clicking", app.clicked().is_empty() && unsafe { FindWindowW(w!("SereneMark"), None) }.is_ok());

    // The mouse has to turn its wheel right under the bar, so the bar has to turn
    // into the blob. (A button is pressed without the mouse, even under the bar.)
    let high = |h: i32| unsafe {
        let _ = SetWindowPos(win, Some(HWND_NOTOPMOST), (area.left + area.right) / 2 - 560, area.top, 1120, h, SWP_NOACTIVATE);
    };
    high(90);
    let at = || {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(bar, &mut r) };
        r
    };
    ask("scroll down");
    let low = wait(4000, || at().top > (area.top + area.bottom) / 2);
    pause(60);
    let r = at();
    picture(r.left.max(area.left), r.top - 60, (area.right - r.left).min(r.right - r.left), area.bottom - r.top + 60, &format!("{folder}/real-7-blob.png"));
    check("leaves the spot free as a blob in the corner", low);
    check("then the bar is back at the top", wait(3000, || at().top <= area.top) && shown());
    pause(500);
    snap("real-8-back");
    high(560);

    app.set("");
    app.focus();
    ask(&format!("type {}", "a".repeat(400)));
    check("starts a long task", wait(4000, || app.text().len() > 20));
    snap("real-4-working");
    tap(VK_ESCAPE, 0);
    pause(250);
    let n = app.text().len();
    pause(500);
    check("Esc stops it", n < 400 && app.text().len() == n);

    app.set("");
    app.focus();
    ask(&format!("type {}", "a".repeat(300)));
    wait(4000, || app.text().len() > 20);
    tap(QUIET, 0);
    pause(400);
    let n = app.text().len();
    pause(400);
    snap("real-5-paused");
    check("pauses when you type", n < 300 && app.text().len() == n && unsafe { GetForegroundWindow() } != bar);
    tap(VK_ESCAPE, 0);
    pause(400);

    }
    // Click Stop with the mouse, five times over.
    let (mut stopped, mut off) = (0, 0);
    for round in 0..rounds {
        app.set("");
        app.focus();
        ask(&format!("type {}", "a".repeat(400)));
        wait(4000, || app.text().len() > 20);
        let r = there();
        let m = |f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } };
        unsafe {
            let scale = (r.right - r.left) as f32 / 468.0;
            // The button is always this far from the top, however tall the bar is.
            let (middle, button) = ((r.top + r.bottom) / 2, r.top + (30.0 * scale) as i32);
            // The button is 38 high. This often, the bar was so tall that its middle isn't on it.
            off += ((middle - button) as f32 / scale > 19.0) as i32;
            let _ = SetCursorPos(r.right - (65.0 * scale) as i32, button);
            pause(60);
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            if GetAncestor(WindowFromPoint(p), GA_ROOT) != bar {
                bail("the pointer isn't over the bar, so I didn't click.");
            }
            // A finger holds the button for a moment. A program doesn't.
            SendInput(&[m(MOUSEEVENTF_LEFTDOWN)], size_of::<INPUT>() as i32);
            if round % 2 == 0 {
                pause(80);
            }
            SendInput(&[m(MOUSEEVENTF_LEFTUP)], size_of::<INPUT>() as i32);
        }
        pause(250);
        let n = app.text().len();
        pause(250);
        let still = app.text().len();
        stopped += (n > 20 && n < 400 && still == n) as i32;
        if !(n > 20 && n < 400 && still == n) {
            println!("     missed: {n} letters after the click, {still} a moment later, bar {}", r.bottom - r.top);
        }
    }
    check(&format!("the Stop button works ({stopped} of {rounds})"), stopped == rounds);
    println!("     the bar was still tall in {off} of them");
    if only_stop {
        let _ = unsafe { PostMessageW(Some(FindWindowW(w!("SereneListener"), None).unwrap_or_default()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if !wait(3000, || child.try_wait().is_ok_and(|s| s.is_some())) {
            let _ = child.kill();
        }
        drop(app);
        return bring(before);
    }

    // The sliders button, as in the picture of the bar.
    app.focus();
    if !open() {
        bail("the bar didn't open, so I didn't click the settings.");
    }
    let sized = || {
        let r = there();
        (r, (r.right - r.left) as f32 / 468.0)
    };
    let tall = || {
        let (r, scale) = sized();
        (r.bottom - r.top) as f32 / scale
    };
    let m = |f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } };
    let (r, scale) = sized();
    unsafe {
        let p = POINT { x: r.left + (384.0 * scale) as i32, y: r.top + (30.0 * scale) as i32 };
        let _ = SetCursorPos(p.x, p.y);
        pause(60);
        if GetAncestor(WindowFromPoint(p), GA_ROOT) != bar {
            bail("the pointer isn't over the bar, so I didn't click.");
        }
        SendInput(&[m(MOUSEEVENTF_LEFTDOWN), m(MOUSEEVENTF_LEFTUP)], size_of::<INPUT>() as i32);
    }
    check("opens the settings in the bar", wait(2000, || tall() > 300.0));
    pause(700);
    snap("real-6-settings");
    tap(VK_ESCAPE, 0);
    check("Esc closes the settings, not the bar", wait(2000, || tall() < 150.0) && shown());
    tap(VK_ESCAPE, 0);
    pause(80);
    together(VK_CONTROL, VK_SPACE);
    pause(700);
    check("opens again while it's still closing", shown() && unsafe { GetForegroundWindow() } == bar);
    tap(VK_ESCAPE, 0);
    check("and closes", wait(1500, || !shown()));
    unsafe {
        let _ = SetCursorPos(area.left + 5, area.bottom - 300);
    }

    let folder_open = || {
        let mut name = [0u16; 64];
        let n = unsafe { GetClassNameW(GetForegroundWindow(), &mut name) };
        String::from_utf16_lossy(&name[..n as usize]) == "CabinetWClass"
    };
    let folders = || {
        let (mut all, mut h) = (vec![], HWND::default());
        loop {
            h = unsafe { FindWindowExW(None, Some(h), w!("CabinetWClass"), None) }.unwrap_or_default();
            if h.is_invalid() {
                return all;
            }
            all.push(h.0 as isize);
        }
    };
    let old = folders();
    let front_before = unsafe { GetForegroundWindow() };
    ask("open downloads");
    // Some PCs open folders in another program than File Explorer.
    let other = || {
        let f = unsafe { GetForegroundWindow() };
        let mut t = [0u16; 200];
        let n = unsafe { GetWindowTextW(f, &mut t) } as usize;
        f != front_before && f != bar && String::from_utf16_lossy(&t[..n]).to_lowercase().contains("download")
    };
    let opened = check("opens the Downloads folder", wait(8000, || folder_open() || other()));
    if opened && !folder_open() {
        println!("     folders open in another program on this PC, so the File Explorer steps are skipped");
        // The test opened it, so the test closes it, before it takes the keyboard back.
        let theirs = unsafe { GetForegroundWindow() };
        if !old.contains(&(theirs.0 as isize)) {
            unsafe {
                let _ = PostMessageW(Some(theirs), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        pause(1500);
        bring(win);
    } else if opened && old.contains(&(unsafe { GetForegroundWindow() }.0 as isize)) {
        // Windows brought one forward that was open already. It's somebody's, so leave it.
        println!("     it was open already, so the File Explorer steps are skipped");
        bring(win);
    } else if opened {
        // A new window, so it's this test's to use and to close.
        let files = unsafe { GetForegroundWindow() };
        MINE.lock().unwrap().1 = files.0 as isize;
        pause(900);
        ask("scroll down then point to View");
        check("points to a button in File Explorer", wait(5000, || unsafe { FindWindowW(w!("SereneMark"), None) }.is_ok()));
        pause(600);
        front(w);
        let _ = unsafe { PostMessageW(Some(files), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        pause(300);
    }

    front(w);
    open();
    tap(VK_ESCAPE, 0);
    check("Esc puts the bar away", wait(1500, || !shown()));
    let _ = unsafe { PostMessageW(Some(FindWindowW(w!("SereneListener"), None).unwrap_or_default()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    let gone = wait(3000, || child.try_wait().is_ok_and(|s| s.is_some()));
    check("quits", gone);
    if !gone {
        let _ = child.kill();
    }
    drop(app);
    bring(before);
    println!("{failed} failed");
}

fn main() {
    serene_windows::init();
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "window") {
        return practice(&args[2], args[3].parse().unwrap()).unwrap();
    }
    // Presses nothing. With any other window in front, this has to refuse.
    if args.get(1).is_some_and(|a| a == "guard") {
        must_be_mine();
        return println!("The guard let it through.");
    }
    if args.get(1).is_some_and(|a| a == "app") {
        return whole_app(&args[2], &args[3], args.get(4).is_some_and(|a| a == "stop"));
    }
    if args.get(1).is_some_and(|a| a == "shop") {
        return with_shop(&args[2], &args[3]);
    }
    if args.get(1).is_some_and(|a| a == "chats") {
        return with_chats(&args[2], &args[3]);
    }
    if args.get(1).is_some_and(|a| a == "clicks") {
        return with_clicks(&args[2], &args[3]);
    }
    if args.get(1).is_some_and(|a| a == "tabs") {
        return with_tabs(&args[2], &args[3]);
    }
    if args.get(1).is_some_and(|a| a == "folders") {
        return with_folders(&args[2]);
    }
    if args.get(1).is_some_and(|a| a == "eyes") {
        return with_eyes();
    }
    if args.get(1).is_some_and(|a| a == "ai") {
        return with_ai();
    }
    let before = unsafe { GetForegroundWindow() };
    let ctl: Arc<Control> = Arc::default();
    give_up_after(60);
    // An unusual shortcut, so this doesn't fight with a running Serene.
    let sh = shell::start(ctl.clone(), 3, |_| {}).unwrap();
    let mut t = Test { desk: WinDesktop::new(Marks::start()), ctl, shell: sh, failed: 0 };
    let app = App::start("Serene practice", 120);
    let other = App::start("Serene practice 2", 820);
    let w = app.main;
    let done = |e: &Event| matches!(e, Event::Done(_));

    front(w);
    let e = t.run("type Hello, wörld 你好 🤿", w, |_, _| {});
    t.check("types every language", done(&e) && app.text() == "Hello, wörld 你好 🤿", (&e, app.text()));

    app.set("old text");
    let e = t.run("end of line then select to the start of the line then type new", w, |_, _| {});
    t.check("uses shortcuts and several steps", done(&e) && app.text() == "new", (&e, app.text()));

    let at = cursor();
    let e = t.run("click Save", w, |_, _| {});
    let c = app.clicked();
    t.check("clicks a button once without moving the mouse", done(&e) && c == ["Save"] && cursor() == at, (&e, c, at, cursor()));

    for (yes, want) in [(false, 0), (true, 1)] {
        let mut danger = false;
        let e = t.run("click delete file", w, |e, c| {
            if let Event::Ask(q) = e {
                danger = q.danger;
                c.answer(yes)
            }
        });
        let c = app.clicked();
        t.check(if yes { "deletes after a yes" } else { "doesn't delete after a no" }, danger && c.len() == want, (e, c));
    }

    let e = t.run("point to Share", w, |_, _| {});
    t.check("doesn't guess between two buttons", matches!(&e, Event::Failed(m) if m.contains("2 things")), &e);
    let e = t.run("click Off", w, |_, _| {});
    t.check("leaves a turned-off button alone", matches!(&e, Event::Failed(m) if m.contains("turned off")), &e);
    let e = t.run("click Banana", w, |_, _| {});
    t.check("says when it can't find something", matches!(&e, Event::Failed(m) if m.contains("can’t find")), &e);

    app.set(&(0..200).map(|i| format!("line {i}\r\n")).collect::<String>());
    let at = cursor();
    let e = t.run("scroll down", w, |_, _| {});
    std::thread::sleep(Duration::from_millis(200));
    let low = app.line();
    t.check("scrolls down and puts the mouse back", done(&e) && low > 5 && cursor() == at, (&e, low, at, cursor()));
    t.run("scroll up 600", w, |_, _| {});
    std::thread::sleep(Duration::from_millis(200));
    t.check("scrolls back up", app.line() == 0, app.line());

    // Click at the pointer.
    let at = cursor();
    let f = t.desk.find(w, "Save").unwrap();
    let _ = unsafe { SetCursorPos(f.rect.x + f.rect.w / 2, f.rect.y + f.rect.h / 2) };
    let e = t.run("click", w, |_, _| {});
    let c = app.clicked();
    let _ = unsafe { SetCursorPos(at.0, at.1) };
    t.check("clicks what's under the pointer", done(&e) && c == ["Save"], (&e, c));

    // Stop, from another thread, halfway through a long text.
    app.set("");
    app.focus();
    let ctl = t.ctl.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        ctl.stop();
        Instant::now()
    });
    let long = "a".repeat(1500);
    let e = t.run(&format!("type {long}"), w, |_, _| {});
    let took = Instant::now().saturating_duration_since(stopper.join().unwrap());
    let n = app.text().len();
    std::thread::sleep(Duration::from_millis(300));
    let later = app.text().len();
    t.check("Stop ends typing at once", e == Event::Stopped("Stopped.".into()) && n > 0 && later < 1500 && took < Duration::from_millis(100), (&e, n, later, took));
    println!("     stopped after {n} of 1500 letters, {took:?} after Stop");

    // A person presses a key, then says carry on.
    app.set("");
    app.focus();
    let short = "b".repeat(150);
    let mut at_pause = None;
    person(QUIET);
    let e = t.run(&format!("type {short}"), w, |e, c| {
        if *e == Event::Paused {
            let n = app.text().len();
            std::thread::sleep(Duration::from_millis(300));
            at_pause = Some((n, app.text().len()));
            c.carry_on();
        }
    });
    t.check("pauses when you type, then carries on", done(&e) && at_pause.is_some_and(|(a, b)| a == b && a < 150) && app.text() == short, (&e, at_pause, app.text().len()));

    app.set("");
    app.focus();
    person(VK_ESCAPE);
    let e = t.run(&format!("type {long}"), w, |_, _| {});
    t.check("Esc stops", matches!(e, Event::Stopped(_)) && app.text().len() < 1500, (&e, app.text().len()));

    // Another window comes to the front in the middle.
    app.set("");
    app.focus();
    let second = other.main;
    let switcher = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        front(second);
    });
    let e = t.run(&format!("type {long}"), w, |_, _| {});
    switcher.join().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let stray = other.text().len();
    t.check("stops when you switch windows", matches!(&e, Event::Failed(m) if m.contains("switched")) && !app.text().is_empty() && stray <= 1, (&e, app.text().len(), stray));
    println!("     letters that reached the other window: {stray}");

    // A button that opens a message box must not hang Serene.
    front(w);
    let since = Instant::now();
    let e = t.run("click Open dialog", w, |_, _| {});
    let took = since.elapsed();
    t.check("survives a button that opens a dialog", done(&e) && took < Duration::from_secs(6), (&e, took));
    if let Ok(d) = unsafe { FindWindowW(PCWSTR::null(), w!("Practice dialog")) } {
        let _ = unsafe { PostMessageW(Some(d), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    std::thread::sleep(Duration::from_millis(200));

    let on = "SereneSelfTest";
    let r = (serene_windows::login::set(on, true), serene_windows::login::is_on(on), serene_windows::login::set(on, false), serene_windows::login::is_on(on));
    t.check("start with Windows turns on and off", r == (true, true, true, false), r);
    let apps = serene_windows::apps::installed();
    t.check("reads the list of installed apps", apps.len() > 5, apps.len());

    shell::remove_icon();
    drop(app);
    drop(other);
    bring(before);
    println!("{} failed", t.failed);
    std::process::exit((t.failed > 0) as i32);
}
