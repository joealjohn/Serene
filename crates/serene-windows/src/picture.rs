//! A picture of one window. Other windows in front of it aren't included.
use serene_core::{Picture, Rect};
use tiny_skia::*;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic};

/// Big enough to read text, small enough to be quick.
const LONGEST: f32 = 1024.0;

pub fn of(w: HWND) -> Option<Picture> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        if width < 8 || height < 8 || width > 16000 || height > 16000 || IsIconic(w).as_bool() {
            return None;
        }
        let mut full = Pixmap::new(width as u32, height as u32)?;
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(dc, b.into());
        // 2 also copies windows drawn by the graphics card, such as browsers.
        let ok = PrintWindow(w, dc, PRINT_WINDOW_FLAGS(2)).as_bool();
        SelectObject(dc, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let rows = GetDIBits(dc, b, 0, height as u32, Some(full.data_mut().as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        if !ok || rows != height {
            return None;
        }
        for p in full.data_mut().chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        let png = shrink(&full)?.encode_png().ok()?;
        Some(Picture { png, area: Rect { x: r.left, y: r.top, w: width, h: height } })
    }
}

pub fn shrink(full: &Pixmap) -> Option<Pixmap> {
    shrink_to(full, LONGEST)
}

pub fn shrink_to(full: &Pixmap, longest: f32) -> Option<Pixmap> {
    let s = (longest / full.width().max(full.height()) as f32).min(1.0);
    let mut out = Pixmap::new((full.width() as f32 * s).round().max(1.0) as u32, (full.height() as f32 * s).round().max(1.0) as u32)?;
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, full.as_ref(), &paint, Transform::from_scale(s, s), None);
    Some(out)
}
