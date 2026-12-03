//! (the port's own) A stage's winter hazards' picture (Frostfall Village's, `mvs_sim::world::winter`'s views):
//! `look/winter.hlsl`, shapes placed each frame and one screen pass. The icicles hang from their eaves, shake, fall and
//! shatter into bits of ice; the sleigh, a silhouette of the port's own (the beta has no sleigh), crosses the sky
//! behind the fight with its lantern and a trail of sparkles, and its wrapped present falls onto the square and pops
//! open into its item; the blizzard drives the snow (the snow weather's flakes when it snows, `weather::Weather`'s
//! blizzard row, else flakes of its own) with a gust streak or two. The pond's ice is the floods' (`flood.rs`).

use std::path::Path;

use crate::Result;
use crate::gpu::Gpu;
use crate::look::{Blend, Look, LookFile, Placed, Shape};
use crate::renderer::Frame;

const SHADER: &str = include_str!("look/winter.hlsl");
/// The look's shader file: its name and text.
const SHADER_FILE: (&str, &str) = ("winter.hlsl", SHADER);

/// The look's shapes, in this order (`Placed::shape`).
const ENTRIES: [&str; 5] = ["Icicle", "IceBits", "Sleigh", "Present", "Pop"];
const ICICLE: usize = 0;
const ICE_BITS: usize = 1;
const SLEIGH: usize = 2;
const PRESENT: usize = 3;
const POP: usize = 4;

/// (the port's own) Where the icicles hang in depth (UE X, cm): just before the eaves' front edge (the roofs' decks
/// and their lights end at 300), so they read on the fighters' roofs; and an icicle's full length and its cluster's
/// half width (cm).
// Unverified: a depth of the port's own; the sim has the icicles on the fighters' plane.
const ICICLE_X: f64 = 315.0;
/// (the sim's `winter::ICICLE_LEN` and `ICICLE_SHATTER`'s 30 ticks: `mvs-app` tests pin them)
pub const ICICLE_LEN: f32 = 70.0;
const ICICLE_HALF: f64 = 34.0;
/// A shattered icicle's bits draw this long (s).
pub const SHATTER_LIFE: f32 = 0.5;
/// How far behind the fighters' plane the sleigh flies (UE X, cm): drawn along the camera's ray through its place on
/// the plane, so it is where the sim has it on the picture and its present falls from it.
// Unverified: a depth of the port's own; the sim flies the sleigh on the fighters' plane.
const SLEIGH_BACK: f64 = 1800.0;
/// The sleigh's quad on the plane (cm): its half length and half height, and how far back its middle sits behind
/// the sleigh (its reindeer run ahead, its sparkles trail behind).
const SLEIGH_HALF: [f64; 2] = [880.0, 200.0];
const SLEIGH_MID: f64 = 150.0;
/// The present's half size (cm) and a pop's life (s) and half size (cm).
const PRESENT_HALF: f64 = 70.0;
pub const POP_LIFE: f32 = 0.8;
const POP_HALF: f64 = 190.0;
/// The blizzard's push on the flakes at its height (cm/s across).
const BLIZZARD_DRIFT: f32 = 900.0;

/// The icicle's look this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IcicleLook {
    /// Hanging, `grown` 0 (a stub) to 1.
    Hanging { grown: f32 },
    /// Its tell: shaking, seconds since it began.
    Shaking { age: f32 },
    /// Falling: its tip's height (UE Z, cm).
    Falling { tip: f32 },
    /// Shattered where it landed (UE Z, cm), seconds since.
    Shattered { z: f32, age: f32 },
}

/// An icicle: its root (UE Y, UE Z; cm) and what it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IcicleAt {
    pub y: f32,
    pub root: f32,
    pub look: IcicleLook,
}

/// The blizzard while it blows (its tell included).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlizzardAt {
    /// The way it blows (UE Y: +1 / -1).
    pub dir: f32,
    /// 0..1: rising through the tell, 1 while it pushes.
    pub strength: f32,
    /// Seconds since its tell began.
    pub age: f32,
    pub tell: bool,
}

