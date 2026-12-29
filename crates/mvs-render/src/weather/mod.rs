//! (the port's own) A match's weather: screen passes over the scene that never change the match, each with an
//! outdoor and an indoor form picked by the stage's row (`stage`). A weather is a time of day (sun, sunset, night)
//! and what falls (rain, thunder, snow), either or both: the time's look is drawn first and the fall's over it, each
//! told the other half of the pair so the two sit together. Drawn before the mutators' looks, so Rising Lava and the
//! floods sit in the weather; Storm Flood's own sky and rain take its place while they are up.
//!
//! Each look is a file of its own (`rain`: Rain and Thunder; `sun`: Sunny, Sunset and Night; `snow`): its form (the
//! screen passes and shader text of its outdoor or indoor look) and its rows (the Params of a frame). This file holds
//! what they share: the kinds, a frame's weather, the stages' rows, Thunder's strikes and the compiled looks.

use std::path::Path;

use crate::Result;
use crate::gpu::Gpu;
use crate::look::{Look, LookFile};
use crate::renderer::Frame;

mod rain;
mod rave;
pub(crate) mod share;
mod snow;
mod sun;

pub use rave::{RaveTier, StageFrame};

/// A weather the renderer draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeatherKind {
    Sunny,
    Sunset,
    Night,
    Rain,
    Thunder,
    Snow,
    /// The hidden time of day: the stage turned into a club.
    Rave,
}

impl WeatherKind {
    pub const ALL: [WeatherKind; 7] = [
        WeatherKind::Sunny,
        WeatherKind::Sunset,
        WeatherKind::Night,
        WeatherKind::Rain,
        WeatherKind::Thunder,
        WeatherKind::Snow,
        WeatherKind::Rave,
    ];

    /// Its name (the preview tool's `--weather`, a look's label).
    pub fn name(self) -> &'static str {
        match self {
            WeatherKind::Sunny => "sunny",
            WeatherKind::Sunset => "sunset",
            WeatherKind::Night => "night",
            WeatherKind::Rain => "rain",
            WeatherKind::Thunder => "thunder",
            WeatherKind::Snow => "snow",
            WeatherKind::Rave => "rave",
        }
    }

    pub fn of_name(name: &str) -> Option<WeatherKind> {
        WeatherKind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The time of day or the fall it is.
    pub fn parts(self) -> (Option<TimeOfDay>, Option<Precip>) {
        match self {
            WeatherKind::Sunny => (Some(TimeOfDay::Day), None),
            WeatherKind::Sunset => (Some(TimeOfDay::Sunset), None),
            WeatherKind::Night => (Some(TimeOfDay::Night), None),
            WeatherKind::Rain => (None, Some(Precip::Rain)),
            WeatherKind::Thunder => (None, Some(Precip::Thunder)),
            WeatherKind::Snow => (None, Some(Precip::Snow)),
            WeatherKind::Rave => (Some(TimeOfDay::Rave), None),
        }
    }
}

/// The time of day a match draws: the sky's light (Sunny's, Sunset's or Night's look), or the hidden Rave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimeOfDay {
    Day,
    Sunset,
    Night,
    /// (the port's own easter egg) The stage as a club: found, never drawn by Random, so not in `ALL`.
    Rave,
}

impl TimeOfDay {
    /// The times a player sees and Random draws from.
    pub const ALL: [TimeOfDay; 3] = [TimeOfDay::Day, TimeOfDay::Sunset, TimeOfDay::Night];

    /// The look that draws it.
    pub fn kind(self) -> WeatherKind {
        match self {
            TimeOfDay::Day => WeatherKind::Sunny,
            TimeOfDay::Sunset => WeatherKind::Sunset,
            TimeOfDay::Night => WeatherKind::Night,
            TimeOfDay::Rave => WeatherKind::Rave,
        }
    }

    /// Its name (the preview tool's `--time`).
    pub fn name(self) -> &'static str {
        match self {
            TimeOfDay::Day => "day",
            TimeOfDay::Sunset => "sunset",
            TimeOfDay::Night => "night",
            TimeOfDay::Rave => "rave",
        }
    }

    pub fn of_name(name: &str) -> Option<TimeOfDay> {
        TimeOfDay::ALL.into_iter().chain([TimeOfDay::Rave]).find(|k| k.name() == name)
    }

    /// The code of `time` in a fall's look's rows (`Params[7].z`): 0 none, 1 day, 2 sunset, 3 night (Rave's
    /// house is a night's).
    pub(crate) fn code(time: Option<TimeOfDay>) -> f32 {
        match time {
            None => 0.0,
            Some(TimeOfDay::Day) => 1.0,
            Some(TimeOfDay::Sunset) => 2.0,
            Some(TimeOfDay::Night | TimeOfDay::Rave) => 3.0,
        }
    }
}

