//! Clicks around a practice page in a Chrome window of its own, and checks what
//! the page noticed. Run: cargo run -p serene-windows --example browser_test -- <empty folder>
use serene_core::*;
use serene_windows::{Marks, WinDesktop};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PAGE: &str = r##"<!doctype html><meta charset=utf-8><title>ready</title>
<style>body{font:16px sans-serif;margin:0;display:flex}nav{width:190px;padding:10px}nav a,main a{display:block;margin:10px 0}main{flex:1;padding:10px}main a{margin:60px 0;font-size:20px;width:600px}</style>
<nav><a href="#skip">Skip to content</a><a href="#home">Home</a><a href="#subs">Subscriptions</a><button>Unpin chat</button></nav>
<main><input role=combobox aria-label="Search"><button>Search</button>
<a href="#one">Cats being cats 3 minutes, 2 seconds</a><a href="#two">Dogs being dogs 10 minutes, 1 second</a><a href="#three">Birds being birds 1 hour, 4 minutes</a></main>
<script>let n=0;const say=t=>document.title=(++n)+" "+t;addEventListener("click",e=>{const t=e.target;if(t.tagName!="INPUT")say("clicked "+t.textContent)});
document.querySelector("input").addEventListener("input",e=>say("typed "+e.target.value))</script>"##;

struct Nobody;
impl Brain for Nobody {
    fn next(&mut self, _: &Turn, _: &Control) -> Result<Move, Halt> {
        Err(Halt::Failed("went to the AI".into()))
    }
    fn look(&mut self, _: &str, _: &Picture, _: &Control) -> Result<Option<String>, Halt> {
        Ok(None)
    }
    fn locate(&mut self, _: &str, _: &Picture, _: &Control) -> Result<Option<(f32, f32)>, Halt> {
        Ok(None)
    }
}

unsafe extern "system" fn each(h: HWND, p: LPARAM) -> BOOL {
    let want = &mut *(p.0 as *mut (u32, isize));
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if pid == want.0 && IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 {
        want.1 = h.0 as isize;
    }
    true.into()
}

fn title(h: HWND) -> String {
    let mut b = [0u16; 300];
    let n = unsafe { GetWindowTextW(h, &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("an empty folder"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("page.html"), PAGE).unwrap();
    let mut chrome = std::process::Command::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe")
        .args(["--no-first-run", "--no-default-browser-check", "--window-size=1200,800", "--window-position=120,60"])
        .arg(format!("--user-data-dir={}", dir.join("profile").display()))
        .arg(dir.join("page.html"))
        .spawn()
        .expect("Chrome didn't start");
    let mut found = (chrome.id(), 0isize);
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(20) {
        unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize)); }
        if found.1 != 0 && title(HWND(found.1 as *mut _)).starts_with("ready") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let h = HWND(found.1 as *mut _);
    let w = Window(found.1);
    std::thread::sleep(Duration::from_millis(800));
    let mut failed = 0;
    if unsafe { GetForegroundWindow() } != h {
        println!("STOPPED: the practice window isn't in front, so I pressed nothing.");
        failed = 1;
    } else {
        // Follows the pointer, to see if it ever jumps.
        let (path, on) = (Arc::new(Mutex::new(Vec::<(u128, i32, i32)>::new())), Arc::new(AtomicBool::new(true)));
        let watcher = {
            let (path, on) = (path.clone(), on.clone());
            std::thread::spawn(move || {
                let t = Instant::now();
                while on.load(Ordering::Relaxed) {
                    // The pointer is the small mark. Outlines are wider.
                    let mut at = None;
                    unsafe {
                        while let Ok(m) = FindWindowExW(None, at, w!("SereneMark"), None) {
                            let mut r = RECT::default();
                            let _ = GetWindowRect(m, &mut r);
                            if r.right - r.left < 80 && r.right > r.left {
                                let mut p = path.lock().unwrap();
                                if p.last().is_none_or(|l| (l.1, l.2) != (r.left, r.top)) {
                                    p.push((t.elapsed().as_millis(), r.left, r.top));
                                }
                            }
                            at = Some(m);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
            })
        };
        let mut desk = WinDesktop::new(Marks::start());
        let ctl = Control::default();
        for (request, want) in [
            ("open the second video", "clicked Dogs"),
            ("play the first video", "clicked Cats"),
            ("open the last one", "clicked Birds"),
            ("click subscriptions", "clicked Subscriptions"),
            ("type thunder in the search box", "typed thunder"),
            ("click search", "clicked Search"),
            ("click home", "clicked Home"),
        ] {
            let mouse = desk.pointer();
            let before = title(h);
            ctl.begin();
            let mut last = Event::Paused;
            let mut tell = |e: Event| {
                if matches!(e, Event::Ask(_)) {
                    ctl.answer(false);
                }
                last = e;
            };
            match parse(request) {
                Some(steps) => run(&steps, w, &mut desk, &ctl, AskMode::default(), Timing::default(), &mut tell),
                None => assist(request, w, &mut desk, &mut Nobody, &ctl, AskMode::default(), Timing::default(), &mut tell),
            }
            std::thread::sleep(Duration::from_millis(250));
            let now = title(h);
            let ok = now != before && now.contains(want);
            failed += !ok as i32;
            println!("{} {request}  ->  {}   ({last:?}){}", if ok { "ok  " } else { "FAIL" }, now.split(" - ").next().unwrap_or(""), if desk.pointer() == mouse { "" } else { "  mouse moved" });
        }
        on.store(false, Ordering::Relaxed);
        watcher.join().unwrap();
        let path = path.lock().unwrap();
        let hops: Vec<i32> = path.windows(2).filter(|p| p[1].0 - p[0].0 < 60).map(|p| ((p[1].1 - p[0].1) as f32).hypot((p[1].2 - p[0].2) as f32) as i32).collect();
        println!("pointer: {} places, biggest hop {} px", path.len(), hops.iter().max().unwrap_or(&0));
        // Between trips it has to start where it stopped.
        for p in path.windows(2).filter(|p| p[1].0 - p[0].0 >= 60 && (p[1].0 - p[0].0) < 800) {
            println!("   next trip started {} px from where it stopped", ((p[1].1 - p[0].1) as f32).hypot((p[1].2 - p[0].2) as f32) as i32);
        }
    }
    let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &chrome.id().to_string()]).output();
    let _ = chrome.wait();
    std::process::exit(failed);
}
