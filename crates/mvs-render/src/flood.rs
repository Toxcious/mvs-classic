//! (the port's own) Flood's and Storm Flood's pictures: the looks of `look/flood_tropical.hlsl`
//! and `look/flood_storm.hlsl`, screen passes over the scene
//! drawn at the sim's water (`mvs_sim::world::own_rules::water_at`): the water itself, refracted and hazed below its
//! surface, its front face just before the fighters; the storm's sky, rain and lightning. Where a fighter crosses the
//! surface the water splashes. A stage's own sea (`StageData.sea`) is the same water, always risen, its level the
//! tide's; on it the pieces are wet above the surface up to where the tide last reached, and the foam line shimmers
//! as the tide turns, and its geysers bubble, shoot their column and rain back (`own_rules::geyser_at`). A sea of
//! style `ice` is a frozen pond (`look/flood_ice.hlsl`): a sheet of ice over dark cold water, bounded across by the
//! sea's extent and in depth by the pond's back and front faces, its top the ice solid's (`FloodAt::top`); it cracks
//! where struck, breaks into open water and plates, and freezes over again (`IceBreak`, the sim's
//! `winter::pond_ice_at`).

use std::path::Path;

use crate::Result;
use crate::gpu::Gpu;
use crate::look::{Look, LookBake, LookFile};

const TROPICAL: &str = include_str!("look/flood_tropical.hlsl");
const STORM: &str = include_str!("look/flood_storm.hlsl");
const ICE: &str = include_str!("look/flood_ice.hlsl");

/// The tropical water's rows: Params[0].w its front face (UE X, cm), Params[1] its waves, clarity and haze.
const TROPICAL_FRONT: f32 = 120.0;
const TROPICAL_WATER: [f32; 4] = [16.0, 1.0, 4500.0, 520.0];
/// The storm's: Params[0].w its wave scale, Params[1] its front plane (UE X, cm), first two strikes (s into the
/// rise) and rain.
const STORM_WAVES: f32 = 2.0;
const STORM_SKY: [f32; 4] = [420.0, 3.6, 5.2, 1.0];
/// The storm's waves' picture (`Sea` in the shader): across and in depth.
const STORM_SEA: [u32; 2] = [1024, 256];
/// (the port's own) The ice pond's faces (UE X, cm): its back and its front, the main floor's depth on Sky Arena's
/// layouts and the tropical water's front face; and its depth under the surface (cm).
pub const ICE_BACK: f32 = -500.0;
pub const ICE_FRONT: f32 = TROPICAL_FRONT;
pub const ICE_DEEP: f32 = 500.0;
/// The ice pond's rows (`look/flood_ice.hlsl`): Params[1] is its break (`IceBreak`), Params[2] its extent and its
/// sheet's top, Params[3] its cracks.
const ICE_BREAK_ROW: usize = 1;
const ICE_EXTENT_ROW: usize = 2;
const ICE_CRACK_ROW: usize = 3;
/// A crack's place in the rows where there is none (UE Y, cm): far past any pond.
const NO_CRACK: f32 = 1.0e6;
/// The extent across of a sea with none (UE Y, cm): far past any blast box.
const NO_EXTENT: [f32; 2] = [-1.0e6, 1.0e6];
/// The storm's fade in from the rise's start (s).
const STORM_FADE: f32 = 1.5;
/// A splash's life (s) and the crossing speed (cm/s) of a full one.
const SPLASH_LIFE: f32 = 1.6;
const SPLASH_FULL: f32 = 1800.0;
/// (the port's own) A geyser's tell and burst (s), as the sim's `GEYSER_TELL` and `GEYSER_BURST` ticks; the shader's
/// `G_TELL` and `G_BURST` are the same numbers. After the burst its column falls back for `GEYSER_FALL`.
pub const GEYSER_TELL_S: f32 = 1.0;
pub const GEYSER_BURST_S: f32 = 0.5;
pub const GEYSER_FALL: f32 = 1.4;