/// What falls from the sky in a match, over its time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Precip {
    Rain,
    Thunder,
    Snow,
}

impl Precip {
    pub const ALL: [Precip; 3] = [Precip::Rain, Precip::Thunder, Precip::Snow];

    /// The look that draws it.
    pub fn kind(self) -> WeatherKind {
        match self {
            Precip::Rain => WeatherKind::Rain,
            Precip::Thunder => WeatherKind::Thunder,
            Precip::Snow => WeatherKind::Snow,
        }
    }

    /// Its name (the preview tool's `--precip`).
    pub fn name(self) -> &'static str {
        self.kind().name()
    }

    pub fn of_name(name: &str) -> Option<Precip> {
        Precip::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// A look's form: its look file (the screen passes in order, eight Params rows) and its shader file's name and text.
/// The same text for two forms compiles once (`shaders.rs` lists each form's entries).
pub(crate) struct Form {
    pub file: LookFile,
    pub shader: (&'static str, &'static str),
}

impl Form {
    /// A form of the screen passes `screen` in the shader file `name` of text `text`.
    #[allow(dead_code)]
    pub(crate) fn new(screen: &[&str], name: &'static str, text: &'static str) -> Form {
        let screen = screen.iter().map(|&s| s.to_owned()).collect();
        Form { file: LookFile { params: vec![[0.0; 4]; 8], screen, ..LookFile::default() }, shader: (name, text) }
    }

    /// The HLSL the form compiles (`shaders.rs` lists it for Linux).
    #[allow(dead_code)]
    pub(crate) fn source(&self) -> String {
        crate::look::source(&self.file, Some(self.shader))
    }
}

/// The form of `kind` indoors or outdoors; None while its look is not written.
pub(crate) fn form(kind: WeatherKind, indoor: bool) -> Option<Form> {
    match kind {
        WeatherKind::Rain | WeatherKind::Thunder => rain::form(kind, indoor),
        WeatherKind::Sunny | WeatherKind::Sunset | WeatherKind::Night => sun::form(kind, indoor),
        WeatherKind::Snow => snow::form(indoor),
        WeatherKind::Rave => Some(rave::form()),
    }
}

/// The Params rows of the look `kind` of `at` on the stage `stage_key` (`row` its weather row).
fn rows(kind: WeatherKind, at: &WeatherAt, stage_key: &str, row: &StageWeather) -> [[f32; 4]; 8] {
    match kind {
        WeatherKind::Rain | WeatherKind::Thunder => rain::rows(kind, at, stage_key, row),
        WeatherKind::Sunny | WeatherKind::Sunset | WeatherKind::Night => sun::rows(kind, at, stage_key, row),
        WeatherKind::Snow => snow::rows(at, stage_key, row),
        // (its rows are the rig's, made in `Weather::draw`)
        WeatherKind::Rave => [[0.0; 4]; 8],
    }
}

/// The weather this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeatherAt {
    /// The time of day drawn; None: the stage's own light, as the build draws it.
    pub time: Option<TimeOfDay>,
    /// What falls; None: nothing.
    pub precip: Option<Precip>,
    /// The looks' clock (seconds). A match's is its ticks' (the same on every game, so the lightning is); the stage
    /// select screen's is its own.
    pub clock: f32,
    /// What the lightning's moments and the look's own draws come from (`mvs_ui::menu::weather::weather_seed`).
    pub seed: u32,
    /// 0 not drawn .. 1 whole: the fade in at a match's start and between the stage select screen's picks.
    pub fade: f32,
}

impl WeatherAt {
    /// The looks it draws, in order: the time's, then the fall's over it. Under Rave no Thunder: its flashes on top of
    /// the strobe would pass the rave's cap on flashes.
    pub fn kinds(&self) -> impl Iterator<Item = WeatherKind> + use<> {
        let precip = self.precip.filter(|p| !(self.time == Some(TimeOfDay::Rave) && *p == Precip::Thunder));
        self.time.map(TimeOfDay::kind).into_iter().chain(precip.map(Precip::kind))
    }
}

