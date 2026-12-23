//! The glowing ring. It shows what Serene is doing.
use eframe::egui::{Color32, Mesh, Painter, Pos2, Vec2};
use serene_windows::draw::ring_colour;
use std::f32::consts::TAU;

pub const AMBER: Color32 = Color32::from_rgb(255, 194, 75);

#[derive(Clone, Copy)]
pub struct Ring {
    /// How much is filled, from 0 to 1.
    pub fill: f32,
    /// One colour instead of the gradient.
    pub colour: Option<Color32>,
    /// How far the gradient has turned.
    pub turn: f32,
}

const PARTS: usize = 120;
const REST: Color32 = Color32::from_rgb(69, 69, 69);

pub fn paint(p: &Painter, centre: Pos2, radius: f32, r: Ring) {
    let (inner, outer) = (radius * 0.62, radius);
    let mid = (inner + outer) / 2.0;
    let colour = |t: f32| {
        r.colour.unwrap_or_else(|| {
            let [a, b, c] = ring_colour(t + r.turn);
            Color32::from_rgb(a, b, c)
        })
    };
    // Each band is (distance from the centre, strength). Fading bands give the
    // glow and the smooth edges without any image.
    let band = |rows: &[(f32, f32)], lit_only: bool| {
        let mut m = Mesh::default();
        for i in 0..=PARTS {
            let t = i as f32 / PARTS as f32;
            let lit = t <= r.fill + 0.0001;
            let c = if lit { colour(t) } else { REST };
            // Start at the top and go clockwise.
            let (s, k) = (t * TAU - TAU / 4.0).sin_cos();
            for (d, a) in rows {
                let a = if lit_only && !lit { 0.0 } else { *a };
                m.colored_vertex(centre + Vec2::new(k, s) * *d, c.gamma_multiply(a));
            }
        }
        let n = rows.len() as u32;
        for i in 0..PARTS as u32 {
            for j in 0..n - 1 {
                let (a, b) = (i * n + j, (i + 1) * n + j);
                m.add_triangle(a, a + 1, b);
                m.add_triangle(a + 1, b + 1, b);
            }
        }
        p.add(m);
    };
    band(&[(inner - 5.0, 0.0), (mid, 0.16), (outer + 1.5, 0.08), (outer + 4.0, 0.0)], true);
    band(&[(inner - 0.6, 0.0), (inner + 0.6, 1.0), (outer - 0.6, 1.0), (outer + 0.6, 0.0)], false);
}
