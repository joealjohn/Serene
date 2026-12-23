//! Draws the logo, the pointer and the marks.
use tiny_skia::*;

/// The ring's colours: mint, sea green, deep green, sea green, and round again.
pub const STOPS: [[f32; 3]; 5] = [[160., 245., 205.], [52., 211., 153.], [16., 150., 105.], [52., 211., 153.], [160., 245., 205.]];

/// `t` goes around the ring once from 0 to 1.
pub fn ring_colour(t: f32) -> [u8; 3] {
    let t = t.rem_euclid(1.0) * 4.0;
    let (i, f) = ((t as usize).min(3), t.fract());
    std::array::from_fn(|k| (STOPS[i][k] + (STOPS[i + 1][k] - STOPS[i][k]) * f).round() as u8)
}

fn paint(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p.anti_alias = true;
    p
}

/// Points down, with a fin for a tail.
fn diver() -> Path {
    let mut p = PathBuilder::new();
    p.move_to(50., 94.);
    p.cubic_to(46., 77., 38., 55., 27., 27.);
    p.cubic_to(37., 27., 45., 30., 50., 38.);
    p.cubic_to(55., 30., 63., 27., 73., 27.);
    p.cubic_to(62., 55., 54., 77., 50., 94.);
    p.close();
    p.finish().unwrap()
}

fn line(width: f32) -> Stroke {
    Stroke { width, line_join: LineJoin::Round, line_cap: LineCap::Round, ..Default::default() }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.min(w / 2.).min(h / 2.);
    let k = r * 0.5523;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish().unwrap()
}

/// The diver going straight down, and where its tip is.
pub fn diver_down(scale: f32) -> (Pixmap, f32, f32) {
    let s = 0.42 * scale;
    let mut out = Pixmap::new((62. * s).ceil() as u32, (84. * s).ceil() as u32).unwrap();
    let t = Transform::from_row(s, 0., 0., s, -19. * s, -18. * s);
    let d = diver();
    out.stroke_path(&d, &paint(3, 26, 20, 255), &line(9.), t, None);
    out.fill_path(&d, &paint(255, 255, 255, 255), FillRule::Winding, t, None);
    (out, 31. * s, 76. * s)
}

/// The app icon: the ring, with the pointer diving through it, in deep water.
pub fn icon(size: u32) -> Pixmap {
    let mut ring = Pixmap::new(size, size).unwrap();
    // The artwork is 100 units wide and sits inside the tile at 82%.
    let s = size as f32 / 100.0;
    let place = Transform::from_row(0.82 * s, 0., 0., 0.82 * s, 9. * s, 9. * s);
    let (cx, cy, r, half) = ((43. * 0.82 + 9.) * s, (43. * 0.82 + 9.) * s, 31. * 0.82 * s, 6.6 * 0.82 * s);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let cover = (half - ((dx * dx + dy * dy).sqrt() - r).abs() + 0.5).clamp(0., 1.);
            if cover > 0. {
                let [r, g, b] = ring_colour(dy.atan2(dx) / std::f32::consts::TAU + 0.3);
                ring.pixels_mut()[(y * size + x) as usize] = ColorU8::from_rgba(r, g, b, (cover * 255.) as u8).premultiply();
            }
        }
    }
    // The same placement as design/logo: inside the ring, with the tip outside.
    let t = place
        .pre_concat(Transform::from_translate(17., 17.))
        .pre_concat(Transform::from_rotate_at(-45., 50., 50.))
        .pre_concat(Transform::from_scale(0.86, 0.86))
        .pre_concat(Transform::from_translate(8., 8.));
    let d = diver();
    let mut cut = paint(0, 0, 0, 255);
    cut.blend_mode = BlendMode::DestinationOut;
    ring.fill_path(&d, &cut, FillRule::Winding, t, None);
    ring.stroke_path(&d, &cut, &line(13.), t, None);

    let mut out = Pixmap::new(size, size).unwrap();
    let full = size as f32;
    let mut water = paint(3, 26, 20, 255);
    let stop = |p: f32, r: u8, g: u8, b: u8| GradientStop::new(p, Color::from_rgba8(r, g, b, 255));
    if let Some(g) = LinearGradient::new(Point::from_xy(0., 0.), Point::from_xy(0., full), vec![stop(0., 10, 82, 62), stop(0.55, 5, 36, 28), stop(1., 2, 8, 6)], SpreadMode::Pad, Transform::identity()) {
        water.shader = g;
    }
    out.fill_path(&rounded(0., 0., full, full, full * 0.23), &water, FillRule::Winding, Transform::identity(), None);
    out.draw_pixmap(0, 0, ring.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let white = paint(255, 255, 255, 255);
    out.fill_path(&d, &white, FillRule::Winding, t, None);
    out.stroke_path(&d, &white, &line(3.), t, None);
    out
}