/// The stage select screen's camera on a stage: the match's rig drawn wider and drifting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewCam {
    /// The look camera's zoom (`look::LookCamera`; under 1 widens).
    pub zoom: f32,
    /// How far the camera's centre drifts each way (UE Y and Z, cm) and the drift's period (s).
    pub drift: [f32; 2],
    pub period: f32,
}

/// A stage's weather row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageWeather {
    /// Under a roof: no sky is painted and nothing falls on the stage; rain, thunder and snow show past its back
    /// wall, the sun's looks light the room.
    pub indoor: bool,
    /// The weathers the stage does not take (the stage select screen shows them disabled), in `WeatherKind::ALL`'s
    /// order: each look's own word (`rain::off`, `sun::off`, `snow::off`).
    pub off: [bool; 7],
    pub camera: PreviewCam,
}

impl StageWeather {
    pub fn takes(&self, kind: WeatherKind) -> bool {
        !WeatherKind::ALL.iter().zip(self.off).any(|(k, off)| *k == kind && off)
    }

    pub fn takes_time(&self, time: TimeOfDay) -> bool {
        self.takes(time.kind())
    }

    pub fn takes_precip(&self, precip: Precip) -> bool {
        self.takes(precip.kind())
    }
}

/// The row of a stage (`stage::stage_key`); a stage with none takes every weather outdoors.
pub fn stage(key: &str) -> StageWeather {
    let off = WeatherKind::ALL.map(|k| match k {
        WeatherKind::Rain | WeatherKind::Thunder => rain::off(k, key),
        WeatherKind::Sunny | WeatherKind::Sunset | WeatherKind::Night => sun::off(k, key),
        WeatherKind::Snow => snow::off(key),
        WeatherKind::Rave => false,
    });
    StageWeather { indoor: INDOOR.contains(&key), off, camera: camera(key) }
}

/// The stages under a roof: the Batcave, the mansion with its roof on, the throne room and the training rooms.
const INDOOR: [&str; 5] = ["batcave", "scoobydoo", "m008", "trainingroomsmall", "trainingroomlarge"];

/// The stage select screen's camera on the stage `key`: the widest it is drawn. The app draws it nearer where the
/// view with its drift would reach past the blast box's corners (`mvs-app` `backdrop::Fit`), so most stages are drawn
/// at about the match's widest; a stage whose scenery ends inside that view takes a nearer zoom here.
fn camera(key: &str) -> PreviewCam {
    let zoom = match key {
        // (the sky's painted plane ends below the blast box's top)
        "treehousesmall" => 0.88,
        _ => 0.72,
    };
    PreviewCam { zoom, drift: [120.0, 40.0], period: 40.0 }
}

/// A lightning strike of Thunder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    /// When it flashes (seconds on `WeatherAt::clock`).
    pub at: f32,
    /// 0..1.
    pub strength: f32,
    /// Where across the screen (0 left .. 1 right).
    pub side: f32,
    /// A bolt drawn, not only the sky's flash.
    pub bolt: bool,
}

/// Thunder's strikes around `time` for `seed`: the one flashing or last flashed, and the next. The look draws them
/// and the weather's sound plays its thunder at them, so both read this one schedule.
///
/// The clock falls in windows of `STRIKE_WINDOW` seconds, each holding none, one or two strikes at moments hashed of
/// the seed and the window (never nearer than `STRIKE_SPACE` to each other or to a strike of the next window): the
/// gaps run from about a second to several windows, about six seconds on average, on no cycle. A search looks back
/// and on a few windows only, so any time costs the same.
#[allow(clippy::cast_possible_truncation)]
pub fn strikes(seed: u32, time: f32) -> [Option<Strike>; 2] {
    let t = if time.is_finite() { f64::from(time) } else { 0.0 };
    // (`as` saturates: a huge clock stays a window index, and the searches below saturate)
    let now = (t / STRIKE_WINDOW).floor().clamp(-1e15, 1e15) as i64;
    let mut last = None;
    for w in (0..=STRIKE_REACH).map(|k| now.saturating_sub(k)) {
        last = window(seed, w).into_iter().rev().flatten().find(|s| s.at <= time);
        if last.is_some() {
            break;
        }
    }
    let mut next = None;
    for w in (0..=STRIKE_REACH).map(|k| now.saturating_add(k)) {
        next = window(seed, w).into_iter().flatten().find(|s| s.at > time);
        if next.is_some() {
            break;
        }
    }
    [last, next]
}

