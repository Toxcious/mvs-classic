//! (the port's own) Snow's look (`look/weather_snow.hlsl`): snow lying on what faces up and building up over the
//! match's first stretch, the cold grade under a pale overcast sky, flakes falling at many depths with gusts through
//! them and frost in the screen's corners. Under a roof (`StageWeather::indoor`) nothing settles and no sky is
//! painted: the flakes fall past the back wall alone.
//!
//! Over a time of day (`WeatherAt::time`, drawn first) the snow takes its light: its soft sun sits where the time's
//! sun or moon does, the overcast thins so a sunny or a sunset sky shows through, and the sky, the fog and the flakes
//! go warm at sunset and a moonlit blue at night.
//!
//! Every look's rows share two places: Params[7].x is the frame's fade (`WeatherAt::fade`, 0 not drawn .. 1 whole:
//! each pass ends in a lerp from the scene's colour by it) and Params[7].y the weather's seed as a float in 0..1.

use super::{Form, StageWeather, TimeOfDay, WeatherAt};

const SHADER: &str = include_str!("../look/weather_snow.hlsl");

/// (the port's own) The row a stage's blizzard drives the flakes by (`Weather::blizzard`): their drift's offset
/// across (UE Y, cm), their slant (0..1) and thickening (0..1); all 0 without one, which draws as before.
pub(super) const BLIZZARD_ROW: usize = 6;

/// The cover's build-up: it eases in with this time constant (s) and is whole at `BUILD_END` (s), within a short
/// match's first stretch; the stage select screen's clock starts past it, so the cover there is settled.
const BUILD_TAU: f32 = 10.0;
const BUILD_END: f32 = 40.0;
/// The flakes: density (0..1), wind strength, fall speed scale, the near (out of focus) flakes' opacity.
const FLAKES: [f32; 4] = [0.9, 1.0, 1.0, 0.32];
/// The grade's amount (0..1).
const GRADE: f32 = 1.0;
/// The sun's place on the screen (uv) and strength, and the frost in the corners.
const SUN: [f32; 4] = [0.8, 0.1, 0.6, 0.6];
// Unverified: set by eye on the previews (Sky Arena, Tree Fort).
/// Over a time of day (Day, Sunset, Night, Rave): the glow's strength at its sun or moon, and how much of the overcast is
/// kept (a factor on the stage's own share): a sunny or a sunset sky shows through, a night stays overcast and a rave
/// is a night with no moon.
const TIME_LIGHT: [f32; 4] = [0.8, 0.9, 0.25, 0.0];
const TIME_OVERCAST: [f32; 4] = [0.55, 0.6, 1.0, 1.0];

/// How a stage takes the snow.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Treatment {
    /// How much settles (0..1; 0 under a roof).
    cover: f32,
    /// Where the sky (what wrote no G-buffer) starts (cm from the camera), its blend length (cm) and how much of it
    /// turns to the pale overcast (0..1: a painted backdrop keeps more of its own).
    sky: [f32; 3],
    /// The distance fog's start and length (cm from the camera), and the low mist's top (UE Z, cm).
    fog: [f32; 3],
    /// Under a roof: the depth the flakes start at (cm from the camera: past the back wall).
    indoor_from: f32,
    /// On a night stage, how much paler the snow in shade stays than the ground it lies on (0..1).
    night: f32,
}

/// The treatment as previewed on Sky Arena.
const OUTDOOR: Treatment = Treatment {
    cover: 1.0,
    sky: [9000.0, 3000.0, 0.68],
    fog: [16000.0, 60000.0, -300.0],
    indoor_from: 0.0,
    night: 0.0,
};

/// Under a roof, as previewed in the Batcave and the mansion.
const INDOOR: Treatment = Treatment { cover: 0.0, indoor_from: 11500.0, ..OUTDOOR };

