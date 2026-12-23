//! Switches to things that are open, for real. Made for a browser with made-up
//! pages that `already.mjs` starts. It opens and types nothing in other windows.
//! already <process id of that browser>
use serene_core::{Desktop, Window};
use serene_windows::{already, Marks, WinDesktop};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

fn title(w: Window) -> String {
    let mut t = [0u16; 300];
    let n = unsafe { GetWindowTextW(HWND(w.0 as *mut _), &mut t) } as usize;
    String::from_utf16_lossy(&t[..n])
}

fn wait(mut ok: impl FnMut() -> bool) -> bool {
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(6) {
        if ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn main() {
    serene_windows::init();
    let pid: u32 = std::env::args().nth(1).and_then(|a| a.parse().ok()).expect("Which browser?");
    let of = |w: Window| {
        let mut p = 0;
        unsafe { GetWindowThreadProcessId(HWND(w.0 as *mut _), Some(&mut p)) };
        p
    };
    let mut d = WinDesktop::new(Marks::start());
    let mut failed = 0;
    let mut check = |what: &str, ok: bool, more: String| {
        println!("{} {what}  {more}", if ok { "ok  " } else { "FAIL" });
        failed += !ok as i32;
    };
    let mine = || already::windows().into_iter().filter(|o| of(o.window) == pid).map(|o| o.window).collect::<Vec<_>>();
    assert!(wait(|| mine().len() == 2), "the test browser has {} windows", mine().len());
    std::thread::sleep(Duration::from_millis(1500));

    for (name, want) in [
        ("gullmail.com", "Gullmail"),
        ("cliptube.com", "Cliptube"),
        ("the gullmail.com tab", "Gullmail"),
        // Its name doesn't say which site it is, but it's the page that shows.
        ("plainchat.com", "How to bake bread"),
        // A document by its own name.
        ("trip budget", "Trip budget"),
    ] {
        let since = Instant::now();
        let got = d.go_to(name);
        let took = since.elapsed();
        let now = d.foreground();
        let right = of(now) == pid && wait(|| title(now).contains(want));
        check(&format!("goes to {name}"), got.is_some() && right, format!("{got:?} in {took:?}, now {:?}", if of(now) == pid { title(now) } else { "another app".into() }));
    }

    // A page that only calls itself something else isn't it, and nothing stays changed.
    let _ = d.go_to("gullmail.com");
    let got = d.go_to("fakebank.com");
    let now = d.foreground();
    check("isn't fooled by a name", got.is_none() && of(now) == pid, format!("{got:?}"));

    // Minimized.
    let _ = d.go_to("gullmail.com");
    let w = d.foreground();
    if of(w) == pid {
        let _ = unsafe { ShowWindow(HWND(w.0 as *mut _), SW_MINIMIZE) };
        std::thread::sleep(Duration::from_millis(500));
        let got = d.go_to("cliptube.com");
        let now = d.foreground();
        check("brings back a minimized window", got.is_some() && now == w && wait(|| title(w).contains("Cliptube")), format!("{got:?}"));
        // The next search stays in this tab.
        let since = Instant::now();
        let went = of(d.foreground()) == pid && d.go(w, "https://www.cliptube.com/results?search_query=cute%20cats%20%26%20dogs");
        let took = since.elapsed();
        let right = wait(|| title(w).contains("cute cats & dogs"));
        check("searches in the same tab", went && right, format!("in {took:?}, now {:?}", title(w)));
    }
    check("opened no window", mine().len() == 2, String::new());

    // An app and a folder, if nobody has them open.
    let calc = || already::windows().into_iter().find(|o| o.app.contains("windowscalculator")).map(|o| o.window);
    if calc().is_none() && d.open("calculator").is_ok() {
        check("opens an app that isn't open", d.switched().is_none() && wait(|| calc().is_some()), String::new());
        if let Some(c) = calc() {
            let _ = d.go_to("gullmail.com");
            let got = d.open("calculator");
            check("then switches to it", d.switched() == Some(c) && d.foreground() == c, format!("{got:?}"));
            let _ = unsafe { PostMessageW(Some(HWND(c.0 as *mut _)), WM_CLOSE, Default::default(), Default::default()) };
        }
    }
    let folders = || already::windows().into_iter().filter(|o| o.path.ends_with("\\explorer.exe")).map(|o| o.window).collect::<Vec<_>>();
    let had = folders();
    if had.is_empty() && d.open("music").is_ok() {
        if wait(|| folders().len() == 1) {
            std::thread::sleep(Duration::from_millis(1200));
            let f = folders()[0];
            let _ = d.go_to("gullmail.com");
            let got = d.open("music");
            std::thread::sleep(Duration::from_millis(600));
            check("switches to an open folder", d.switched() == Some(f) && folders().len() == 1, format!("{got:?}"));
            let _ = unsafe { PostMessageW(Some(HWND(f.0 as *mut _)), WM_CLOSE, Default::default(), Default::default()) };
        }
    } else {
        println!("     folder not tried, because one is open");
    }
    println!("{failed} failed");
    std::process::exit(failed);
}