/// Which water.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloodStyle {
    Tropical,
    Storm,
    /// (the port's own) A frozen pond: a stage sea of style `ice`.
    Ice,
}

impl FloodStyle {
    /// The look of a stage's own sea (its `style`, as the sim's `own_rules::water_at` reads it).
    pub fn of_sea(sea: &mvs_data::stage::StageSea) -> FloodStyle {
        match sea.style.as_str() {
            "storm" => FloodStyle::Storm,
            "ice" => FloodStyle::Ice,
            _ => FloodStyle::Tropical,
        }
    }
}

/// A fighter's middle crossing the surface in a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    /// Which fighter (one splash a tick each).
    pub key: u32,
    /// The tick it crossed in.
    pub tick: i32,
    /// Where across (UE Y, cm).
    pub y: f32,
    /// Its speed up or down (cm/s).
    pub speed: f32,
}

/// The water this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloodAt {
    pub style: FloodStyle,
    /// The surface (UE Z, cm).
    pub level: f64,
    /// The stage's middle across (UE Y, cm).
    pub middle: f64,
    /// How far risen (0 at the blast box's bottom, 1 settled).
    pub risen: f32,
    /// Seconds since the rise began, and the rise's length (s).
    pub age: f32,
    pub rise: f32,
    /// The look's clock (seconds): its waves, bubbles, rain and lightning.
    pub time: f32,
    /// The fighters that crossed the surface this tick.
    pub crossings: [Option<Crossing>; 8],
    /// A stage's own sea's tide (None: a Flood rule's water).
    pub sea: Option<SeaAt>,
    /// A stage's own sea's geyser erupting now (its tell or its burst).
    pub geyser: Option<GeyserAt>,
    /// The water's extent across (UE Y, cm: the lower, then the upper), a pond's; None: the whole width. Only the ice
    /// pond's look bounds its water by it.
    pub across: Option<[f32; 2]>,
    /// The ice pond's cracks and break (None: its sheet whole).
    pub ice_break: Option<IceBreak>,
    /// The ice pond's sheet's top (UE Z, cm: its solid's, which the fighters stand on), over the water's `level`;
    /// None: at the level.
    pub top: Option<f64>,
}

/// (the port's own) An ice pond's sheet cracked or broken: open water across `width` round `middle`, `share` of it
/// (0 whole .. 1 open across the width), closing as it refreezes; its cracks where it was struck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IceBreak {
    pub share: f32,
    /// UE Y, cm.
    pub middle: f32,
    /// cm.
    pub width: f32,
    /// The cracks where it was struck (UE Y, cm), the first's then the second's; None: no crack there.
    pub cracks: [Option<f32>; 2],
    /// Seconds since the last crack, or since the break: a crack's flash, the break's shards.
    pub age: f32,
    /// Broken (open, then refreezing), not only cracked.
    pub broken: bool,
}

impl IceBreak {
    /// A sheet whole and uncracked.
    pub const WHOLE: IceBreak =
        IceBreak { share: 0.0, middle: 0.0, width: 0.0, cracks: [None; 2], age: -1.0, broken: false };
}

/// (the port's own) A stage's sea's geyser as the sim has it this frame (`own_rules::geyser_at`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeyserAt {
    /// Its vent (UE Y, cm).
    pub y: f32,
    /// Seconds since its tell began.
    pub age: f32,
}

/// The eruption drawn: on after the sim's geyser is over, while its column falls back.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Eruption {
    y: f32,
    /// The look's clock at its tell's start.
    start: f32,
    seed: f32,
}

/// (the port's own) A stage's sea's tide as drawn this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeaAt {
    /// How near the tide is to a turn (0 none .. 1 at it): the foam line's shimmer.
    pub turn: f32,
    /// The highest the surface reached in the last few seconds (UE Z, cm): the pieces are wet up to there.
    pub wet: f64,
}

/// A splash on the surface.
#[derive(Clone, Copy, Debug, Default)]
struct Splash {
    y: f32,
    start: f32,
    strength: f32,
    seed: f32,
    /// The crossing it is (`Crossing` key and tick).
    of: (u32, i32),
}