/// The treatment of the stage `stage_key`, None where the look is off.
fn treatment(stage_key: &str) -> Option<Treatment> {
    Some(match stage_key {
        // Sky Arena and the grid stages: as previewed.
        "m011"
        | "m011_small"
        | "m011_largenoplat"
        | "m011_smallnoplat"
        | "classic3platform_small"
        | "classic3platform_large" => OUTDOOR,
        // The mansion with its roof off and the town's court: night, the snow kept paler than the ground.
        "scoobydoo_noroof" | "m010" => Treatment { night: 1.0, ..OUTDOOR },
        // The Tree Fort: its painted hills and sky keep more of their own.
        "treehouse" | "treehousesmall" | "treehouse_1plat_large" => {
            Treatment { sky: [9000.0, 3000.0, 0.35], ..OUTDOOR }
        }
        // The concert stage: the giant painted faces far behind it stay readable (a thin fog that starts further out).
        "m009" | "m009_small" => Treatment { sky: [9000.0, 3000.0, 0.08], fog: [80000.0, 250000.0, -300.0], ..OUTDOOR },
        // The trophy room's island: its cliffs and falls lie far off; the fog starts further out.
        "trophyroom_largeplatform" | "trophyroom_2platforms" | "trophyroom_tutorial" => {
            Treatment { sky: [9000.0, 3000.0, 0.4], fog: [30000.0, 120000.0, -300.0], ..OUTDOOR }
        }
        // Under a roof: the Batcave, the mansion and the throne room show the flakes past their back walls.
        "batcave" | "scoobydoo" | "m008" => INDOOR,
        // The training rooms: a closed grid box with nothing past its walls, so no flake would show and the grade
        // alone does not read as snow.
        "trainingroomsmall" | "trainingroomlarge" => return None,
        // (a stage the table does not know: as previewed, under a roof where its row says so)
        _ if super::INDOOR.contains(&stage_key) => INDOOR,
        _ => OUTDOOR,
    })
}

/// The look's form: the same passes indoors and out (the rows tell them apart).
#[allow(clippy::unnecessary_wraps)]
pub(super) fn form(indoor: bool) -> Option<Form> {
    let _ = indoor;
    Some(Form::new(&["Cold", "Flakes"], "weather_snow.hlsl", SHADER))
}

/// Whether the stage `stage_key` does not take the look (the stage select screen shows it disabled there): only
/// where it cannot be made to read well, indoors included.
pub(super) fn off(stage_key: &str) -> bool {
    treatment(stage_key).is_none()
}

/// How far the cover has built up (0..1) `time` seconds into the weather.
fn build(time: f32) -> f32 {
    let f = |t: f32| 1.0 - (-t / BUILD_TAU).exp();
    (f(time.max(0.0)) / f(BUILD_END)).min(1.0)
}

/// Its Params rows of `at` on the stage `stage_key` (`row` its weather row).
/// The flakes' sheets (`look/weather_snow.hlsl` SHEETS).
pub(super) const SHEETS: usize = 14;

/// The flakes' sheets' constants at the look's clock `time` under its rows `rows`, two texels a sheet as the Flakes
/// pass reads them (Tex0): its place behind the camera (cm along UE X), its cell's width, its fall speed and its
/// offset; then its drift (cm along UE Y). The shader's own math (HashI, Noise, Drift) in f32, made once a frame
/// rather than in every pixel.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
pub(super) fn sheet_rows(rows: &[[f32; 4]; 8], time: f32) -> [[f32; 4]; SHEETS * 2] {
    let seed = rows[7][1];
    let salt = (seed * 16_777_216.0) as u32;
    let mut out = [[0.0f32; 4]; SHEETS * 2];
    for k in 0..SHEETS {
        let fk = k as f32 / (SHEETS - 1) as f32;
        let ki = k as i32;
        let x = -1900.0 - 11000.0 * fk.powf(1.35) - 260.0 * hash_i([ki, 1], salt);
        let cw = 260.0 + (150.0 - 260.0) * fk + 30.0 * hash_i([ki, 3], salt);
        let fall = (70.0 + 45.0 * hash_i([ki, 4], salt)) * rows[1][2];
        let off = 57.0 * k as f32 + 900.0 * hash_i([ki, 5], salt);
        let sd = k as f32 * 1.37 + seed * 5.0;
        out[k * 2] = [x, cw, fall, off];
        out[k * 2 + 1] = [drift(rows[1][1], seed, time, sd), 0.0, 0.0, 0.0];
    }
    out
}

/// `weather_snow.hlsl` HashI.
fn hash_i(c: [i32; 2], salt: u32) -> f32 {
    #[allow(clippy::cast_sign_loss)]
    let mut h = (c[0] as u32).wrapping_mul(0x8da6_b343)
        ^ (c[1] as u32).wrapping_mul(0xd816_3841)
        ^ salt.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    #[allow(clippy::cast_precision_loss)]
    let v = (h & 0x00ff_ffff) as f32;
    v / 16_777_216.0
}

/// HLSL's frac.
fn frac(x: f32) -> f32 {
    x - x.floor()
}

/// `look/prelude.hlsl` Hash.
fn hash(p: [f32; 2]) -> f32 {
    let mut p = [frac(p[0] * 123.34), frac(p[1] * 456.21)];
    let d = p[0] * (p[0] + 45.32) + p[1] * (p[1] + 45.32);
    p = [p[0] + d, p[1] + d];
    frac(p[0] * p[1])
}

