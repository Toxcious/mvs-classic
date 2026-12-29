//! The wheel, pointer and nameplate behind the clock's text. One untextured mesh in HUD pixels.

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::element::MeshVertex;

use super::{BAR_H, BAR_Y, BURST_TICKS, CardLine, GOLD, Plate, Rgba, Shown, TEXT_X, WHITE, blend};

pub(super) const INK: Rgba = [0.004, 0.009, 0.027, 1.0];
const HUB: Rgba = [0.007, 0.014, 0.038, 1.0];
const WEDGES: [Rgba; 3] = [[0.01, 0.62, 1.0, 1.0], [0.51, 0.065, 0.96, 1.0], [1.0, 0.19, 0.018, 1.0]];
const NOTCH: f64 = TAU / 9.0;
pub(super) type Point = [f64; 2];

/// What identifies a plate while the reel, timer and sounds are idle apart from the time bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Still {
    pub centre: Point,
    pub dpi: f64,
    pub name: Shown,
    pub also: Option<usize>,
}

pub(super) struct Badge {
    pub(super) centre: Point,
    pub(super) dpi: f64,
    pub(super) quads: Vec<[MeshVertex; 4]>,
}

pub(super) fn radial([x, y]: Point, angle: f64, radius: f64) -> Point {
    let (s, c) = angle.sin_cos();
    [x + radius * c, y + radius * s]
}

impl Badge {
    pub(super) fn quad(&mut self, points: [Point; 4], top: Rgba, bottom: Rgba) {
        let [cx, cy] = self.centre;
        let vertex =
            |[x, y]: Point, color| MeshVertex { pos: [cx + x * self.dpi, cy + y * self.dpi], uv: [0.0; 2], color };
        let [a, b, c, d] = points;
        self.quads.push([vertex(a, top), vertex(b, top), vertex(c, bottom), vertex(d, bottom)]);
    }

    /// Vertical strips share edges so the translucent wash never doubles up at the joins.
    fn wash(&mut self, half: f64, accent: Rgba) {
        let scale = half / 165.0;
        let ink = |alpha| [INK[0], INK[1], INK[2], alpha];
        // Keep the entire line on dark ink. Each point has its own interval on the end of the wash.
        for side in [-1.0, 1.0] {
            let along = |x| side * x * scale;
            let at = |x, y| [along(x), y];
            let top = if side < 0.0 { -25.0 } else { -28.0 };
            let spine = 141.0;
            self.quad([at(0.0, -26.0), at(0.0, 25.0), at(50.0, -26.0), at(50.0, 25.0)], ink(0.79), ink(0.79));
            self.quad([at(50.0, -26.0), at(50.0, 25.0), at(spine, top), at(spine, 25.0)], ink(0.79), ink(0.60));
            let tips: &[[f64; 3]] = if side < 0.0 {
                &[
                    [155.0, -20.0, -13.0],
                    [151.0, -6.0, -3.0],
                    [165.0, 5.0, 11.0],
                    [161.0, 23.0, 20.0],
                    [150.0, 29.0, 25.0],
                ]
            } else {
                &[
                    [151.0, -29.0, -23.0],
                    [164.0, -26.0, -12.0],
                    [153.0, -13.0, -4.0],
                    [162.0, -6.0, 2.0],
                    [152.0, 5.0, 9.0],
                    [149.0, 17.0, 18.0],
                    [156.0, 26.0, 25.0],
                ]
            };
            let mut start = top;
            for &[x, y, end] in tips {
                let tip = at(x, y);
                self.quad([at(spine, start), at(spine, end), tip, tip], ink(0.60), ink(0.60 - (x - spine) * 0.017));
                start = end;
            }
            // A small halftone patch fades toward the type.
            for col in 0..7 {
                let fade = 1.0 - f64::from(col) / 7.0;
                let r = 1.9 * fade;
                let mut color = blend(accent, INK, 0.60);
                color[3] = 0.40 * fade;
                for row in 0..7 {
                    let y = f64::from(row) * 4.7 - 16.0 + f64::from(col % 2) * 2.35;
                    let x = along(125.0) - side * f64::from(col) * 4.7 - y * 0.18;
                    self.quad([[x - r, y], [x, y - r], [x, y + r], [x + r, y]], color, color);
                }
            }
        }
        let mut slash = |points: [Point; 3], strength| {
            let [a, b, c] = points.map(|[x, y]| [x * scale, y]);
            let mut color = accent;
            color[3] = strength;
            self.quad([a, b, a, c], color, color);
        };
        slash([[128.0, -16.0], [161.0, -31.0], [139.0, -14.0]], 0.77);
        slash([[139.0, -14.0], [157.0, -21.0], [137.0, -8.0]], 0.77);
        slash([[137.0, 10.0], [160.0, 16.0], [142.0, 15.0]], 0.48);
        slash([[-161.0, -17.0], [-138.0, -10.0], [-149.0, -7.0]], 0.65);
        slash([[-162.0, 25.0], [-129.0, 16.0], [-148.0, 17.0]], 0.65);
    }

