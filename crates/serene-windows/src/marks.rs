//! Marks that float over other apps. Clicks go straight through them.
use crate::{draw, wide};
use serene_core::Rect;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

enum Ask {
    Show(Rect),
    Pressed,
    Label(String),
    Clear,
}

#[derive(Clone)]
pub struct Marks(Sender<Ask>);

impl Marks {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || run(rx));
        Marks(tx)
    }
    /// Outlines a control and moves Serene's pointer to it.
    pub fn show(&self, r: Rect) {
        let _ = self.0.send(Ask::Show(r));
    }
    /// The click is happening. What's outlined may be gone in a moment.
    pub fn pressed(&self) {
        let _ = self.0.send(Ask::Pressed);
    }
    pub fn label(&self, text: &str) {
        let _ = self.0.send(Ask::Label(text.into()));
    }
    pub fn clear(&self) {
        let _ = self.0.send(Ask::Clear);
    }
}

/// Copies a picture into a Windows bitmap. The caller deletes it.
pub(crate) fn bitmap(p: &Pixmap) -> windows::core::Result<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: p.width() as i32,
            biHeight: -(p.height() as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut bits = std::ptr::null_mut();
        let b = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let out = std::slice::from_raw_parts_mut(bits as *mut u8, p.data().len());
        for (o, i) in out.chunks_exact_mut(4).zip(p.data().chunks_exact(4)) {
            o.copy_from_slice(&[i[2], i[1], i[0], i[3]]);
        }
        Ok(b)
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, a, b)
}

/// Exists only while something is showing.
struct Layer(HWND);

