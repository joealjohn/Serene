//! The water behind setup: bright at the surface, dark at the bottom, with a
//! rope that shows how far you've come.
use eframe::egui::*;
use serene_windows::draw;
use std::time::Instant;

const ROPE: f32 = 54.0;
const TOP: f32 = 64.0;
const BOTTOM: f32 = 476.0;
const BUBBLES: usize = 34;

pub struct Sea {
    depth: f32,
    began: Instant,
    last: Instant,
    still: bool,
    diver: Option<(TextureHandle, Vec2, Vec2)>,
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> Color32 {
    let m = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    Color32::from_rgb(m(0), m(1), m(2))
}

/// The same number for the same bubble, every time.
fn chance(i: usize, k: u32) -> f32 {
    let n = (i as u32).wrapping_mul(2_654_435_761).wrapping_add(k.wrapping_mul(1_597_334_677));
    let n = (n ^ (n >> 15)).wrapping_mul(2_246_822_519);
    ((n ^ (n >> 13)) % 10_000) as f32 / 10_000.0
}

impl Sea {
    pub fn new(still: bool) -> Self {
        Sea { depth: 0.0, began: Instant::now(), last: Instant::now(), still, diver: None }
    }

    pub fn paint(&mut self, ui: &Ui, size: Vec2, to: f32) {
        let passed = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        // Most of the way in a third of a second, with a soft landing.
        self.depth = if self.still { to } else { self.depth + (to - self.depth) * (1.0 - (-9.0 * passed).exp()) };
        let (d, time) = (self.depth, if self.still { 0.0 } else { self.began.elapsed().as_secs_f32() });
        let p = ui.painter();

        let (top, bottom) = (mix([26, 150, 112], [4, 34, 26], d), mix([5, 62, 46], [1, 10, 7], d));
        let mut m = Mesh::default();
        for (y, c) in [(0.0, top), (size.y, bottom)] {
            m.colored_vertex(pos2(0.0, y), c);
            m.colored_vertex(pos2(size.x, y), c);
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        p.add(m);

        // Light from above, which doesn't reach far.
        let light = (1.0 - d * 1.5).max(0.0);
        for i in 0..5 {
            let x = 90.0 + i as f32 * 150.0 + (time * 0.25 + i as f32 * 1.7).sin() * 16.0;
            let (wide, lean) = (36.0 + 26.0 * chance(i, 9), -110.0);
            let mut m = Mesh::default();
            let c = Color32::from_white_alpha((20.0 * light) as u8);
            m.colored_vertex(pos2(x, 0.0), c);
            m.colored_vertex(pos2(x + wide, 0.0), c);
            m.colored_vertex(pos2(x + lean, 420.0), Color32::TRANSPARENT);
            m.colored_vertex(pos2(x + lean + wide * 2.2, 420.0), Color32::TRANSPARENT);
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 2, 3);
            p.add(m);
        }

        // Bubbles rise, and rush past while you go down.
        for i in 0..BUBBLES {
            let near = 0.35 + 0.65 * chance(i, 1);
            let tall = size.y + 40.0;
            let y = (chance(i, 2) * tall - time * (14.0 + 30.0 * near) - d * 1500.0 * near).rem_euclid(tall) - 20.0;
            let x = chance(i, 3) * size.x + (time * 0.9 + i as f32).sin() * 5.0 * near;
            p.circle_stroke(pos2(x, y), 1.2 + 3.4 * near * chance(i, 4), Stroke::new(1.0, Color32::from_white_alpha((58.0 * near) as u8)));
        }

        p.line_segment([pos2(ROPE, 0.0), pos2(ROPE, size.y)], Stroke::new(1.5, Color32::from_white_alpha(80)));
        for i in 0..=20 {
            let part = i as f32 / 20.0;
            let y = TOP + (BOTTOM - TOP) * part;
            let half = if i % 5 == 0 { 8.0 } else { 4.0 };
            let ink = Color32::from_white_alpha(if part <= d + 0.01 { 230 } else { 70 });
            p.line_segment([pos2(ROPE - half, y), pos2(ROPE + half, y)], Stroke::new(1.5, ink));
        }
        let (picture, full, tip) = self.diver.get_or_insert_with(|| {
            let (pic, x, y) = draw::diver_down(2.0);
            let size = [pic.width() as usize, pic.height() as usize];
            let image = ColorImage::from_rgba_premultiplied(size, pic.data());
            (ui.ctx().load_texture("diver", image, TextureOptions::LINEAR), vec2(size[0] as f32, size[1] as f32) / 2.0, vec2(x, y) / 2.0)
        });
        let sway = (time * 1.3).sin() * 1.5;
        let at = pos2(ROPE, TOP + (BOTTOM - TOP) * d + sway) - *tip;
        p.image(picture.id(), Rect::from_min_size(at, *full), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
}