    /// A disk with a pixel of falloff around the silhouette.
    pub(super) fn disk(&mut self, c: Point, r: f64, color: Rgba) {
        let clear = [color[0], color[1], color[2], 0.0];
        let mut a = [c[0] + r, c[1]];
        let mut edge = [a[0] + 1.0 / self.dpi, c[1]];
        for k in 1..=48 {
            let turn = f64::from(k) * TAU / 48.0;
            let b = radial(c, turn, r);
            let outer = radial(c, turn, r + 1.0 / self.dpi);
            self.quad([c, c, a, b], color, color);
            self.quad([a, b, edge, outer], color, clear);
            (a, edge) = (b, outer);
        }
    }

    fn star(&mut self, c: Point, r: f64, angle: f64, color: Rgba) {
        for k in 0..5 {
            let a = angle + (f64::from(k) - 0.25) * TAU / 5.0;
            let side = |s| radial(c, a + s * TAU / 10.0, r * 0.47);
            let tip = radial(c, a, r);
            self.quad([tip, side(1.0), side(-1.0), c], color, color);
        }
    }

    /// One notch per name. The three tier colours give way to shades of the winning tier on landing.
    fn wheel(&mut self, c: Point, line: CardLine, accent: Rgba) {
        let turn = -NOTCH * line.reel.map_or(0.0, |r| r.remaining);
        let winner = match line.reel.and_then(|r| mvs_mutators::ALL.get(r.winner)).map(|m| m.tier) {
            Some(mvs_mutators::Tier::Chaos) => 2,
            Some(mvs_mutators::Tier::Wild) => 1,
            _ => 0,
        };
        let shades = [accent, blend(accent, INK, 0.85), blend(accent, INK, 0.50), WHITE];
        self.disk(c, 18.0, INK);
        for k in 0_u8..9 {
            let a = turn + f64::from(k) * NOTCH;
            let i = usize::from(k);
            let color = if line.reel.is_some() { WEDGES[(i + winner) % 3] } else { shades[i % 4] };
            for p in 0..5 {
                let edge = |i| radial(c, a + (f64::from(i) / 5.0 - 0.5) * (NOTCH - 0.10), 16.3);
                self.quad([c, c, edge(p), edge(p + 1)], color, color);
            }
        }
        self.disk(c, 11.6, HUB);
        if line.count.is_none() {
            self.star(c, 9.3, turn, accent);
        }
        let [x, y] = c;
        let tip = [x + 9.0, y];
        self.quad([tip, [x + 21.0, y - 6.0], tip, [x + 21.0, y + 6.0]], INK, INK);
        let point = [x + 12.0, y];
        self.quad([point, [x + 20.0, y - 3.6], point, [x + 20.0, y + 3.6]], WHITE, WHITE);
    }

    /// A short spray of confetti from both ends of the plate, clear of the text.
    fn burst(&mut self, x: f64, t: f64, color: Rgba) {
        let q = t / BURST_TICKS;
        for i in 0..14 {
            let k = f64::from(i % 7);
            let side = if i < 7 { -1.0 } else { 1.0 };
            let reach = (1.0 - (1.0 - q).powi(2)) * (if i % 2 == 0 { 78.0 } else { 48.0 });
            let a = (k - 3.0) * 0.4;
            let p = [side * (x - 10.0 + reach * a.cos()), reach * a.sin()];
            let mut ink = match i % 3 {
                0 => color,
                1 => GOLD,
                _ => WHITE,
            };
            ink[3] = 1.0 - q * q;
            let at = |j| radial(p, a + t * 0.14 + f64::from(j) * TAU / 4.0, if j % 2 == 0 { 9.0 } else { 3.0 });
            self.quad([at(0), at(1), at(3), at(2)], ink, ink);
        }
    }
}

/// The origin is the centre of the card. The text, time bar and badge share the same column centres.
pub(super) fn draw(centre: Point, dpi: f64, plate: Plate, line: CardLine, accent: Rgba) -> Arc<Vec<[MeshVertex; 4]>> {
    let mut b = Badge { centre, dpi, quads: Vec::with_capacity(400) };
    let hub = [plate.icon, -8.0];
    b.wash(plate.half, accent);
    if let Some(t) = line.motion.burst {
        let q = t / BURST_TICKS;
        let mut flare = accent;
        flare[3] = (1.0 - q).powi(2);
        b.star(hub, 37.0 + q * 9.0, -0.15, flare);
        b.star(hub, 31.0 + q * 9.0, 0.47, blend(flare, [1.0, 1.0, 1.0, flare[3]], 0.55));
        b.burst(plate.half, t, accent);
    }
    if line.also.is_some() {
        let mid = TEXT_X;
        let color = [1.0, 1.0, 1.0, 0.34];
        b.quad([[mid, -19.0], [mid + 1.0, -19.0], [mid - 1.0, 18.0], [mid, 18.0]], color, color);
    }
    let track = [INK[0], INK[1], INK[2], 0.5];
    let x = TEXT_X - plate.bar / 2.0;
    let y = BAR_Y - BAR_H / 2.0;
    b.quad([[x, y], [x + plate.bar, y], [x, y + BAR_H], [x + plate.bar, y + BAR_H]], track, track);
    b.wheel(hub, line, accent);
    Arc::new(b.quads)
}