/// The length of a window of the strikes' schedule (s); with `STRIKE_COUNT` it sets the mean gap.
const STRIKE_WINDOW: f64 = 5.0;
/// A window's chances of no strike and of one (else two): 0.85 strikes a window, a gap of about 5.9 s on average.
const STRIKE_COUNT: [f32; 2] = [0.35, 0.80];
/// The least gap between two strikes (s), and between a strike and its window's edge (half of it).
const STRIKE_SPACE: f64 = 1.2;
/// The chance a strike draws a bolt.
const STRIKE_BOLT: f32 = 0.6;
/// How many windows a search looks back or on (all of them empty: about one time in ten thousand).
const STRIKE_REACH: i64 = 8;

/// The strikes of the schedule's window `w`, in order.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn window(seed: u32, w: i64) -> [Option<Strike>; 2] {
    let mut h = mix((u64::from(seed) << 32) ^ w.cast_unsigned());
    let mut unit = || {
        h = mix(h);
        // (24 bits: exact in an f32)
        (h >> 40) as f32 / 16_777_216.0
    };
    let count = unit();
    let count = usize::from(count >= STRIKE_COUNT[0]) + usize::from(count >= STRIKE_COUNT[1]);
    let edge = STRIKE_SPACE / 2.0;
    let start = w as f64 * STRIKE_WINDOW;
    let offsets = match count {
        0 => [None, None],
        1 => [Some(edge + f64::from(unit()) * (STRIKE_WINDOW - 2.0 * edge)), None],
        _ => {
            // Two order statistics of the span left once the least gap is taken out.
            let span = STRIKE_WINDOW - 2.0 * edge - STRIKE_SPACE;
            let (a, b) = (f64::from(unit()) * span, f64::from(unit()) * span);
            [Some(edge + a.min(b)), Some(edge + a.max(b) + STRIKE_SPACE)]
        }
    };
    offsets.map(|o| {
        o.map(|o| {
            let strength = 0.4 + 0.6 * unit();
            let side = unit();
            Strike { at: (start + o) as f32, strength, side, bolt: unit() < STRIKE_BOLT }
        })
    })
}

/// SplitMix64's finaliser: a well-spread 64-bit hash.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A weather seed as a float in 0..1 (Params[7].y of every look).
#[allow(clippy::cast_precision_loss)]
pub(crate) fn seed_unit(seed: u32) -> f32 {
    (seed >> 8) as f32 / 16_777_216.0
}

/// How far out the sun or the moon sits (cm along its first frame's view): past where the outdoor stages' skies
/// start, so it pans as their far scenery does, not with the screen.
// Unverified: set by eye (the port's own look).
const LIGHT_DEPTH: f64 = 50_000.0;

/// The sun's or the moon's place in the world: where the stage's screen place (`sun::light_uv`) points at its first
/// frame of a weather, `LIGHT_DEPTH` out.
#[derive(Clone, Debug, PartialEq)]
struct LightAnchor {
    stage: String,
    time: TimeOfDay,
    seed: u32,
    /// UE world, cm.
    world: [f64; 3],
}

/// The weathers' compiled looks (each loaded when a match or the stage select screen shows it).
#[derive(Debug, Default)]
pub struct Weather {
    looks: Vec<((WeatherKind, bool), Look)>,
    /// The time's light in the world (the last weather drawn).
    anchor: Option<LightAnchor>,
    /// (the port's own) A stage's blizzard as the snow's flakes take it (`winter::Winter::snow_rows`; zeros: none),
    /// set each frame before `place`.
    pub(crate) blizzard: [f32; 4],
    /// Rave's tier (`Renderer::set_rave_tier`), the frame of the stage it was last drawn on, and its shapes placed
    /// (the list kept between frames; each shape's rows are made anew).
    pub(crate) rave_tier: RaveTier,
    rave_frame: Option<(String, StageFrame)>,
    rave_placed: Vec<crate::look::Placed>,
    /// The frame's share of sky Sunny's and Sunset's looks read (made with the first of them).
    share: Option<share::SkyShare>,
    /// Snow's flake sheets' constants (`snow::sheet_rows`), its look's Tex0, filled each frame it draws.
    sheets: Option<std::sync::Arc<crate::gpu::Texture>>,
}