impl Layer {
    fn new(p: &Pixmap, x: i32, y: i32) -> Option<Self> {
        unsafe {
            let module = GetModuleHandleW(None).ok()?;
            let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("SereneMark"), ..Default::default() };
            RegisterClassW(&class);
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let h = CreateWindowExW(style, w!("SereneMark"), w!("Serene mark"), WS_POPUP, x, y, 0, 0, None, None, Some(module.into()), None).ok()?;
            let l = Layer(h);
            l.paint(p, x, y, 1.0);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            Some(l)
        }
    }

    /// `strength` goes from 0 to 1.
    fn paint(&self, p: &Pixmap, x: i32, y: i32, strength: f32) {
        unsafe {
            let Ok(b) = bitmap(p) else { return };
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, b.into());
            let size = SIZE { cx: p.width() as i32, cy: p.height() as i32 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (strength * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(self.0, None, Some(&POINT { x, y }), Some(&size), Some(dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(b.into());
        }
    }

    /// The same picture, stronger or weaker.
    fn fade(&self, strength: f32) {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (strength.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = unsafe { UpdateLayeredWindow(self.0, None, None, None, None, None, COLORREF(0), Some(&blend), ULW_ALPHA) };
    }

    fn shift(&self, x: i32, y: i32) {
        let _ = unsafe { SetWindowPos(self.0, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn scale_at(x: i32, y: i32) -> f32 {
    let (mut dx, mut dy) = (96, 96);
    unsafe {
        let _ = GetDpiForMonitor(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    dx as f32 / 96.0
}

/// Windows draws the words, so every language it knows works.
fn words(text: &str, scale: f32, most: i32) -> Option<(Vec<u8>, u32, u32)> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let face = wide("Segoe UI");
        let font = CreateFontW(
            -(20. * scale) as i32, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, &face,
        );
        let old_font = SelectObject(dc, font.into());
        let mut t: Vec<u16> = text.encode_utf16().collect();
        let how = DT_WORDBREAK | DT_NOPREFIX | DT_CENTER;
        let mut r = RECT { right: most, ..Default::default() };
        DrawTextW(dc, &mut t, &mut r, how | DT_CALCRECT);
        let (w, h) = (r.right.max(1) as u32, r.bottom.clamp(1, most) as u32);
        let out = Pixmap::new(w, h).and_then(|p| bitmap(&p).ok()).map(|b| {
            let old = SelectObject(dc, b.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xffffff));
            DrawTextW(dc, &mut t, &mut r, how);
            let _ = GdiFlush();
            let mut info = BITMAP::default();
            GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _));
            let raw = std::slice::from_raw_parts(info.bmBits as *const u8, (w * h * 4) as usize);
            let cover = raw.chunks_exact(4).map(|p| p[1]).collect();
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
            (cover, w, h)
        });
        SelectObject(dc, old_font);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
        out
    }
}

/// One trip of the pointer: straight there, fast at first and soft at the end.
struct Moving {
    from: (f32, f32),
    to: (f32, f32),
    since: Instant,
    /// Seconds. Longer trips take longer, but always less than the wait before a click.
    takes: f32,
}

impl Moving {
    fn new(from: (f32, f32), to: (f32, f32)) -> Self {
        let far = (to.0 - from.0).hypot(to.1 - from.1);
        Moving { from, to, since: Instant::now(), takes: (0.09 + far / 20000.0).min(0.15) }
    }

    /// `t` goes from 0 to 1.
    fn at(&self, t: f32) -> (f32, f32) {
        let e = 1.0 - (1.0 - t).powi(3);
        let (dx, dy) = (self.to.0 - self.from.0, self.to.1 - self.from.1);
        (self.from.0 + dx * e, self.from.1 + dy * e)
    }
}

/// How long the pointer takes to fade away.
const FADES: Duration = Duration::from_millis(150);

/// The light around a control. It closes in on it, and fades at the click.
struct Halo {
    layer: Layer,
    rect: Rect,
    scale: f32,
    since: Instant,
    settled: bool,
    leaving: Option<Instant>,
}

impl Halo {
    const COMES: f32 = 0.18;
    const GOES: f32 = 0.13;

    /// A big area gets none. A box around half the screen says nothing.
    fn new(r: Rect) -> Option<Self> {
        let scale = scale_at(r.x + r.w / 2, r.y + r.h / 2);
        if r.w < 1 || r.h < 1 || r.w as f32 > 900.0 * scale || r.h as f32 > 160.0 * scale {
            return None;
        }
        let room = draw::room(scale);
        let first = if crate::shell::animations_on() { Pixmap::new(1, 1)? } else { draw::halo(r.w, r.h, scale, 0.0) };
        let layer = Layer::new(&first, r.x - room, r.y - room)?;
        Some(Halo { layer, rect: r, scale, since: Instant::now(), settled: !crate::shell::animations_on(), leaving: None })
    }

    fn leave(&mut self) {
        self.leaving.get_or_insert_with(Instant::now);
    }

    fn moving(&self) -> bool {
        !self.settled || self.leaving.is_some()
    }

    /// `false` when it's gone.
    fn step(&mut self) -> bool {
        if let Some(since) = self.leaving {
            let left = 1.0 - since.elapsed().as_secs_f32() / Self::GOES;
            if left <= 0.0 || !crate::shell::animations_on() {
                return false;
            }
            self.layer.fade(left);
        } else if !self.settled {
            let t = (self.since.elapsed().as_secs_f32() / Self::COMES).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3);
            let (r, room) = (self.rect, draw::room(self.scale));
            self.layer.paint(&draw::halo(r.w, r.h, self.scale, (1.0 - e) * 7.0 * self.scale), r.x - room, r.y - room, e);
            self.settled = t >= 1.0;
        }
        true
    }
}

fn run(rx: Receiver<Ask>) {
    let mut halo: Option<Halo> = None;
    let (mut pointer, mut label): (Option<Layer>, Option<Layer>) = (None, None);
    let mut moving: Option<Moving> = None;
    let (mut hide_marks, mut hide_label) = (Instant::now(), Instant::now());
    let (mut tip, mut here) = ((0., 0.), (0., 0.));
    let mut arrived: Option<Rect> = None;
    loop {
        let busy = halo.is_some() || pointer.is_some() || label.is_some();
        // With nothing on screen there are no windows, so this can sleep.
        let fading = pointer.is_some() && hide_marks.saturating_duration_since(Instant::now()) < FADES;
        let next = if moving.is_some() || fading || halo.as_ref().is_some_and(Halo::moving) {
            // Waiting for a message is too coarse for smooth movement. Sleeping isn't.
            rx.try_recv().map_err(|e| match e {
                TryRecvError::Empty => {
                    std::thread::sleep(Duration::from_millis(6));
                    RecvTimeoutError::Timeout
                }
                TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
            })
        } else if busy {
            rx.recv_timeout(Duration::from_millis(40))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(Ask::Show(r)) => {
                let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
                // The light waits for the pointer to get there.
                arrived = Some(r);
                if let Some(h) = &mut halo {
                    h.leave();
                }
                let mut p = POINT::default();
                let _ = unsafe { GetCursorPos(&mut p) };
                // Carry on from wherever the pointer is now. It only starts at the mouse when it wasn't showing.
                let from = if pointer.is_some() { here } else { (p.x as f32, p.y as f32) };
                here = from;
                let (pic, tx, ty) = draw::pointer(scale_at(cx, cy));
                tip = (tx, ty);
                let (x, y) = ((from.0 - tx).round() as i32, (from.1 - ty).round() as i32);
                match &pointer {
                    Some(l) => l.paint(&pic, x, y, 1.0),
                    None => pointer = Layer::new(&pic, x, y),
                }
                moving = Some(Moving::new(from, (cx as f32, cy as f32)));
                hide_marks = Instant::now() + Duration::from_millis(3200);
            }
            Ok(Ask::Pressed) => {
                arrived = None;
                if let Some(h) = &mut halo {
                    h.leave();
                }
                hide_marks = Instant::now() + Duration::from_millis(400);
            }
            Ok(Ask::Label(text)) => unsafe {
                let mut area = RECT::default();
                let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as *mut _), Default::default());
                let s = scale_at(area.left, area.top);
                label = words(&text, s, (area.right - area.left) * 2 / 3).and_then(|(cover, w, h)| {
                    let pic = draw::label(&cover, w, h, s);
                    Layer::new(&pic, (area.left + area.right - pic.width() as i32) / 2, area.top + (80. * s) as i32)
                });
                hide_label = Instant::now() + Duration::from_millis(5000);
            },
            Ok(Ask::Clear) => {
                (halo, pointer, label, moving, arrived) = (None, None, None, None, None);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if let (Some(m), Some(p)) = (&moving, &pointer) {
            let t = (m.since.elapsed().as_secs_f32() / m.takes).min(1.0);
            here = m.at(t);
            p.shift((here.0 - tip.0).round() as i32, (here.1 - tip.1).round() as i32);
            if t >= 1.0 {
                moving = None;
                halo = arrived.take().and_then(Halo::new);
            }
        }
        let now = Instant::now();
        if halo.as_mut().is_some_and(|h| !h.step()) {
            halo = None;
        }
        let left = hide_marks.saturating_duration_since(now);
        if let Some(p) = pointer.as_ref().filter(|_| left < FADES && crate::shell::animations_on()) {
            p.fade(left.as_secs_f32() / FADES.as_secs_f32());
            if let Some(h) = &mut halo {
                h.leave();
            }
        }
        if now > hide_marks {
            (halo, pointer, moving, arrived) = (None, None, None, None);
        }
        if now > hide_label {
            label = None;
        }
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }
}
