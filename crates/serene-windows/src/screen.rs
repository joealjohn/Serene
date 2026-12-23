//! How the window in use looks, without Serene's own bar and marks.
use serene_core::Rect;
use tiny_skia::{IntRect, Pixmap};
use windows::core::BOOL;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Shot {
    full: Pixmap,
    pub area: Rect,
    /// The window and its menus. The rest of the area belongs to others.
    mine: Vec<Rect>,
    /// Windows of other apps that lie on top of it.
    above: Vec<Rect>,
}

fn frame(w: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe {
        // Without the invisible edge that Windows adds for resizing.
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32).is_err() {
            GetWindowRect(w, &mut r).ok()?;
        }
    }
    (r.right > r.left && r.bottom > r.top).then(|| Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}

fn both(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = ((a.x + a.w).min(b.x + b.w) - x, (a.y + a.h).min(b.y + b.h) - y);
    (w > 0 && h > 0).then_some(Rect { x, y, w, h })
}

fn around(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
}

fn class(h: HWND) -> String {
    let mut n = [0u16; 64];
    let long = unsafe { GetClassNameW(h, &mut n) } as usize;
    String::from_utf16_lossy(&n[..long])
}

/// Its process and its thread.
fn owner(h: HWND) -> (u32, u32) {
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    (pid, thread)
}

/// The window with its open menus, and what other apps have on top of it.
fn layers(w: HWND, screen: Rect) -> (Vec<Rect>, Vec<Rect>) {
    // The desktop itself fills the screen.
    let desktop = w.is_invalid() || ["Progman", "WorkerW"].contains(&class(w).as_str());
    let own = if desktop { None } else { frame(w).and_then(|r| both(r, screen)) };
    let Some(own) = own.filter(|r| r.w > 40 && r.h > 40) else { return (vec![screen], vec![]) };
    let (mut mine, mut above) = (vec![own], vec![]);
    unsafe {
        let mut h = GetWindow(w, GW_HWNDPREV).unwrap_or_default();
        for _ in 0..500 {
            if h.is_invalid() {
                break;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            // Clicks go through these, so nobody sees them as a window.
            let through = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0;
            if IsWindowVisible(h).as_bool() && cloaked == 0 && !through && owner(h).0 != std::process::id() {
                if let Some(r) = frame(h).and_then(|r| both(r, screen)) {
                    let nameless = owner(h).1 == owner(w).1 && GetWindowTextLengthW(h) == 0;
                    let menu = class(h) == "#32768" || nameless || GetWindow(h, GW_OWNER).is_ok_and(|o| o == w);
                    if menu && owner(h).0 == owner(w).0 {
                        mine.push(r)
                    } else {
                        above.push(r)
                    }
                }
            }
            h = GetWindow(h, GW_HWNDPREV).unwrap_or_default();
        }
    }
    (mine, above)
}

unsafe extern "system" fn collect(w: HWND, out: LPARAM) -> BOOL {
    let mut pid = 0;
    GetWindowThreadProcessId(w, Some(&mut pid));
    if pid == std::process::id() && IsWindowVisible(w).as_bool() {
        (*(out.0 as *mut Vec<HWND>)).push(w);
    }
    true.into()
}

/// Keeps Serene's windows out of the picture. You still see them.
struct Hidden(Vec<HWND>);

impl Hidden {
    fn now() -> Self {
        let mut all: Vec<HWND> = vec![];
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
            all.retain(|w| SetWindowDisplayAffinity(*w, WDA_EXCLUDEFROMCAPTURE).is_ok());
            if !all.is_empty() {
                let _ = DwmFlush();
                let _ = DwmFlush();
            }
        }
        Hidden(all)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        for w in &self.0 {
            let _ = unsafe { SetWindowDisplayAffinity(*w, WDA_NONE) };
        }
    }
}

/// This window with its menus, or the whole screen for the desktop.
pub fn take(w: HWND) -> Option<Shot> {
    let screen = unsafe {
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(m, &mut info).as_bool().then_some(())?;
        let r = info.rcMonitor;
        Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    };
    let (mine, above) = layers(w, screen);
    let area = mine.iter().skip(1).fold(mine[0], |a, b| around(a, *b));
    let _hidden = Hidden::now();
    Some(Shot { full: grab(area)?, area, mine, above })
}

fn grab(a: Rect) -> Option<Pixmap> {
    let mut out = Pixmap::new(a.w as u32, a.h as u32)?;
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, a.w, a.h);
        let old = SelectObject(dc, b.into());
        let ok = BitBlt(dc, 0, 0, a.w, a.h, Some(screen), a.x, a.y, SRCCOPY).is_ok();
        SelectObject(dc, old);
        let mut info = header(a.w, -a.h);
        let rows = GetDIBits(dc, b, 0, a.h as u32, Some(out.data_mut().as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        if !ok || rows != a.h {
            return None;
        }
    }
    for p in out.data_mut().chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    Some(out)
}