impl Weather {
    /// Compiles `kind`'s look for the stage `stage_key` (its indoor or outdoor form) when it is not yet.
    pub fn load(
        &mut self,
        gpu: &Gpu,
        assets: &crate::assets::Assets,
        kind: WeatherKind,
        stage_key: &str,
    ) -> Result<()> {
        let key = (kind, stage(stage_key).indoor);
        if self.looks.iter().any(|(k, _)| *k == key) {
            return Ok(());
        }
        let Some(f) = form(kind, key.1) else { return Ok(()) };
        let mut look = Look::build(gpu, assets, f.file, Some(f.shader), Path::new(kind.name()))?;
        if matches!(kind, WeatherKind::Sunny | WeatherKind::Sunset) {
            if self.share.is_none() {
                self.share = Some(share::SkyShare::new(gpu)?);
            }
            let share = self.share.as_ref().expect("made above");
            look.set_texture(0, share.texture.clone());
        }
        if kind == WeatherKind::Snow {
            if self.sheets.is_none() {
                self.sheets = Some(std::sync::Arc::new(gpu.texture(
                    &crate::gpu::TexDesc {
                        kind: crate::gpu::TexKind::D2,
                        size: [snow::SHEETS as u32 * 2, 1, 1],
                        mips: 1,
                        format: mvs_d3d::Dxgi::Common::DXGI_FORMAT_R32G32B32A32_FLOAT,
                        views: crate::gpu::TexViews { srv: true, ..Default::default() },
                    },
                    &[],
                )?));
            }
            look.set_texture(0, self.sheets.clone().expect("made above"));
        }
        self.looks.push((key, look));
        Ok(())
    }

    /// The looks of `at` on the stage `stage_key` (its data `data`) drawn into SceneColor, the time's first and the
    /// fall's over it; `storm` is Storm Flood's own fade (0 none .. 1 whole), which takes the weather's place. False
    /// when nothing was drawn (no look loaded, or nothing of it shows).
    pub(crate) fn draw(
        &mut self,
        fr: &Frame,
        at: &WeatherAt,
        stage_key: &str,
        data: &mvs_data::stage::StageData,
        storm: f32,
        profile: Option<mvs_stage::scene::Weather>,
    ) -> Result<bool> {
        let row = stage(stage_key);
        let at = WeatherAt { fade: at.fade * (1.0 - storm.clamp(0.0, 1.0)), ..*at };
        if at.fade <= 0.0 {
            return Ok(false);
        }
        let blizzard = self.blizzard;
        let light = at.time.filter(|t| *t != TimeOfDay::Rave).map(|t| {
            if profile.is_some_and(|p| p.hide_disc) {
                [-10., -10.]
            } else {
                self.light_at(fr.input.camera, t, stage_key, at.seed)
            }
        });
        if at.time == Some(TimeOfDay::Rave) && self.rave_frame.as_ref().is_none_or(|(k, _)| k != stage_key) {
            self.rave_frame = Some((stage_key.to_owned(), StageFrame::of(stage_key, data)));
        }
        let mut drawn = false;
        for kind in at.kinds() {
            let Some(look) = self.looks.iter_mut().find(|(k, _)| *k == (kind, row.indoor)).map(|(_, l)| l) else {
                continue;
            };
            if kind == WeatherKind::Rave {
                let Some((_, frame)) = &self.rave_frame else { continue };
                let rig = rave::rig(&at, frame, self.rave_tier);
                rave::place(&rig, frame, fr.input.camera, &mut self.rave_placed);
                look.file.params = rave::rows(&rig, &at, frame).to_vec();
                look.time = at.clock;
                look.draw_placed(fr, &self.rave_placed, true)?;
                drawn = true;
                continue;
            }
            let mut rows = rows(kind, &at, stage_key, &row);
            if let Some(p) = profile {
                match kind {
                    WeatherKind::Rain | WeatherKind::Thunder => {
                        rows[3][3] = p.lightning;
                        rows[7][0] *= p.precipitation;
                    }
                    WeatherKind::Snow => {
                        snow::profile(&mut rows, &at, p);
                        rows[7][0] *= p.precipitation;
                    }
                    _ => {}
                }
            }
            if kind == WeatherKind::Snow {
                rows[snow::BLIZZARD_ROW] = blizzard;
                if let Some(t) = &self.sheets {
                    let data = snow::sheet_rows(&rows, at.clock);
                    // SAFETY: a default-usage 2D texture of SHEETS x 2 RGBA32F texels, one row of them in `data`.
                    unsafe {
                        fr.gpu.ctx.UpdateSubresource(&t.res, 0, None, data.as_ptr().cast(), 16 * data.len() as u32, 0);
                    }
                }
            }
            // (the sun or the moon where its world place is seen this frame)
            if let Some([u, v]) = light {
                let (row, at) = match kind {
                    WeatherKind::Sunny | WeatherKind::Sunset | WeatherKind::Night => (0, 0),
                    WeatherKind::Rain | WeatherKind::Thunder => (7, 2),
                    // (Rave draws above and has no light)
                    WeatherKind::Snow | WeatherKind::Rave => (3, 0),
                };
                rows[row][at] = u;
                rows[row][at + 1] = v;
            }
            if let (WeatherKind::Sunny | WeatherKind::Sunset, Some(share)) = (kind, &self.share) {
                // (Seen's spiral: the sun's place and its radius, `weather_sun.hlsl`)
                share.count(fr, rows[3][0], row.indoor, [rows[0][0], rows[0][1], rows[0][2] * 0.6]);
            }
            look.file.params = rows.to_vec();
            look.time = at.clock;
            look.draw(fr)?;
            drawn = true;
        }
        Ok(drawn)
    }