/// `look/prelude.hlsl` Noise.
fn noise(p: [f32; 2]) -> f32 {
    let i = [p[0].floor(), p[1].floor()];
    let f = [p[0] - i[0], p[1] - i[1]];
    let u = f.map(|f| f * f * (3.0 - 2.0 * f));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let a = lerp(hash(i), hash([i[0] + 1.0, i[1]]), u[0]);
    let b = lerp(hash([i[0], i[1] + 1.0]), hash([i[0] + 1.0, i[1] + 1.0]), u[0]);
    lerp(a, b, u[1])
}

/// `weather_snow.hlsl` Drift: the wind `wind` (Params[1].y), the weather's seed `seed` (Params[7].y).
fn drift(wind: f32, seed: f32, t: f32, sheet: f32) -> f32 {
    let s = seed * 61.0;
    let t = t + sheet * 0.9;
    let g = 520.0 * noise([t * 0.11, 3.1 + s]) + 210.0 * noise([t * 0.27, 8.7 + s]) + 40.0 * noise([t * 0.7, 1.3 + s]);
    wind * (-38.0 * t + g * 1.25)
}

pub(super) fn rows(at: &WeatherAt, stage_key: &str, row: &StageWeather) -> [[f32; 4]; 8] {
    let mut rows = [[0.0f32; 4]; 8];
    rows[7] = [at.fade, super::seed_unit(at.seed), 0.0, 0.0];
    let Some(t) = treatment(stage_key) else {
        rows[7][0] = 0.0;
        return rows;
    };
    let (cover, outdoor) = if row.indoor { (0.0, 0.0) } else { (t.cover, 1.0) };
    rows[0] = [build(at.clock), cover, outdoor, 0.0];
    rows[1] = FLAKES;
    rows[2] = [GRADE, t.fog[0], t.fog[1], t.fog[2]];
    rows[3] = SUN;
    rows[4] = [t.sky[0], t.sky[1], t.indoor_from, t.sky[2]];
    rows[5] = [t.night, 0.0, 0.0, 0.0];
    if let Some(time) = at.time {
        let k = time as usize;
        let light = super::sun::light_uv(time, stage_key);
        rows[3] = [light[0], light[1], TIME_LIGHT[k], SUN[3]];
        rows[4][3] *= TIME_OVERCAST[k];
        if matches!(time, TimeOfDay::Night | TimeOfDay::Rave) {
            rows[5][0] = 1.0;
        }
    }
    rows[7][2] = TimeOfDay::code(at.time);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stages (`mvs-import` `kinds/gamedata` `STAGES`).
    const STAGES: [&str; 21] = [
        "trainingroomsmall",
        "m011_largenoplat",
        "m011_smallnoplat",
        "m011",
        "m011_small",
        "classic3platform_small",
        "classic3platform_large",
        "trainingroomlarge",
        "trophyroom_largeplatform",
        "trophyroom_2platforms",
        "treehouse",
        "treehousesmall",
        "treehouse_1plat_large",
        "m009",
        "m009_small",
        "scoobydoo",
        "scoobydoo_noroof",
        "batcave",
        "m008",
        "m010",
        "trophyroom_tutorial",
    ];

    #[test]
    fn the_cover_builds_without_a_pop_and_settles_within_a_match() {
        assert!(build(0.0).abs() < 1e-6, "no cover at the start");
        let mut last = 0.0;
        for k in 1..=600 {
            let b = build(k as f32 * 0.1);
            assert!(b >= last && b - last < 0.02, "a smooth build: {last} to {b} at {k}");
            last = b;
        }
        assert!(build(8.0) > 0.4 && build(8.0) < 0.7, "under way after a few seconds");
        assert!((build(BUILD_END) - 1.0).abs() < 1e-6 && (build(600.0) - 1.0).abs() < 1e-6, "settled");
    }

    #[test]
    fn nothing_settles_under_a_roof() {
        for key in STAGES {
            let row = super::super::stage(key);
            if row.takes(super::super::WeatherKind::Snow) {
                let at = WeatherAt {
                    time: None,
                    precip: Some(super::super::Precip::Snow),
                    clock: 600.0,
                    seed: 7,
                    fade: 1.0,
                };
                let r = rows(&at, key, &row);
                assert!(!row.indoor || r[0][1] == 0.0, "{key}: nothing settles under a roof");
                assert!(r[7][0] == 1.0, "{key}: drawn");
            }
        }
    }
}