fn header(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..Default::default() },
        ..Default::default()
    }
}

/// A JPEG is a fraction of the size of a PNG, so it's sent much sooner.
pub fn pack(full: &Pixmap) -> Option<Vec<u8>> {
    let p = crate::picture::shrink_to(full, 1440.0)?;
    let mut out = vec![];
    let mut e = jpeg_encoder::Encoder::new(&mut out, 82);
    // Full colour, so small coloured text stays sharp.
    e.set_sampling_factor(jpeg_encoder::SamplingFactor::F_1_1);
    e.encode(p.data(), p.width() as u16, p.height() as u16, jpeg_encoder::ColorType::Rgba).ok()?;
    Some(out)
}

/// A tiny copy of the screen, to see whether anything moves.
pub fn glance(a: Rect) -> Option<Vec<u8>> {
    const W: i32 = 240;
    let h = (W * a.h / a.w.max(1)).max(1);
    let mut out = vec![0u8; (W * h * 4) as usize];
    let _hidden = Hidden::now();
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, W, h);
        let old = SelectObject(dc, b.into());
        SetStretchBltMode(dc, COLORONCOLOR);
        let ok = StretchBlt(dc, 0, 0, W, h, Some(screen), a.x, a.y, a.w, a.h, SRCCOPY).as_bool();
        SelectObject(dc, old);
        let rows = GetDIBits(dc, b, 0, h as u32, Some(out.as_mut_ptr() as *mut _), &mut header(W, -h), DIB_RGB_COLORS);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        (ok && rows == h).then_some(out)
    }
}

/// Counts the dots that changed. Under one in a hundred is a cursor, a spinner
/// or something showing through, not a page that's still coming.
pub fn moved(a: &[u8], b: &[u8]) -> bool {
    let other = a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(p, q)| (0..3).any(|i| p[i].abs_diff(q[i]) > 24)).count();
    a.len() != b.len() || other > a.len() / 4 / 100
}

/// How different two pictures are, from 0 to 255.
fn difference(a: &Pixmap, b: &Pixmap) -> u64 {
    let sum: u64 = a.data().iter().zip(b.data()).map(|(p, q)| p.abs_diff(*q) as u64).sum();
    sum / (a.data().len() as u64 * 3 / 4).max(1)
}

fn looks(p: &Pixmap, r: Rect) -> Option<String> {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let grey = |cx: usize, cy: usize| {
        let (x0, x1, y0, y1) = (cx * w / 9, ((cx + 1) * w / 9).max(cx * w / 9 + 1), cy * h / 8, ((cy + 1) * h / 8).max(cy * h / 8 + 1));
        let all = (y0..y1.min(h)).flat_map(|y| (x0..x1.min(w)).map(move |x| (y * w + x) * 4)).map(|i| p.data()[i..i + 3].iter().map(|v| *v as u32).sum::<u32>());
        let (sum, n) = all.fold((0, 0), |(s, n), v| (s + v, n + 1));
        sum / (3 * n.max(1))
    };
    let all: Vec<Vec<u32>> = (0..8).map(|y| (0..9).map(|x| grey(x, y)).collect()).collect();
    let (least, most) = all.iter().flatten().fold((255, 0), |(a, b), v| (a.min(*v), b.max(*v)));
    if most < least + 12 {
        return None;
    }
    // A little difference is only the background.
    let bits = all.iter().flat_map(|row| row.windows(2).map(|w| w[0] > w[1] + 3)).fold(0u64, |b, on| b << 1 | on as u64);
    Some(format!("px:{}x{}:{bits:016x}", r.w / 4, r.h / 4))
}

impl Shot {
    pub fn packed(&self) -> Option<Vec<u8>> {
        pack(&self.own())
    }

    /// What may be sent. Anything that belongs to another app is grey.
    fn own(&self) -> Pixmap {
        let mut p = self.full.clone();
        if self.above.is_empty() && self.mine.contains(&self.area) {
            return p;
        }
        let within = |r: &Rect, x: i32, y: i32| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
        let wide = p.width() as usize;
        for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (self.area.x + (i % wide) as i32, self.area.y + (i / wide) as i32);
            if !self.mine.iter().any(|m| within(m, x, y)) || self.above.iter().any(|m| within(m, x, y)) {
                c.copy_from_slice(&[128, 128, 128, 255]);
            }
        }
        p
    }

    pub fn part(&self, r: Rect) -> Option<Pixmap> {
        let r = IntRect::from_xywh(r.x - self.area.x, r.y - self.area.y, r.w as u32, r.h as u32)?;
        self.full.clone_rect(r)
    }

    /// What this icon looks like, in 64 small steps from light to dark, and how big it is.
    /// The same icon comes out the same, also in another place. Nothing for an empty spot.
    pub fn looks(&self, r: Rect) -> Option<String> {
        looks(&self.part(r)?, r)
    }

    /// A blinking cursor or a button lighting up is fine. A different thing isn't.
    pub fn changed(&self, x: i32, y: i32) -> bool {
        const HALF: i32 = 20;
        let (l, t) = ((x - HALF).max(self.area.x), (y - HALF).max(self.area.y));
        let (r, b) = ((x + HALF).min(self.area.x + self.area.w), (y + HALF).min(self.area.y + self.area.h));
        let near = Rect { x: l, y: t, w: r - l, h: b - t };
        if near.w < 4 || near.h < 4 {
            return false;
        }
        let _hidden = Hidden::now();
        match (self.part(near), grab(near)) {
            (Some(was), Some(now)) => difference(&was, &now) > 24,
            _ => true,
        }
    }
}

