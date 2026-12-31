//! (the port's own) Christmas lights on the Festiversus menu: a string that hangs in from above the top of the screen,
//! and the bulbs buried in the PLAY! button's snow (`play_online.rs`). Each is a C9 bulb drawn as coloured quads: a
//! dark ribbed socket, glass that glows hot round its filament and darker at its sides with a highlight down one side,
//! and a soft bloom of its colour round it. Every bulb twinkles slowly on a clock of its own; places, gaps, sags and
//! colours are random from a fixed seed, so no two swags or gaps match and the string looks the same each visit.
//! Some bulbs now and then swell softly brighter and fade back, each at random times of its own.

use std::f64::consts::PI;

use crate::element::MeshVertex;

/// The menu background they show on: Festiversus (`UiSettings::menu_background`).
pub const FESTIVERSUS: &str = mvs_settings::MENU_BACKGROUND_FESTIVERSUS;

pub type Quad = [MeshVertex; 4];

/// The bulbs' glass colours (linear), in no order.
const COLOURS: [[f64; 3]; 5] =
    [[1.0, 0.09, 0.05], [0.08, 0.85, 0.20], [0.10, 0.32, 1.0], [1.0, 0.60, 0.04], [0.60, 0.12, 1.0]];
/// The glass's length and widest half width, the socket's length and half width (bulb units).
const GLASS: f64 = 11.0;
const GLASS_HALF: f64 = 3.9;
const SOCKET: f64 = 4.5;
const SOCKET_HALF: f64 = 1.85;
const SOCKET_COLOUR: [f64; 3] = [0.006, 0.028, 0.011];
const WIRE: [f64; 4] = [0.006, 0.02, 0.009, 1.0];

/// A small seeded generator (splitmix64): the same lights every run.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }

    /// 0..1
    pub fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

/// One bulb: where its socket's top hangs (pixels), the way it points (radians from straight down, positive turns
/// its tip to the left), its pixels per bulb unit, its colour, and its twinkle's clock.
#[derive(Clone, Copy, Debug)]
pub struct Bulb {
    pub at: [f64; 2],
    pub angle: f64,
    pub scale: f64,
    pub colour: [f64; 3],
    pub phase: f64,
    pub speed: f64,
}

impl Bulb {
    /// A bulb of a colour other than `last`'s (its index back in `last`), its clock from `rng`.
    pub fn random(rng: &mut Rng, at: [f64; 2], angle: f64, scale: f64, last: &mut usize) -> Bulb {
        let mut c = (rng.unit() * COLOURS.len() as f64) as usize % COLOURS.len();
        if c == *last {
            c = (c + 1 + (rng.unit() * (COLOURS.len() - 1) as f64) as usize) % COLOURS.len();
        }
        *last = c;
        Bulb { at, angle, scale, colour: COLOURS[c], phase: rng.range(0.0, 100.0), speed: rng.range(0.3, 0.7) }
    }

    /// Its brightness at `t` s, 0.75..1.3: two slow waves of unrelated lengths, so it never repeats a beat, and its
    /// swells.
    pub fn twinkle(&self, t: f64) -> f64 {
        let v =
            0.5 + 0.25 * (self.speed * t + self.phase).sin() + 0.25 * (1.04 * self.speed * t + 2.3 * self.phase).sin();
        0.75 + 0.25 * v + 0.3 * self.swell(t)
    }

    /// Its swell at `t` s, 0..1: a little under half the bulbs (picked by their own seed) have one. Its time is cut
    /// into slots of a length of its own (7 to 16 s, at an offset of its own); a slot's own seed says whether it
    /// swells (a little over half do), where in the slot, for how long (two to four fifths of it) and how
    /// strongly, so the swells come at no beat and no two bulbs keep time. A slow rise and fall.
    fn swell(&self, t: f64) -> f64 {
        // (its seed from its phase, so the bulbs' draws from the string's generator are as before)
        let seed = self.phase.to_bits();
        let mut r = Rng::new(seed);
        if r.unit() > 0.45 {
            return 0.0;
        }
        let slot = r.range(7.0, 16.0);
        let x = t.max(0.0) / slot + r.unit();
        let n = x.floor();
        let mut e = Rng::new(seed ^ (n as u64).wrapping_mul(0xd6e8_feb8_6659_fd93));
        if e.unit() > 0.55 {
            return 0.0;
        }
        let len = e.range(0.4, 0.8);
        let s = (x - n - e.range(0.0, 1.0 - len)) / len;
        if !(0.0..1.0).contains(&s) {
            return 0.0;
        }
        e.range(0.45, 1.0) * (PI * s).sin().powi(2)
    }

