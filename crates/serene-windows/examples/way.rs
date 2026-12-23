//! Puts a window of its own over Calculator, like the bar, and checks that it
//! gets out of the way of a click. It clicks and types nothing.
use serene_core::{Desktop, Window};
use serene_windows::{already, Marks, WinDesktop};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;

fn rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(h, &mut r) };
    r
}

fn main() {
    serene_windows::init();
    let mut d = WinDesktop::new(Marks::start());
    let calc = || already::windows().into_iter().find(|o| o.app.contains("windowscalculator")).map(|o| o.window);
    if calc().is_some() {
        println!("Calculator is open already, so this wasn't tried.");
        std::process::exit(2);
    }
    d.open("calculator").expect("Calculator");
    let since = Instant::now();
    while calc().is_none() && since.elapsed() < Duration::from_secs(6) {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(800));
    let c = calc().expect("Calculator didn't open");
    let h = HWND(c.0 as *mut _);
    let r = rect(h);
    let mut failed = 0;
    let mut check = |what: &str, ok: bool, more: String| {
        println!("{} {what}  {more}", if ok { "ok  " } else { "FAIL" });
        failed += !ok as i32;
    };
    for (what, y) in [("near the bottom", r.bottom - 60), ("in the middle", (r.top + r.bottom) / 2), ("near the top", r.top + 60)] {
        let x = (r.left + r.right) / 2;
        let style = WS_POPUP | WS_VISIBLE;
        let bar = unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("BUTTON"), w!("bar"), style, x - 250, y - 36, 500, 72, None, None, None, None) }.unwrap();
        std::thread::sleep(Duration::from_millis(100));
        check(&format!("covers it {what}"), d.at(c, x, y).is_err(), String::new());
        let since = Instant::now();
        let now = d.window_at(x, y);
        let took = since.elapsed();
        let b = rect(bar);
        check(&format!("moves off a spot {what}"), now == Window(h.0 as isize), format!("in {took:?}, from {} to {}", y - 36, b.top));
        check("and the same thing can be read there", d.at(c, x, y).is_ok(), String::new());
        check("keeping its size and column", (b.left, b.right - b.left, b.bottom - b.top) == (x - 250, 500, 72), String::new());
        let _ = unsafe { DestroyWindow(bar) };
    }
    let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default()) };
    println!("{failed} failed");
    std::process::exit(failed);
}