/// The floods' compiled looks (each loaded when the match's rules may turn it on) and their splashes.
#[derive(Debug, Default)]
pub struct Flood {
    tropical: Option<Look>,
    storm: Option<Look>,
    ice: Option<Look>,
    splashes: [Option<Splash>; 4],
    eruption: Option<Eruption>,
}

impl Flood {
    /// Compiles `style`'s look when it is not yet.
    pub fn load(&mut self, gpu: &Gpu, assets: &crate::assets::Assets, style: FloodStyle) -> Result<()> {
        let (slot, name) = match style {
            FloodStyle::Tropical => (&mut self.tropical, "flood"),
            FloodStyle::Storm => (&mut self.storm, "storm flood"),
            FloodStyle::Ice => (&mut self.ice, "ice pond"),
        };
        if slot.is_none() {
            *slot = Some(Look::build(gpu, assets, look_file(style), Some(shader_file(style)), Path::new(name))?);
        }
        Ok(())
    }

    /// The look of `at`'s style, its parameters set to `at` and its splashes brought up to date; None when that
    /// style was not loaded.
    pub(crate) fn place(&mut self, at: &FloodAt) -> Option<&mut Look> {
        self.splash(at);
        self.erupt(at);
        let rows = self.rows(at);
        let look = match at.style {
            FloodStyle::Tropical => self.tropical.as_mut(),
            FloodStyle::Storm => self.storm.as_mut(),
            FloodStyle::Ice => self.ice.as_mut(),
        }?;
        look.file.params = rows.to_vec();
        look.time = at.time;
        Some(look)
    }

    /// The look's parameter rows for `at` and the splashes now.
    #[allow(clippy::cast_possible_truncation)]
    fn rows(&self, at: &FloodAt) -> [[f32; 4]; 8] {
        let mut rows = [[0.0f32; 4]; 8];
        let level = at.level as f32;
        // (a rise time under 0: the game's water, not the preview's rise)
        rows[2] = [at.risen, at.age, at.middle as f32, 1.0];
        rows[3] = [at.rise, 0.0, 0.0, 0.0];
        // (a stage's sea: its tide's turn, and the wet line over the level, cm; 0 and 0 for a Flood's water, which the
        // look then draws as before)
        if let Some(sea) = at.sea {
            rows[3][1] = sea.turn;
            rows[3][2] = 1.0;
            rows[3][3] = (sea.wet - at.level).max(0.0) as f32;
        }
        match at.style {
            FloodStyle::Tropical => {
                rows[0] = [level, level, -1.0, TROPICAL_FRONT];
                rows[1] = TROPICAL_WATER;
                // (the tropical look reads only the first of row 2: the rest is the geyser's, its age under 0 none)
                rows[2][1..].copy_from_slice(&match self.eruption {
                    Some(e) if at.time - e.start < GEYSER_END => [e.y, at.time - e.start, e.seed],
                    _ => [0.0, -1.0, 0.0],
                });
            }
            FloodStyle::Storm => {
                rows[0] = [level, level, -1.0, STORM_WAVES];
                rows[1] = STORM_SKY;
                rows[2][3] = storm_fade(at);
            }
            FloodStyle::Ice => {
                rows[0] = [level, ICE_BACK, -1.0, ICE_FRONT];
                let b = at.ice_break.unwrap_or(IceBreak::WHOLE);
                rows[ICE_BREAK_ROW] = [b.share, b.middle, b.width, ICE_DEEP];
                let [lo, hi] = at.across.unwrap_or(NO_EXTENT);
                // (the sheet's top never under the water)
                let top = at.top.map_or(level, |t| t.max(at.level) as f32);
                rows[ICE_EXTENT_ROW] = [at.risen, lo, hi, top];
                let [a, c] = b.cracks.map(|c| c.unwrap_or(NO_CRACK));
                rows[ICE_CRACK_ROW] = [a, c, b.age, f32::from(u8::from(b.broken))];
            }
        }
        for (k, s) in self.splashes.iter().enumerate() {
            rows[4 + k] = match s {
                Some(s) if at.time - s.start < SPLASH_LIFE => [s.y, at.time - s.start, s.strength, s.seed],
                _ => [0.0, -1.0, 0.0, 0.0],
            };
        }
        rows
    }