    /// A point `u` down its length from the socket's top and `v` across (bulb units), in pixels.
    fn place(&self, u: f64, v: f64) -> [f64; 2] {
        let (s, c) = self.angle.sin_cos();
        let k = self.scale;
        [self.at[0] + (v * c - u * s) * k, self.at[1] + (v * s + u * c) * k]
    }

    /// The middle of its glass, where its light comes from, in pixels.
    pub fn light(&self) -> [f64; 2] {
        self.place(SOCKET + 4.5, 0.0)
    }
}

fn vert(pos: [f64; 2], c: [f64; 3], a: f64) -> MeshVertex {
    MeshVertex { pos, uv: [0.0; 2], color: [c[0], c[1], c[2], a] }
}

/// A soft disc of `colour` round `at`, `radius` across: its alpha by the distance from the middle as a share of it.
pub fn glow(out: &mut Vec<Quad>, at: [f64; 2], radius: f64, colour: [f64; 3], fall: impl Fn(f64) -> f64) {
    const RINGS: [f64; 5] = [0.0, 0.18, 0.38, 0.65, 1.0];
    const SIDES: usize = 12;
    // (the ring's alphas and the sides' directions once, not at each corner)
    let alpha = RINGS.map(fall);
    let dir: [[f64; 2]; SIDES + 1] = std::array::from_fn(|k| {
        let a = 2.0 * PI * k as f64 / SIDES as f64;
        [a.cos(), a.sin()]
    });
    let p = |r: f64, k: usize| [at[0] + dir[k][0] * r * radius, at[1] + dir[k][1] * r * radius];
    for i in 0..RINGS.len() - 1 {
        let (r0, r1) = (RINGS[i], RINGS[i + 1]);
        let (a0, a1) = (alpha[i], alpha[i + 1]);
        for k in 0..SIDES {
            out.push([
                vert(p(r0, k), colour, a0),
                vert(p(r0, k + 1), colour, a0),
                vert(p(r1, k), colour, a1),
                vert(p(r1, k + 1), colour, a1),
            ]);
        }
    }
}

/// The bulb's bloom at its twinkle `tw`: a wide faint halo of its colour, then a hot paler one hugging the glass.
pub fn bloom(out: &mut Vec<Quad>, b: &Bulb, tw: f64) {
    let r = 64.0 / 1.9 * b.scale;
    let fall = |f: f64| {
        let d = f * 64.0;
        if f >= 1.0 { 0.0 } else { tw * (0.5 * (-(d / 11.0).powi(2)).exp() + 0.16 * (-(d / 32.0).powi(2)).exp()) }
    };
    glow(out, b.light(), r, b.colour, fall);
    let hot: [f64; 3] = std::array::from_fn(|i| b.colour[i] * 0.75 + 0.25);
    let near = |f: f64| if f >= 1.0 { 0.0 } else { tw * 0.32 * (-(f * 2.2).powi(2)).exp() };
    glow(out, b.light(), 14.0 / 1.9 * b.scale, hot, near);
}

/// The glass's half width at `u` past the socket (bulb units): it swells to its widest a third down, then narrows
/// to a rounded point.
fn half_width(u: f64) -> f64 {
    let t = (u / GLASS).clamp(0.0, 1.0);
    let f = if t < 0.34 {
        0.62 + 0.38 * (PI / 2.0 * t / 0.34).sin()
    } else {
        ((1.0 - t) / 0.66).clamp(0.0, 1.0).powf(0.62)
    };
    GLASS_HALF * f
}

/// The glass's shading at (`u` past the socket, `v` across, as a share of the half width there), the same for every
/// bulb: its hot core, its darker edge, the streak, the spark and the rim (`glass_colour`).
fn glass_terms(u: f64, v: f64) -> [f64; 5] {
    let w = half_width(u).max(0.1);
    let va = v * w;
    let rr = ((u - 4.2).powi(2) / 9.0 + va * va / 2.6).sqrt();
    let core = (-rr * rr * 1.3).exp();
    let edge = v.abs().min(1.0).powf(2.2);
    let up = if u > 0.6 { 1.0 } else { 0.0 };
    // (a long soft streak down the lit side, a small sharp spark near its top, a thin rim on the other side)
    let streak = (-((v + 0.55) / 0.13).powi(2) - ((u - 3.6) / 2.4).powi(2)).exp() * up;
    let spark = (-((v + 0.45) / 0.12).powi(2) - ((u - 1.7) / 0.7).powi(2)).exp() * up;
    let rim = (-((v - 0.86) / 0.1).powi(2)).exp() * (u / GLASS * PI).sin().max(0.0);
    [core, edge, streak, spark, rim]
}