/// Serene's own pointer, and where its tip is.
pub fn pointer(scale: f32) -> (Pixmap, f32, f32) {
    // About as big as the Windows pointer, so it never hides the next row.
    let s = 0.24 * scale;
    let mut out = Pixmap::new((62. * s).ceil() as u32 + 4, (74. * s).ceil() as u32 + 4).unwrap();
    let t = Transform::from_row(s, 0., 0., s, 2. - 24. * s, 2. - 26. * s).pre_concat(Transform::from_rotate_at(145., 50., 60.));
    let d = diver();
    // Pale green with a deep green edge, so it shows on light and dark.
    out.stroke_path(&d, &paint(4, 46, 32, 255), &line(8.), t, None);
    out.fill_path(&d, &paint(196, 250, 224, 255), FillRule::Winding, t, None);
    // The tip, (50, 94), after the same turn.
    (out, 2. + (30.5 - 24.) * s, 2. + (32.1 - 26.) * s)
}

/// Room around a marked control for its light.
pub fn room(scale: f32) -> i32 {
    (20.0 * scale).ceil() as i32
}

/// A thin line of light around a control of this size, in the ring's colours.
/// `off` is how far away from the control it still is.
pub fn halo(w: i32, h: i32, scale: f32, off: f32) -> Pixmap {
    let room = room(scale);
    let (pw, ph) = ((w + room * 2) as u32, (h + room * 2) as u32);
    let mut out = Pixmap::new(pw, ph).unwrap();
    let (cx, cy) = (pw as f32 / 2.0, ph as f32 / 2.0);
    // A little air between the control and the line.
    let (half_w, half_h) = (w as f32 / 2.0 + 2.0 * scale + off, h as f32 / 2.0 + 2.0 * scale + off);
    let round = (10.0 * scale + off).min(half_h).min(half_w);
    let (outside, inside, thin) = (13.0 * scale, 9.0 * scale, 0.8 * scale);
    let pixels = out.pixels_mut();
    for y in 0..ph {
        for x in 0..pw {
            let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let (qx, qy) = (px.abs() - half_w + round, py.abs() - half_h + round);
            // How far this pixel is from the line. Less than 0 is inside it.
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - round;
            if d > outside || d < -inside {
                continue;
            }
            let glow = if d > 0.0 { 0.38 * (1.0 - d / outside).powf(2.4) } else { 0.20 * (1.0 + d / inside).powi(2) };
            let line = (thin + 0.5 - d.abs()).clamp(0.0, 1.0);
            let cover = line + glow * (1.0 - line);
            if cover > 0.003 {
                let along = (px / half_w + py / half_h) / 4.0 + 0.5;
                let [r, g, b] = ring_colour(along.clamp(0.0, 1.0) * 0.5);
                pixels[(y * pw + x) as usize] = ColorU8::from_rgba(r, g, b, (cover * 255.0) as u8).premultiply();
            }
        }
    }
    out
}

/// The dark pill behind a label. `text` is how much of each pixel the words cover.
pub fn label(text: &[u8], w: u32, h: u32, scale: f32) -> Pixmap {
    let pad = (18. * scale) as u32;
    let (pw, ph) = (w + pad * 2, h + pad);
    let mut out = Pixmap::new(pw, ph).unwrap();
    let shape = rounded(1., 1., pw as f32 - 2., ph as f32 - 2., ph as f32);
    out.fill_path(&shape, &paint(10, 10, 10, 242), FillRule::Winding, Transform::identity(), None);
    out.stroke_path(&shape, &paint(90, 90, 90, 255), &line(1.), Transform::identity(), None);
    let mut words = Pixmap::new(w.max(1), h.max(1)).unwrap();
    for (p, a) in words.pixels_mut().iter_mut().zip(text) {
        *p = ColorU8::from_rgba(255, 255, 255, *a).premultiply();
    }
    out.draw_pixmap(pad as i32, (pad / 2) as i32, words.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    out
}