pub fn to_clipboard(p: &Pixmap) -> Option<()> {
    let (w, h) = (p.width() as i32, p.height() as i32);
    let head = header(w, h).bmiHeader;
    let start = size_of::<BITMAPINFOHEADER>();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, start + p.data().len()).ok()?;
        let to = GlobalLock(memory) as *mut u8;
        if to.is_null() {
            let _ = GlobalFree(Some(memory));
            return None;
        }
        std::ptr::copy_nonoverlapping(&head as *const _ as *const u8, to, start);
        // This kind of picture starts with its bottom row, and blue comes first.
        let row = w as usize * 4;
        for (i, line) in p.data().chunks_exact(row).rev().enumerate() {
            for (j, c) in line.chunks_exact(4).enumerate() {
                let c = [c[2], c[1], c[0], 255];
                std::ptr::copy_nonoverlapping(c.as_ptr(), to.add(start + i * row + j * 4), 4);
            }
        }
        let _ = GlobalUnlock(memory);
        // Another app may be using the clipboard for a moment.
        for _ in 0..10 {
            if OpenClipboard(None).is_ok() {
                let done = EmptyClipboard().is_ok() && SetClipboardData(8, Some(HANDLE(memory.0))).is_ok();
                let _ = CloseClipboard();
                if done {
                    return Some(());
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = GlobalFree(Some(memory));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::StationsAndDesktops::*;

    /// Uses a clipboard of its own, so the real one stays as it is.
    #[test]
    fn copies_a_picture() {
        unsafe {
            let station = CreateWindowStationW(None, 0, 0x37F, None).unwrap();
            SetProcessWindowStation(station).unwrap();
            let mut p = Pixmap::new(3, 2).unwrap();
            p.data_mut().copy_from_slice(&[1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 11, 12, 13, 255, 14, 15, 16, 255, 17, 18, 19, 255]);
            to_clipboard(&p).unwrap();
            OpenClipboard(None).unwrap();
            let h = GetClipboardData(8).unwrap();
            let at = GlobalLock(windows::Win32::Foundation::HGLOBAL(h.0)) as *const u8;
            let head = &*(at as *const BITMAPINFOHEADER);
            assert_eq!((head.biWidth, head.biHeight, head.biBitCount), (3, 2, 32));
            // The bottom row comes first, as blue, green, red.
            assert_eq!(std::slice::from_raw_parts(at.add(40), 8), [13, 12, 11, 255, 16, 15, 14, 255]);
            let _ = CloseClipboard();
        }
    }

    #[test]
    fn other_apps_are_never_in_the_picture() {
        let mut full = Pixmap::new(100, 60).unwrap();
        full.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let r = |x, y, w, h| Rect { x, y, w, h };
        // A window with a menu that hangs out of it, and a call on top.
        let s = Shot { full, area: r(500, 200, 100, 60), mine: vec![r(500, 200, 100, 40), r(500, 240, 30, 20)], above: vec![r(560, 200, 40, 20)] };
        let out = s.own();
        let red = |x: u32, y: u32| out.pixel(x, y).unwrap().red() == 255;
        assert!(red(20, 30) && red(10, 52), "the window and its menu");
        assert!(!red(80, 8) && !red(70, 52), "the call, and what's behind");
        assert!(s.packed().is_some());
    }

    #[test]
    fn a_small_flicker_is_not_a_change() {
        let mut a = Pixmap::new(40, 40).unwrap();
        a.fill(tiny_skia::Color::WHITE);
        let mut b = a.clone();
        // A text cursor, one pixel wide.
        for y in 10..30 {
            b.data_mut()[(y * 40 + 20) * 4..][..3].fill(0);
        }
        assert!(difference(&a, &b) < 24);
        b.fill(tiny_skia::Color::BLACK);
        assert!(difference(&a, &b) > 200 && moved(a.data(), b.data()) && !moved(a.data(), a.data()));
    }
}
