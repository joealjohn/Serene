//! What the bar turns into when it has to leave a spot free: a small drop of
//! the notch, with Serene's ring in it. It slowly changes its shape.
use crate::ring::{self, Ring};
use eframe::egui::{lerp, vec2, Color32, Mesh, Painter, Pos2, Rect, Vec2};
use serene_windows::draw::ring_colour;
use std::f32::consts::TAU;

pub const RADIUS: f32 = 25.0;
const PARTS: u32 = 160;

/// How far the edge is in this direction. Slow waves that never line up the
/// same way twice, so it looks like a liquid.
fn edge(angle: f32, t: f32) -> f32 {
    0.94 + 0.04 * (angle * 2.0 + t * 0.9).sin() + 0.026 * (angle * 3.0 - t * 1.3).sin() + 0.012 * (angle * 5.0 + t * 1.9).sin()
}

/// `t` is the time in seconds, and `strength` goes from 0 to 1.
pub fn paint(p: &Painter, centre: Pos2, radius: f32, t: f32, strength: f32, inside: Ring) {
    // Each row is (distance from the edge, colour), from the inside out.
    let band = |rows: &dyn Fn(f32) -> [(f32, Color32); 7]| {
        let mut m = Mesh::default();
        for i in 0..=PARTS {
            let part = (i % PARTS) as f32 / PARTS as f32;
            let angle = part * TAU;
            let far = radius * edge(angle, t);
            for (off, colour) in rows(part) {
                m.colored_vertex(centre + vec2(angle.cos(), angle.sin()) * (far + off).max(0.0), colour.gamma_multiply(strength));
            }
        }
        for i in 0..PARTS {
            for j in 0..6 {
                let (a, b) = (i * 7 + j, (i + 1) * 7 + j);
                m.add_triangle(a, a + 1, b);
                m.add_triangle(a + 1, b + 1, b);
            }
        }
        p.add(m);
    };
    let light = |part: f32| {
        let [r, g, b] = ring_colour((part + t * 0.12).fract());
        Color32::from_rgb(r, g, b)
    };
    let none = Color32::TRANSPARENT;
    band(&|part| {
        let c = light(part);
        [(-4.0, c.gamma_multiply(0.5)), (0.0, c.gamma_multiply(0.42)), (2.0, c.gamma_multiply(0.22)), (4.5, c.gamma_multiply(0.09)), (8.0, c.gamma_multiply(0.02)), (10.0, none), (10.0, none)]
    });
    band(&|part| {
        let c = light(part);
        let deep = Color32::BLACK.lerp_to_gamma(c, 0.16);
        [(-radius * 2.0, Color32::BLACK), (-radius * 0.42, Color32::BLACK), (-3.0, deep), (-1.5, Color32::BLACK.lerp_to_gamma(c, 0.3)), (-0.7, c), (0.1, c), (0.9, none)]
    });
    let mut p = p.clone();
    p.multiply_opacity(strength);
    ring::paint(&p, centre, radius * 0.46, inside);
}

/// From the bar to the blob: the black shape, how much of it, and how much of the blob.
pub fn between(bar: Rect, blob: Pos2, part: f32) -> (Rect, f32, f32) {
    let size = vec2(lerp(bar.width()..=RADIUS * 1.7, part), lerp(bar.height()..=RADIUS * 1.7, part));
    let centre: Vec2 = (blob - bar.center()) * part;
    let dark = 1.0 - ((part - 0.75) / 0.25).clamp(0.0, 1.0);
    let light = ((part - 0.45) / 0.5).clamp(0.0, 1.0);
    (Rect::from_center_size(bar.center() + centre, size), dark, light)
}