    /// The screen place (uv) of the light of `time` through `cam`: its world place set at the weather's first frame
    /// from the stage's screen place, then seen from wherever the camera goes.
    fn light_at(&mut self, cam: &mvs_view::Camera, time: TimeOfDay, stage_key: &str, seed: u32) -> [f32; 2] {
        let m = crate::lighting::translated_world_to_clip(cam);
        let same = |a: &LightAnchor| a.stage == stage_key && a.time == time && a.seed == seed;
        if !self.anchor.as_ref().is_some_and(same) {
            let uv = sun::light_uv(time, stage_key);
            let world = anchor_of(&m, cam.origin, uv);
            self.anchor = Some(LightAnchor { stage: stage_key.to_owned(), time, seed, world });
        }
        let world = self.anchor.as_ref().map_or([0.0; 3], |a| a.world);
        uv_of(&m, cam.origin, world)
    }
}

/// A row vector times `m` (HLSL's `mul(v, M)` of a row-major M).
fn row_mul(v: [f64; 4], m: &mvs_view::M4) -> [f64; 4] {
    let mut out = [0.0; 4];
    for (j, o) in out.iter_mut().enumerate() {
        *o = (0..4).map(|i| v[i] * m[i][j]).sum();
    }
    out
}

/// The world point `LIGHT_DEPTH` out along the screen place `uv` through translated-world-to-clip `m` from
/// `origin`.
fn anchor_of(m: &mvs_view::M4, origin: [f64; 3], uv: [f32; 2]) -> [f64; 3] {
    let inv = crate::view::inverse(m);
    let clip = [f64::from(uv[0]) * 2.0 - 1.0, 1.0 - f64::from(uv[1]) * 2.0, 0.5, 1.0];
    let p = row_mul(clip, &inv);
    let p = [p[0] / p[3], p[1] / p[3], p[2] / p[3]];
    let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-9);
    [0, 1, 2].map(|k| origin[k] + p[k] / len * LIGHT_DEPTH)
}