    /// The geyser of `at` taken as the eruption drawn (a new one when its start or its vent moved), and an eruption
    /// over or ahead of the clock (a last match's) let go.
    fn erupt(&mut self, at: &FloodAt) {
        if let Some(g) = at.geyser {
            let start = at.time - g.age;
            // (the same eruption drawn on: its start moves only by the clocks' rounding)
            let same = self.eruption.is_some_and(|e| e.y == g.y && (e.start - start).abs() < 0.25);
            if !same {
                let seed = (start * 0.618_034 + g.y * 0.000_414_2).fract().abs();
                self.eruption = Some(Eruption { y: g.y, start, seed });
            }
        }
        if self.eruption.is_some_and(|e| e.start > at.time || at.time - e.start >= GEYSER_END) {
            self.eruption = None;
        }
    }

    /// A new splash for each crossing not seen yet, over the oldest.
    fn splash(&mut self, at: &FloodAt) {
        // (a splash ahead of the clock is a last match's or backdrop's, whose clock ran further: gone)
        for s in &mut self.splashes {
            if s.is_some_and(|s| s.start > at.time) {
                *s = None;
            }
        }
        for c in at.crossings.iter().flatten() {
            if self.splashes.iter().flatten().any(|s| s.of == (c.key, c.tick)) {
                continue;
            }
            let k = (0..self.splashes.len())
                .min_by(|&a, &b| {
                    let t = |k: usize| self.splashes[k].map_or(f32::MIN, |s| s.start);
                    t(a).total_cmp(&t(b))
                })
                .expect("four slots");
            #[allow(clippy::cast_precision_loss)]
            let seed = ((c.tick as f32) * 0.618_034 + c.key as f32 * 0.414_214).fract();
            self.splashes[k] = Some(Splash {
                y: c.y,
                start: at.time,
                strength: (c.speed / SPLASH_FULL).clamp(0.3, 1.2),
                seed,
                of: (c.key, c.tick),
            });
        }
    }
}

/// How long an eruption draws: its tell, its burst and its fall (s).
const GEYSER_END: f32 = GEYSER_TELL_S + GEYSER_BURST_S + GEYSER_FALL;

/// Storm Flood's own fade of `at` (0 none .. 1 whole: in with the rise, out with the drain), which takes the place of
/// the match's weather (`weather::Weather::place`); 0 for the tropical water.
pub(crate) fn storm_fade(at: &FloodAt) -> f32 {
    match at.style {
        FloodStyle::Tropical | FloodStyle::Ice => 0.0,
        FloodStyle::Storm => {
            let drain = if at.age > at.rise { at.risen } else { 1.0 };
            (at.age / STORM_FADE).clamp(0.0, 1.0).min(drain)
        }
    }
}

/// The style's shader file: its name and text.
fn shader_file(style: FloodStyle) -> (&'static str, &'static str) {
    match style {
        FloodStyle::Tropical => ("flood_tropical.hlsl", TROPICAL),
        FloodStyle::Storm => ("flood_storm.hlsl", STORM),
        FloodStyle::Ice => ("flood_ice.hlsl", ICE),
    }
}

/// The style's look file as `Flood::load` compiles it.
pub(crate) fn look_file(style: FloodStyle) -> LookFile {
    let bake = |entry: &str, size, reads_scene| LookBake { entry: entry.to_owned(), size, reads_scene };
    let bakes = match style {
        FloodStyle::Tropical => vec![bake("Sense", [1, 1], true)],
        FloodStyle::Storm => {
            vec![bake("Sea", STORM_SEA, false), bake("Shared", [2, 1], false), bake("Bands", [2048, 1], false)]
        }
        FloodStyle::Ice => Vec::new(),
    };
    LookFile { params: vec![[0.0; 4]; 8], screen: screens(style), bakes, ..LookFile::default() }
}