/// The glass's rows down its length and columns across (the highlight's own column at -0.48).
const GLASS_US: [f64; 11] = [0.0, 0.9, 1.7, 2.6, 3.6, 4.8, 6.2, 7.6, 8.9, 10.0, GLASS];
const GLASS_VS: [f64; 11] = [-1.0, -0.8, -0.66, -0.55, -0.44, -0.25, 0.05, 0.4, 0.74, 0.86, 1.0];

/// `glass_terms` at each row and column of the glass, then at its rounded point (GLASS, 0).
type GlassGrid = ([[[f64; 5]; 11]; 11], [f64; 5]);

/// The `GlassGrid`, made once.
fn glass_grid() -> &'static GlassGrid {
    static GRID: std::sync::OnceLock<GlassGrid> = std::sync::OnceLock::new();
    GRID.get_or_init(|| {
        let grid = std::array::from_fn(|i| std::array::from_fn(|j| glass_terms(GLASS_US[i], GLASS_VS[j])));
        (grid, glass_terms(GLASS, 0.0))
    })
}

/// The glass's colour and alpha of the bulb `b` at its twinkle `tw` where its shading is `terms` (`glass_terms`).
fn glass_colour(b: &Bulb, tw: f64, terms: &[f64; 5]) -> ([f64; 3], f64) {
    let [core, edge, streak, spark, rim] = *terms;
    let c = std::array::from_fn(|i| {
        let lit = b.colour[i] * (0.32 + 1.55 * core) + core.powi(2) * 0.6;
        let g = lit * tw * (1.0 - 0.62 * edge);
        (g + streak * 0.42 + spark * 0.75 + rim * (0.2 + 0.35 * b.colour[i]) * tw).min(1.0)
    });
    (c, 1.0)
}