/// The screen place (uv) of the world point `world` through `m` from `origin`; far off the screen behind it.
#[allow(clippy::cast_possible_truncation)]
fn uv_of(m: &mvs_view::M4, origin: [f64; 3], world: [f64; 3]) -> [f32; 2] {
    let c = row_mul([world[0] - origin[0], world[1] - origin[1], world[2] - origin[2], 1.0], m);
    if c[3] <= 1e-6 {
        return [-10.0, -10.0];
    }
    [(c[0] / c[3] * 0.5 + 0.5) as f32, (0.5 - c[1] / c[3] * 0.5) as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every look's rows for every time (Rave included) under every fall, on every stage the weather knows, are
    /// made without a panic and are finite.
    #[test]
    fn every_time_and_fall_makes_its_rows() {
        let times = TimeOfDay::ALL.into_iter().chain([TimeOfDay::Rave]).map(Some).chain([None]);
        for time in times {
            for precip in Precip::ALL.into_iter().map(Some).chain([None]) {
                let at = WeatherAt { time, precip, clock: 33.3, seed: 7, fade: 1.0 };
                for key in ["m011", "treehouse", "batcave", "trainingroomlarge", "m009", "no_such_stage"] {
                    let row = stage(key);
                    for kind in at.kinds() {
                        let r = rows(kind, &at, key, &row);
                        assert!(r.iter().flatten().all(|v| v.is_finite()), "{time:?} {precip:?} {key} {kind:?}");
                    }
                }
                if time == Some(TimeOfDay::Rave) {
                    assert!(at.kinds().all(|k| k != WeatherKind::Thunder));
                }
            }
        }
    }

    #[test]
    fn the_light_is_set_in_the_world_and_pans_a_little() {
        // a camera looking along +X: clip x = Y, y = Z, w = X
        let m: mvs_view::M4 = [[0.0, 0.0, 0.1, 1.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 10.0, 0.0]];
        let origin = [100.0, -50.0, 300.0];
        let world = anchor_of(&m, origin, [0.3, 0.2]);
        let d = [0, 1, 2].map(|k| world[k] - origin[k]);
        assert!(((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - LIGHT_DEPTH).abs() < 1.0, "{world:?}");
        let back = uv_of(&m, origin, world);
        assert!((back[0] - 0.3).abs() < 1e-4 && (back[1] - 0.2).abs() < 1e-4, "{back:?}");
        // the camera pans 15 m: the light moves against it, a little
        let moved = uv_of(&m, [origin[0], origin[1] + 1500.0, origin[2]], world);
        assert!(moved[0] < back[0] && back[0] - moved[0] < 0.05, "{moved:?}");
    }

    /// Every strike of `seed` from 0 to `end` s, in order, found by walking the schedule.
    fn walk(seed: u32, end: f32) -> Vec<Strike> {
        let mut out: Vec<Strike> = Vec::new();
        let mut t = 0.0;
        while let [_, Some(next)] = strikes(seed, t) {
            if next.at > end {
                break;
            }
            out.push(next);
            t = next.at;
        }
        out
    }

    #[test]
    fn the_same_seed_and_time_give_the_same_strikes() {
        for t in [0.0, 3.3, 61.7, 3600.25] {
            assert_eq!(strikes(7, t), strikes(7, t));
        }
        assert_ne!(walk(7, 120.0), walk(8, 120.0), "another seed, another schedule");
    }

    #[test]
    fn the_gaps_vary_about_six_seconds() {
        let all = walk(12345, 3600.0);
        let gaps: Vec<f32> = all.windows(2).map(|w| w[1].at - w[0].at).collect();
        let mean = gaps.iter().sum::<f32>() / gaps.len() as f32;
        assert!((5.0..7.0).contains(&mean), "mean gap {mean}");
        let (lo, hi) = gaps.iter().fold((f32::MAX, 0.0f32), |(lo, hi), &g| (lo.min(g), hi.max(g)));
        assert!((1.19..2.0).contains(&lo) && hi > 12.0, "gaps {lo} .. {hi}");
        // Nothing evenly spaced: the gaps spread about as widely as their mean.
        let spread = (gaps.iter().map(|g| (g - mean) * (g - mean)).sum::<f32>() / gaps.len() as f32).sqrt();
        assert!(spread > 0.5 * mean, "spread {spread}");
        assert!(all.iter().any(|s| s.bolt) && all.iter().any(|s| !s.bolt));
        assert!(all.iter().all(|s| (0.4..=1.0).contains(&s.strength) && (0.0..1.0).contains(&s.side)));
    }

    #[test]
    fn a_strike_is_the_same_from_before_and_after_it() {
        for s in walk(99, 300.0) {
            let [_, next] = strikes(99, s.at - 0.01);
            let [last, _] = strikes(99, s.at + 0.01);
            assert_eq!(next, Some(s));
            assert_eq!(last, Some(s));
            assert_eq!(strikes(99, s.at)[0], Some(s), "flashing at its moment");
        }
    }

    #[test]
    fn huge_and_odd_times_do_not_panic() {
        for t in [f32::MAX, f32::MIN, 1e12, -1e12, f32::NAN, f32::INFINITY, -5.0] {
            let _ = strikes(u32::MAX, t);
        }
        let [last, next] = strikes(3, 1.0e6);
        assert!(last.is_some_and(|s| s.at <= 1.0e6) && next.is_some_and(|s| s.at > 1.0e6));
    }
}