/// The HLSL `Flood::load` compiles for `style` (`shaders.rs` lists it for Linux).
pub(crate) fn look_source(style: FloodStyle) -> String {
    crate::look::source(&look_file(style), Some(shader_file(style)))
}

/// The style's screen passes, in order.
fn screens(style: FloodStyle) -> Vec<String> {
    let s: &[&str] = match style {
        FloodStyle::Tropical => &["Water"],
        FloodStyle::Storm => &["Storm", "Flood", "Rain"],
        FloodStyle::Ice => &["Ice"],
    };
    s.iter().map(|&x| x.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: f32, crossings: [Option<Crossing>; 8]) -> FloodAt {
        FloodAt {
            style: FloodStyle::Tropical,
            level: 0.0,
            middle: 0.0,
            risen: 1.0,
            age: 10.0,
            rise: 3.5,
            time,
            crossings,
            sea: None,
            geyser: None,
            across: None,
            ice_break: None,
            top: None,
        }
    }

    #[test]
    fn the_geysers_times_are_the_sims() {
        use mvs_sim::world::own_rules::{GEYSER_BURST, GEYSER_TELL};
        #[allow(clippy::cast_precision_loss)]
        let s = |t: i32| t as f32 * mvs_sim::consts::DT;
        assert_eq!((s(GEYSER_TELL), s(GEYSER_BURST)), (GEYSER_TELL_S, GEYSER_BURST_S));
    }

    #[test]
    fn a_floods_water_has_no_geyser_and_an_eruption_draws_on_through_its_fall() {
        let mut f = Flood::default();
        let flood = at(1.0, [None; 8]);
        assert_eq!(f.rows(&flood)[2][2], -1.0);
        let g = FloodAt { geyser: Some(GeyserAt { y: 1950.0, age: 1.2 }), ..at(5.0, [None; 8]) };
        f.erupt(&g);
        let r = f.rows(&g);
        assert_eq!((r[2][1], r[2][2]), (1950.0, 1.2));
        // (the next frame, a hair later on the look's clock: the same eruption)
        let next = FloodAt { geyser: Some(GeyserAt { y: 1950.0, age: 1.21 }), ..at(5.01, [None; 8]) };
        f.erupt(&next);
        assert!((f.rows(&next)[2][2] - 1.21).abs() < 1e-4);
        // (the sim's geyser is over: the column falls on, then is gone)
        let fall = at(5.0 - 1.2 + GEYSER_TELL_S + GEYSER_BURST_S + 0.5, [None; 8]);
        f.erupt(&fall);
        assert!(f.rows(&fall)[2][2] > 1.9);
        let gone = at(5.0 - 1.2 + GEYSER_END + 0.1, [None; 8]);
        f.erupt(&gone);
        assert_eq!(f.rows(&gone)[2][2], -1.0);
        assert!(f.eruption.is_none());
    }

    #[test]
    fn a_floods_water_leaves_the_seas_rows_at_zero_and_a_sea_sets_them() {
        let f = Flood::default();
        let flood = at(1.0, [None; 8]);
        assert_eq!(&f.rows(&flood)[3][1..], &[0.0; 3]);
        let sea = FloodAt { level: 100.0, sea: Some(SeaAt { turn: 0.5, wet: 160.0 }), ..flood };
        assert_eq!(&f.rows(&sea)[3][1..], &[0.5, 1.0, 60.0]);
        // (a wet line under the surface: none over it)
        let low = FloodAt { sea: Some(SeaAt { turn: 0.0, wet: 40.0 }), ..sea };
        assert_eq!(f.rows(&low)[3][3], 0.0);
    }

    #[test]
    fn an_ice_pond_takes_its_extent_and_its_break_and_a_sea_without_one_spans_everything() {
        let f = Flood::default();
        let pond =
            FloodAt { style: FloodStyle::Ice, level: -150.0, across: Some([-2700.0, -1450.0]), ..at(1.0, [None; 8]) };
        let r = f.rows(&pond);
        assert_eq!(r[0], [-150.0, ICE_BACK, -1.0, ICE_FRONT]);
        assert_eq!(r[ICE_EXTENT_ROW][1..3], [-2700.0, -1450.0]);
        assert_eq!(r[ICE_BREAK_ROW], [0.0, 0.0, 0.0, ICE_DEEP]);
        // (a whole sheet: no crack, its top at the level)
        assert_eq!(r[ICE_CRACK_ROW], [NO_CRACK, NO_CRACK, -1.0, 0.0]);
        assert_eq!(r[ICE_EXTENT_ROW][3], -150.0);
        let broken = FloodAt {
            ice_break: Some(IceBreak {
                share: 0.5,
                middle: -2000.0,
                width: 400.0,
                cracks: [Some(-1800.0), Some(-2300.0)],
                age: 0.25,
                broken: true,
            }),
            top: Some(-120.0),
            ..pond
        };
        let r = f.rows(&broken);
        assert_eq!(r[ICE_BREAK_ROW], [0.5, -2000.0, 400.0, ICE_DEEP]);
        assert_eq!(r[ICE_CRACK_ROW], [-1800.0, -2300.0, 0.25, 1.0]);
        assert_eq!(r[ICE_EXTENT_ROW][3], -120.0, "the sheet's top over the water");
        let cracked = FloodAt {
            ice_break: Some(IceBreak { cracks: [Some(-1900.0), None], broken: false, ..IceBreak::WHOLE }),
            ..pond
        };
        assert_eq!(f.rows(&cracked)[ICE_CRACK_ROW][..2], [-1900.0, NO_CRACK]);
        // (a top under the water is taken at the water)
        assert_eq!(f.rows(&FloodAt { top: Some(-400.0), ..pond })[ICE_EXTENT_ROW][3], -150.0);
        let wide = FloodAt { across: None, ..pond };
        assert_eq!(f.rows(&wide)[ICE_EXTENT_ROW][1..3], NO_EXTENT);
        assert_eq!(storm_fade(&pond), 0.0);
        let sea = |style: &str| mvs_data::stage::StageSea {
            low: 0.0,
            high: 0.0,
            period: 0.0,
            style: style.to_owned(),
            across: None,
            vents: Vec::new(),
        };
        assert_eq!(FloodStyle::of_sea(&sea("ice")), FloodStyle::Ice);
        assert_eq!(FloodStyle::of_sea(&sea("tropical")), FloodStyle::Tropical);
    }

    #[test]
    fn the_storm_fades_in_with_its_rise_and_the_tropical_water_takes_no_weather_away() {
        let calm = at(10.0, [None; 8]);
        assert_eq!(storm_fade(&calm), 0.0);
        let storm = |age, risen| storm_fade(&FloodAt { style: FloodStyle::Storm, age, risen, ..calm });
        assert_eq!(storm(0.0, 0.0), 0.0);
        assert_eq!(storm(10.0, 1.0), 1.0);
        assert!(storm(10.0, 0.25) < 0.3, "out with the drain");
    }

    #[test]
    fn a_crossing_splashes_once_and_the_oldest_gives_way() {
        let mut f = Flood::default();
        let c = |key, tick| Some(Crossing { key, tick, y: 0.0, speed: 900.0 });
        let mut cs = [None; 8];
        cs[0] = c(0, 10);
        f.splash(&at(1.0, cs));
        // (the same tick drawn again: no second splash)
        f.splash(&at(1.01, cs));
        assert_eq!(f.splashes.iter().flatten().count(), 1);
        for (k, t) in [(1, 11), (2, 12), (3, 13), (0, 14)] {
            let mut cs = [None; 8];
            cs[0] = c(k, t);
            f.splash(&at(1.0 + t as f32, cs));
        }
        assert_eq!(f.splashes.iter().flatten().count(), 4);
        assert!(f.splashes.iter().flatten().all(|s| s.of != (0, 10)), "the oldest went first");
    }
}