/// The bulb's quads at its twinkle `tw`: its socket (unless `socket` is false, where the bulb is buried to its glass),
/// then its glass, each edge softened over about a pixel.
pub fn bulb(out: &mut Vec<Quad>, b: &Bulb, tw: f64, socket: bool) {
    let feather = 0.9 / b.scale;
    if socket {
        // dark ribbed plastic with a soft sheen up one side, its collar darkest where the glass sits in it and lit
        // a little by the glass
        const US: [f64; 6] = [-0.5, 1.0, 2.1, 3.2, 4.1, SOCKET + 0.2];
        let shade = |u: f64, v: f64| -> [f64; 3] {
            let rib = 0.75 + 0.25 * (u * 2.9).cos();
            let sheen = 1.3 * (-((v + 0.5) / 0.3).powi(2)).exp();
            let collar = 1.0 - 0.55 * (-((u - 4.1) / 0.5).powi(2)).exp();
            let foot = ((u - 3.0) / 1.7).clamp(0.0, 1.0) * 0.1 * tw;
            std::array::from_fn(|i| SOCKET_COLOUR[i] * rib * (1.0 + sheen) * collar + b.colour[i] * foot)
        };
        const VS: [f64; 5] = [-1.0, -0.72, -0.25, 0.4, 1.0];
        for w in US.windows(2) {
            let (u0, u1) = (w[0], w[1]);
            let h = |u: f64| SOCKET_HALF + 0.25 * u / SOCKET;
            for p in VS.windows(2) {
                let (v0, v1) = (p[0], p[1]);
                out.push([
                    vert(b.place(u0, v0 * h(u0)), shade(u0, v0), 1.0),
                    vert(b.place(u0, v1 * h(u0)), shade(u0, v1), 1.0),
                    vert(b.place(u1, v0 * h(u1)), shade(u1, v0), 1.0),
                    vert(b.place(u1, v1 * h(u1)), shade(u1, v1), 1.0),
                ]);
            }
            for side in [-1.0, 1.0] {
                let c0 = shade(u0, side);
                let c1 = shade(u1, side);
                out.push([
                    vert(b.place(u0, side * h(u0)), c0, 1.0),
                    vert(b.place(u1, side * h(u1)), c1, 1.0),
                    vert(b.place(u0, side * (h(u0) + feather)), c0, 0.0),
                    vert(b.place(u1, side * (h(u1) + feather)), c1, 0.0),
                ]);
            }
        }
    }
    // the glass: rows down its length, columns across, its colours from the shading made once (`glass_grid`)
    const US: [f64; 11] = GLASS_US;
    const VS: [f64; 11] = GLASS_VS;
    let (grid, tip) = glass_grid();
    let colour: [[([f64; 3], f64); 11]; 11] =
        std::array::from_fn(|i| std::array::from_fn(|j| glass_colour(b, tw, &grid[i][j])));
    let g = |u: f64| u + SOCKET;
    for i in 0..US.len() - 1 {
        let (u0, u1) = (US[i], US[i + 1]);
        let (w0, w1) = (half_width(u0), half_width(u1));
        for j in 0..VS.len() - 1 {
            let (v0, v1) = (VS[j], VS[j + 1]);
            let (a, ba, c0, d) = (colour[i][j], colour[i][j + 1], colour[i + 1][j], colour[i + 1][j + 1]);
            out.push([
                vert(b.place(g(u0), v0 * w0), a.0, a.1),
                vert(b.place(g(u0), v1 * w0), ba.0, ba.1),
                vert(b.place(g(u1), v0 * w1), c0.0, c0.1),
                vert(b.place(g(u1), v1 * w1), d.0, d.1),
            ]);
        }
        // (the outer columns are the sides, v -1 and 1)
        for (side, j) in [(-1.0, 0), (1.0, VS.len() - 1)] {
            let (c0, c1) = (colour[i][j].0, colour[i + 1][j].0);
            out.push([
                vert(b.place(g(u0), side * w0), c0, 1.0),
                vert(b.place(g(u1), side * w1), c1, 1.0),
                vert(b.place(g(u0), side * (w0 + feather)), c0, 0.0),
                vert(b.place(g(u1), side * (w1 + feather)), c1, 0.0),
            ]);
        }
    }
    // the rounded point's own soft edge
    let tip = glass_colour(b, tw, tip).0;
    let (a, z) = (b.place(g(US[9]), -half_width(US[9])), b.place(g(US[9]), half_width(US[9])));
    out.push([
        vert(a, tip, 1.0),
        vert(z, tip, 1.0),
        vert(b.place(g(GLASS) + feather, -feather), tip, 0.0),
        vert(b.place(g(GLASS) + feather, feather), tip, 0.0),
    ]);
}

/// A wire along `points` (pixels), `width` across, and per point the bulbs near enough to light it, each with the
/// share of its light that reaches the point at a twinkle of 1: all of it made once, only the twinkles change.
#[derive(Debug)]
pub struct Wire {
    points: Vec<[f64; 2]>,
    width: f64,
    near: Vec<Vec<(usize, f64)>>,
}

impl Wire {
    /// The wire along `points`, `width` across, among `bulbs`.
    pub fn new(points: Vec<[f64; 2]>, width: f64, bulbs: &[Bulb]) -> Wire {
        let near = points
            .iter()
            .map(|p| {
                bulbs
                    .iter()
                    .enumerate()
                    .filter_map(|(k, b)| {
                        let r = (p[0] - b.at[0]).hypot(p[1] - b.at[1]) / (5.5 * b.scale);
                        (r < 2.5).then(|| (k, 0.28 * (-r * r).exp()))
                    })
                    .collect()
            })
            .collect();
        Wire { points, width, near }
    }
}