/// The sleigh crossing the sky: its place on the fighters' plane (UE Y, UE Z; cm), its way (UE Y: +1 / -1) and the
/// seconds since it came in sight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SleighAt {
    pub y: f32,
    pub z: f32,
    pub dir: f32,
    pub age: f32,
}

/// A wrapped present falling or lying unopened: its bottom's place (UE Y, UE Z; cm), the seconds since it dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
// Unverified: the sim's present place is taken as its bottom (where it lands).
pub struct PresentAt {
    pub y: f32,
    pub z: f32,
    pub age: f32,
}

/// The winter hazards this frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WinterAt {
    /// The look's clock (s).
    pub time: f32,
    pub icicles: Vec<IcicleAt>,
    pub blizzard: Option<BlizzardAt>,
    pub sleigh: Option<SleighAt>,
    pub present: Option<PresentAt>,
}

/// A present's pop: where (UE Y, UE Z of its bottom) and the look's clock at it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pop {
    y: f32,
    z: f32,
    start: f32,
}

/// The winter look (compiled for a stage with winter hazards) and what it keeps from frame to frame: the blizzard's
/// push on the flakes so far, the present last seen and its pop.
#[derive(Debug, Default)]
pub struct Winter {
    look: Option<Look>,
    placed: Vec<Placed>,
    drift: f32,
    clock: Option<f32>,
    present: Option<PresentAt>,
    pop: Option<Pop>,
}

/// The look's file as `Winter::load` compiles it: its shapes (placed per draw) and the blizzard's screen pass.
pub(crate) fn look_file() -> LookFile {
    let shapes = ENTRIES
        .iter()
        .map(|&entry| Shape {
            entry: entry.to_owned(),
            center: [0.0; 3],
            u: [0.0, 1.0, 0.0],
            v: [0.0, 0.0, 1.0],
            blend: Blend::Alpha,
            velocity: [0.0; 3],
            params: Vec::new(),
        })
        .collect();
    LookFile { params: vec![[0.0; 4]; 2], shapes, screen: vec!["Blizzard".to_owned()], ..LookFile::default() }
}

/// The HLSL `Winter::load` compiles (`shaders.rs` lists it for Linux).
pub(crate) fn look_source() -> String {
    crate::look::source(&look_file(), Some(SHADER_FILE))
}

/// A seed of a place (0..1): an icicle's or a present's own look.
fn seed(y: f32) -> f32 {
    (y * 0.013_7 + 0.31).fract().abs()
}

impl Winter {
    /// Compiles the look when it is not yet.
    pub fn load(&mut self, gpu: &Gpu, assets: &crate::assets::Assets) -> Result<()> {
        if self.look.is_none() {
            self.look = Some(Look::build(gpu, assets, look_file(), Some(SHADER_FILE), Path::new("winter"))?);
        }
        Ok(())
    }

    /// The frame's step: the blizzard's push carried on and a present gone since the last frame popped; the snow
    /// weather's blizzard row (`weather::snow::BLIZZARD_ROW`) of it. Called once a frame before the weather draws.
    pub(crate) fn prepare(&mut self, at: &WinterAt) -> [f32; 4] {
        let t = at.time;
        // (a clock run back is a rollback's or a new match's: the present and its pop let go)
        let back = self.clock.is_some_and(|c| t < c);
        let dt = match self.clock {
            Some(c) if !back => (t - c).min(0.1),
            _ => 0.0,
        };
        if back {
            self.pop = None;
            self.present = None;
        }
        self.clock = Some(t);
        if let Some(b) = at.blizzard {
            self.drift = (self.drift + b.dir * b.strength * BLIZZARD_DRIFT * dt) % 1.0e5;
        }
        match (self.present, at.present) {
            (Some(p), None) => self.pop = Some(Pop { y: p.y, z: p.z, start: t }),
            (_, Some(_)) => self.pop = None,
            _ => {}
        }
        self.present = at.present;
        if self.pop.is_some_and(|p| t - p.start >= POP_LIFE) {
            self.pop = None;
        }
        snow_row(at.blizzard, self.drift)
    }

    /// The hazards of `at` into SceneColor; `snow` is how much of the snow weather is drawn (0..1), the blizzard's
    /// own flakes the rest.
    pub(crate) fn draw(&mut self, fr: &Frame, at: &WinterAt, snow: f32) -> Result<()> {
        let Some(look) = &mut self.look else { return Ok(()) };
        let mut placed = std::mem::take(&mut self.placed);
        placed.clear();
        place(&mut placed, at, self.pop, fr.input.camera.origin);
        let blizzard = at.blizzard.filter(|b| b.strength > 0.0);
        look.time = at.time;
        look.file.params = screen_rows(blizzard, self.drift, snow).to_vec();
        let done = look.draw_shapes_then_screens(fr, &placed, blizzard.is_some());
        self.placed = placed;
        done
    }
}

/// How the flakes take the blizzard `b` at the push `drift` so far: their drift's offset, their slant (leading the
/// tell) and thickening (following it), the way it blows; zeros without one.
fn snow_row(b: Option<BlizzardAt>, drift: f32) -> [f32; 4] {
    match b {
        Some(b) if b.strength > 0.0 => {
            let s = b.strength.clamp(0.0, 1.0);
            [drift, s.sqrt(), s * s, b.dir.signum()]
        }
        _ => [drift, 0.0, 0.0, 0.0],
    }
}

/// The blizzard pass's rows: Params[0] as the snow weather's blizzard row, Params[1] its strength, age (s), tell and
/// how much of its own flakes it draws (none where the snow weather falls).
fn screen_rows(b: Option<BlizzardAt>, drift: f32, snow: f32) -> [[f32; 4]; 2] {
    let own = 1.0 - snow.clamp(0.0, 1.0);
    match b {
        Some(b) => [snow_row(Some(b), drift), [b.strength, b.age, f32::from(u8::from(b.tell)), own]],
        None => [snow_row(None, drift), [0.0, 0.0, 0.0, own]],
    }
}

/// The point on the camera's ray through `p` (on the fighters' plane, UE X 0) at UE X `x`, and the scale a shape there
/// takes to show as it would on the plane; the plane itself where the camera stands at or behind `x`.
fn along_ray(origin: [f64; 3], p: [f64; 3], x: f64) -> ([f64; 3], f64) {
    let span = origin[0] - p[0];
    if span <= 1.0 || origin[0] <= x {
        return (p, 1.0);
    }
    let k = (origin[0] - x) / span;
    ([0, 1, 2].map(|i| origin[i] + (p[i] - origin[i]) * k), k)
}