/// The wire `w`'s quads, its edges softened over a pixel, lit by the `bulbs` near it at their twinkles `tw`.
pub fn wire(out: &mut Vec<Quad>, w: &Wire, bulbs: &[Bulb], tw: &[f64]) {
    let (points, width) = (&w.points, w.width);
    let normal = |i: usize| {
        let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(points.len() - 1)]);
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let l = x.hypot(y).max(1e-6);
        [-y / l, x / l]
    };
    let lit = |i: usize, base: [f64; 3]| -> [f64; 3] {
        let mut c = base;
        for &(b, share) in &w.near[i] {
            let a = share * tw[b];
            for (k, x) in c.iter_mut().enumerate() {
                *x += bulbs[b].colour[k] * a;
            }
        }
        c
    };
    let c = [WIRE[0], WIRE[1], WIRE[2]];
    let sheen = [0.035, 0.07, 0.045];
    let off = |i: usize, d: f64| {
        let n = normal(i);
        [points[i][0] + n[0] * d, points[i][1] + n[1] * d]
    };
    let h = width / 2.0;
    // (bands from one side to the other: soft edge, the sheen side, the body, soft edge; each its two sides' offset,
    // colour and alpha)
    type Side = (f64, [f64; 3], f64);
    let bands: [(Side, Side); 4] = [
        ((-h - 1.0, c, 0.0), (-h, sheen, 1.0)),
        ((-h, sheen, 1.0), (-h * 0.2, c, 1.0)),
        ((-h * 0.2, c, 1.0), (h, c, 1.0)),
        ((h, c, 1.0), (h + 1.0, c, 0.0)),
    ];
    for i in 0..points.len().saturating_sub(1) {
        for &((d0, c0, a0), (d1, c1, a1)) in &bands {
            out.push([
                vert(off(i, d0), lit(i, c0), a0),
                vert(off(i + 1, d0), lit(i + 1, c0), a0),
                vert(off(i, d1), lit(i, c1), a1),
                vert(off(i + 1, d1), lit(i + 1, c1), a1),
            ]);
        }
    }
}

/// The points of a rope `length` long hung between `a` and `b` (pixels, y down): a catenary through both, by `n`
/// steps across. A rope shorter than the gap between them is drawn taut.
fn catenary(a: [f64; 2], b: [f64; 2], length: f64, n: usize) -> Vec<[f64; 2]> {
    let (h, v) = (b[0] - a[0], a[1] - b[1]);
    let chord = h.hypot(v);
    let line = |s: f64| [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s];
    if h.abs() < 1e-6 || length <= chord * 1.0001 {
        return (0..=n).map(|i| line(i as f64 / n as f64)).collect();
    }
    // (y up: Y = p cosh((x - x0) / p) + c; p from sqrt(L^2 - v^2) = 2 p sinh(h / 2p), by halving)
    let want = (length * length - v * v).sqrt();
    let (mut lo, mut hi) = (h.abs() * 1e-3, h.abs() * 1e3);
    for _ in 0..80 {
        let p = (lo * hi).sqrt();
        if 2.0 * p * (h.abs() / (2.0 * p)).sinh() > want { lo = p } else { hi = p }
    }
    let p = (lo * hi).sqrt() * h.signum();
    let x0 = 0.5 * (a[0] + b[0]) - p * (v / length).atanh();
    let c = -a[1] - p * ((a[0] - x0) / p).cosh();
    (0..=n)
        .map(|i| {
            let x = a[0] + h * i as f64 / n as f64;
            [x, -(p * ((x - x0) / p).cosh() + c)]
        })
        .collect()
}

/// A string of lights laid out: its bulbs and its wires, made once for a place on the screen (`Lights::quads` draws
/// it at a time).
#[derive(Debug)]
pub struct Lights {
    bulbs: Vec<Bulb>,
    wires: Vec<Wire>,
}

impl Lights {
    /// The string hung over the top of a screen whose top left is `origin` and that is `size` pixels: a garland in
    /// three swags across the top and a short drop at each corner to a hook off the side. It hangs behind the
    /// screen's widgets; no bulb hangs where one of the rectangles in `keep_clear` (pixels: left, top, right,
    /// bottom) would hide it.
    pub fn top_string(origin: [f64; 2], size: [f64; 2], keep_clear: &[[f64; 4]]) -> Lights {
        top_string(origin, size, keep_clear)
    }

    /// Its quads at `t` s into `out` (emptied first): the blooms, the wires, the bulbs.
    pub fn quads(&self, t: f64, out: &mut Vec<Quad>) {
        out.clear();
        let tw: Vec<f64> = self.bulbs.iter().map(|b| b.twinkle(t)).collect();
        for (b, &tw) in self.bulbs.iter().zip(&tw) {
            bloom(out, b, tw);
        }
        for w in &self.wires {
            wire(out, w, &self.bulbs, &tw);
        }
        for (b, &tw) in self.bulbs.iter().zip(&tw) {
            bulb(out, b, tw, true);
        }
    }
}