/// The shapes of `at` (and a present's `pop`) for the camera at `origin`.
#[allow(clippy::cast_possible_truncation)]
fn place(out: &mut Vec<Placed>, at: &WinterAt, pop: Option<Pop>, origin: [f64; 3]) {
    let quad = |shape, center: [f64; 3], half: [f64; 2], params: Vec<[f32; 4]>| Placed {
        shape,
        center,
        u: [0.0, half[0], 0.0],
        v: [0.0, 0.0, half[1]],
        params,
    };
    let len = f64::from(ICICLE_LEN);
    for ic in &at.icicles {
        let s = seed(ic.y);
        let (y, root) = (f64::from(ic.y), f64::from(ic.root));
        // (the cluster at its eave: the icicle hanging or shaking, its stub growing back, its small neighbours)
        let (state, a) = match ic.look {
            IcicleLook::Hanging { grown } => (0.0, grown.clamp(0.0, 1.0)),
            IcicleLook::Shaking { age } => (1.0, age),
            IcicleLook::Falling { .. } | IcicleLook::Shattered { .. } => (2.0, 0.0),
        };
        let half = len * 0.5 + 6.0;
        out.push(quad(ICICLE, [ICICLE_X, y, root - half + 4.0], [ICICLE_HALF, half], vec![[state, a, s, ICICLE_LEN]]));
        match ic.look {
            IcicleLook::Falling { tip } => {
                let tip = f64::from(tip);
                out.push(quad(ICICLE, [ICICLE_X, y, tip + half - 6.0], [12.0, half], vec![[3.0, 0.0, s, ICICLE_LEN]]));
            }
            IcicleLook::Shattered { z, age } if age < SHATTER_LIFE => {
                out.push(quad(ICE_BITS, [ICICLE_X, y, f64::from(z) + 70.0], [130.0, 100.0], vec![[age, s, 0.0, 0.0]]));
            }
            _ => {}
        }
    }
    if let Some(sl) = at.sleigh {
        let dir = if sl.dir < 0.0 { -1.0 } else { 1.0 };
        let mid = [0.0, f64::from(sl.y) - dir * SLEIGH_MID, f64::from(sl.z)];
        let (c, k) = along_ray(origin, mid, -SLEIGH_BACK);
        out.push(quad(
            SLEIGH,
            c,
            [SLEIGH_HALF[0] * k, SLEIGH_HALF[1] * k],
            vec![[dir as f32, sl.age, SLEIGH_MID as f32, sl.y * dir as f32]],
        ));
    }
    if let Some(p) = at.present {
        let c = [0.0, f64::from(p.y), f64::from(p.z) + PRESENT_HALF * 0.75];
        out.push(quad(
            PRESENT,
            c,
            [PRESENT_HALF, PRESENT_HALF],
            vec![[p.age, seed(((at.time - p.age) * 10.0).round()), 0.0, 0.0]],
        ));
    }
    if let Some(p) = pop {
        let age = at.time - p.start;
        let c = [0.0, f64::from(p.y), f64::from(p.z) + 40.0];
        out.push(quad(POP, c, [POP_HALF, POP_HALF], vec![[age, seed(p.y), 0.0, 0.0]]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn winter(time: f32) -> WinterAt {
        WinterAt { time, ..WinterAt::default() }
    }

    #[test]
    fn each_icicle_hangs_at_its_root_and_a_falling_one_and_its_bits_are_placed_of_their_own() {
        let mut out = Vec::new();
        let mut at = winter(1.0);
        at.icicles = vec![
            IcicleAt { y: 1700.0, root: 400.0, look: IcicleLook::Hanging { grown: 0.5 } },
            IcicleAt { y: 1900.0, root: 400.0, look: IcicleLook::Shaking { age: 0.3 } },
            IcicleAt { y: 2100.0, root: 400.0, look: IcicleLook::Falling { tip: 120.0 } },
            IcicleAt { y: 300.0, root: 770.0, look: IcicleLook::Shattered { z: 0.0, age: 0.2 } },
            IcicleAt { y: 500.0, root: 770.0, look: IcicleLook::Shattered { z: 0.0, age: SHATTER_LIFE + 0.1 } },
        ];
        place(&mut out, &at, None, [5000.0, 0.0, 300.0]);
        let shapes: Vec<usize> = out.iter().map(|p| p.shape).collect();
        assert_eq!(shapes, [ICICLE, ICICLE, ICICLE, ICICLE, ICICLE, ICE_BITS, ICICLE]);
        // (a cluster's top at its root, its state and growth in its row)
        assert!((out[0].center[2] + out[0].v[2] - 404.0).abs() < 1e-9);
        assert_eq!(out[0].params[0][..2], [0.0, 0.5]);
        assert_eq!(out[1].params[0][..2], [1.0, 0.3]);
        // (the falling body: its tip at the sim's)
        let body = &out[3];
        assert_eq!(body.params[0][0], 3.0);
        assert!((body.center[2] - body.v[2] - 114.0).abs() < 1e-9);
        assert_eq!(out[5].center[1], 300.0);
    }

    #[test]
    fn the_sleigh_lies_on_the_cameras_ray_through_its_place_and_keeps_its_size_on_the_picture() {
        let origin = [3000.0, 0.0, 500.0];
        let p = [0.0, 1200.0, 1800.0];
        let (c, k) = along_ray(origin, p, -SLEIGH_BACK);
        assert!((c[0] + SLEIGH_BACK).abs() < 1e-9);
        assert!((k - (3000.0 + SLEIGH_BACK) / 3000.0).abs() < 1e-12);
        // (the same direction from the camera)
        let d = |q: [f64; 3]| [q[1] - origin[1], q[2] - origin[2]].map(|v| v / (origin[0] - q[0]));
        let (a, b) = (d(c), d(p));
        assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
        let mut out = Vec::new();
        let at = WinterAt { sleigh: Some(SleighAt { y: 1200.0, z: 1800.0, dir: -1.0, age: 2.0 }), ..winter(1.0) };
        place(&mut out, &at, None, origin);
        assert_eq!(out[0].shape, SLEIGH);
        assert_eq!(out[0].params[0][0], -1.0);
        assert!((out[0].u[1] - SLEIGH_HALF[0] * k).abs() < 1e-6);
    }

    #[test]
    fn a_present_gone_pops_once_where_it_lay_and_a_rollback_lets_the_pop_go() {
        let mut w = Winter::default();
        let lying = WinterAt { present: Some(PresentAt { y: 800.0, z: 0.0, age: 3.0 }), ..winter(10.0) };
        w.prepare(&lying);
        assert!(w.pop.is_none());
        w.prepare(&winter(10.02));
        assert_eq!(w.pop, Some(Pop { y: 800.0, z: 0.0, start: 10.02 }));
        let mut out = Vec::new();
        place(&mut out, &winter(10.3), w.pop, [3000.0, 0.0, 300.0]);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].shape, out[0].center[1]), (POP, 800.0));
        assert!((out[0].params[0][0] - 0.28).abs() < 1e-4);
        // (it ends)
        w.prepare(&winter(10.02 + POP_LIFE + 0.01));
        assert!(w.pop.is_none());
        // (a rollback: the present back, then gone again pops again; the clock run back lets a pop go)
        w.prepare(&lying);
        w.prepare(&winter(11.0));
        assert!(w.pop.is_some());
        w.prepare(&winter(5.0));
        assert!(w.pop.is_none());
    }

    #[test]
    fn the_blizzard_slants_the_flakes_before_it_thickens_them_and_pushes_them_on_its_way() {
        let mut w = Winter::default();
        let b = |strength, dir| Some(BlizzardAt { dir, strength, age: 0.5, tell: true });
        let calm = w.prepare(&winter(1.0));
        assert_eq!(calm[1..], [0.0, 0.0, 0.0]);
        let r = w.prepare(&WinterAt { blizzard: b(0.25, -1.0), ..winter(1.05) });
        assert_eq!(r[1..], [0.5, 0.0625, -1.0], "slanting first");
        assert!(r[0] < 0.0, "pushed its way");
        let full = w.prepare(&WinterAt { blizzard: b(1.0, -1.0), ..winter(1.1) });
        assert_eq!(full[1..], [1.0, 1.0, -1.0]);
        assert!(full[0] < r[0]);
        // (gone: the push kept, so no flake jumps)
        let after = w.prepare(&winter(1.2));
        assert_eq!(after, [full[0], 0.0, 0.0, 0.0]);
        // (the screen pass draws its own flakes only where the snow weather does not)
        assert_eq!(screen_rows(None, 0.0, 1.0)[1][3], 0.0);
        assert_eq!(screen_rows(b(1.0, 1.0), 0.0, 0.25)[1], [1.0, 0.5, 1.0, 0.75]);
    }
}