/// `Lights::top_string`.
fn top_string(origin: [f64; 2], size: [f64; 2], keep_clear: &[[f64; 4]]) -> Lights {
    let k = size[1] / 1080.0;
    let at = |x: f64, y: f64| [origin[0] + x * k, origin[1] + y * k];
    let right = size[0] / k;
    let mut rng = Rng::new(0x5eed_c9b0);
    // (a garland balanced about the middle, in a 1080 high frame: four hooks above the top edge at even fifths of
    // the width, a hook off each side at the same height; the middle swag the deepest, the two beside it a little
    // shallower, a short drop to each side; each a few pixels off its mirror, so it looks hung by hand)
    let side = rng.range(118.0, 128.0);
    let mut hooks = vec![at(-30.0, side + rng.range(-3.0, 3.0))];
    for f in [0.2, 0.4, 0.6, 0.8] {
        hooks.push(at(right * f + rng.range(-8.0, 8.0), -rng.range(6.0, 11.0)));
    }
    hooks.push(at(right + 30.0, side + rng.range(-3.0, 3.0)));
    let dips = [0.0, 58.0, 74.0, 58.0, 0.0];
    let spans: Vec<Vec<[f64; 2]>> = hooks
        .windows(2)
        .zip(dips)
        .map(|(h, dip)| {
            let (a, b) = (h[0], h[1]);
            let length = if dip == 0.0 {
                // the drops to the sides: slack enough to curve away under the top hook and level off at the edge
                (b[0] - a[0]).hypot(b[1] - a[1]) * rng.range(1.035, 1.045)
            } else {
                let w = (b[0] - a[0]).abs();
                let d = (dip + rng.range(-3.0, 3.0)) * k;
                w * (1.0 + 8.0 / 3.0 * (d / w).powi(2))
            };
            catenary(a, b, length, 56)
        })
        .collect();
    let mut points = Vec::new();
    let mut bulbs = Vec::new();
    let mut last = usize::MAX;
    let mut gap = rng.range(20.0, 60.0) * k;
    for pts in spans {
        // bulbs along it by arc length, at gaps of their own
        let mut walked = 0.0;
        let mut next = gap;
        for p in pts.windows(2) {
            let l = (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]);
            while next <= walked + l {
                let f = (next - walked) / l;
                let at = [p[0][0] + (p[1][0] - p[0][0]) * f, p[0][1] + (p[1][1] - p[0][1]) * f];
                let slope = (p[1][1] - p[0][1]).atan2(p[1][0] - p[0][0]);
                let m = 18.0 * k;
                let clear = !keep_clear
                    .iter()
                    .any(|r| at[0] > r[0] - m && at[0] < r[2] + m && at[1] > r[1] - 40.0 * k && at[1] < r[3] + m);
                if at[1] > origin[1] + 2.0 * k && clear {
                    // (each hangs mostly by its own weight, turned a little by the wire it clips to)
                    let angle = 0.22 * slope + rng.range(-10.0, 10.0).to_radians();
                    let scale = 1.9 * k * rng.range(0.92, 1.08);
                    bulbs.push(Bulb::random(&mut rng, at, angle, scale, &mut last));
                } else {
                    rng.unit();
                }
                next += rng.range(66.0, 92.0) * k;
            }
            walked += l;
        }
        gap = next - walked;
        points.push(pts);
    }
    let wires = points.into_iter().map(|p| Wire::new(p, 1.3 * k, &bulbs)).collect();
    Lights { bulbs, wires }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Some bulbs swell and some never do; a swell stays in 0..1 and rises and falls with no jump between frames.
    #[test]
    fn swells_are_soft_and_some() {
        let mut rng = Rng::new(7);
        let mut last = usize::MAX;
        let bulbs: Vec<Bulb> = (0..60).map(|_| Bulb::random(&mut rng, [0.0; 2], 0.0, 1.0, &mut last)).collect();
        let mut swelling = 0;
        for b in &bulbs {
            let (mut prev, mut any) = (b.swell(0.0), false);
            for i in 1..60 * 120 {
                let s = b.swell(i as f64 / 60.0);
                assert!((0.0..=1.0).contains(&s));
                assert!((s - prev).abs() < 0.02, "a jump of {}", s - prev);
                any |= s > 0.0;
                prev = s;
            }
            swelling += usize::from(any);
        }
        assert!((10..50).contains(&swelling), "{swelling} of 60 swell");
    }
}
