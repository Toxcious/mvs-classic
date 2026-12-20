//! (the port's own) Rain's and Thunder's looks (`look/weather_rain.hlsl`): the approved looks of the weather previews,
//! a sky pass (the grade, the sky, mist, wet floors with mirroring pools and ripple rings, the lightning's light and
//! far bolt) and a rain pass (streaks on sheets at many depths that end on the stage's ground and platforms, splashes,
//! far haze). Thunder's lightning follows `super::strikes`, so the
//! look and the thunder's sound share one schedule and every game of a match flashes together.
//!
//! Over a time of day (`WeatherAt::time`, drawn first) the rain takes its light: the cloud, the mist and the drops
//! moonlit at night (its darkening eased where Night's already darkens) and warm at sunset, Rain's cloud glowing
//! where the sun or the moon sits behind it; with none, the look as it was approved.
//!
//! Every look's rows share two places: Params[7].x is the frame's fade (`WeatherAt::fade`, 0 not drawn .. 1 whole:
//! each pass ends in a lerp from the scene's colour by it) and Params[7].y the weather's seed as a float in 0..1.

use super::{Form, StageWeather, TimeOfDay, WeatherAt, WeatherKind};

const SHADER: &str = include_str!("../look/weather_rain.hlsl");

/// Rain's rows: Params[0] the rain's strength and density, Params[1].y..w the mist, the wet floors and the
/// splashes, Params[2] the darkness, the sky's share of the far scene, the slant and the gusts.
// Unverified: the drops' strength and density set by eye on Sky Arena and Tree Fort, thinned from the first approved
// look (1.0, 0.22) so the fighters read through it; under a roof the rain past the openings keeps those.
const RAIN: [f32; 2] = [0.65, 0.15];
const RAIN_INDOORS: [f32; 2] = [1.0, 0.22];
const RAIN_MIST: [f32; 3] = [0.45, 0.85, 1.0];
const RAIN_MIST_INDOORS: f32 = 0.35;
const RAIN_SKY: [f32; 4] = [0.0, 0.85, 0.08, 0.0];
const RAIN_DARK_INDOORS: f32 = 0.15;
/// Thunder's, the same places: heavier, slanted and gusting rain, a dark storm sky.
const THUNDER: [f32; 2] = [0.56, 0.19];
const THUNDER_INDOORS: [f32; 2] = [0.75, 0.25];
const THUNDER_MIST: [f32; 3] = [0.55, 1.0, 1.3];
const THUNDER_MIST_INDOORS: f32 = 0.4;
const THUNDER_SKY: [f32; 4] = [1.0, 0.92, 0.32, 1.0];
const THUNDER_DARK_INDOORS: f32 = 0.8;
/// The lightning's strength (Params[3].x).
const LIGHTNING: f32 = 0.7;
/// A strike's row while there is none: seconds since it far past, strength 0.
const NO_STRIKE: [f32; 4] = [99.0, 0.0, 0.0, 0.0];

/// Where a stage's weather sits: what the look needs of its scenery.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    /// The mist's top (UE Z, cm) for Rain and Thunder: it thickens below.
    mist_top: [f32; 2],
    /// The nearest rain sheet (UE X, cm; the camera looks along -X, the fighters stand at 0).
    sheet: f32,
    /// The far bolt's distance (cm along the view): it shows only where the scene lies beyond.
    bolt: f32,
    /// Indoors: the back wall (UE X, cm), the scene's distance (cm) beyond which the rain shows through an opening
    /// and the rain's strength there (0: none seen).
    wall: f32,
    opening: f32,
    indoor_rain: f32,
}

/// An outdoor stage's place as the previews were approved on Sky Arena and Tree Fort, with no bolt: the stages
/// whose sky lies apart from their scenery name its distance (`place`).
const OUTDOORS: Place =
    Place { mist_top: [120.0, 80.0], sheet: 1500.0, bolt: NO_BOLT, wall: 0.0, opening: 0.0, indoor_rain: 0.0 };
/// An indoor stage's: no rain seen (the mansion's and the throne room's windows are painted), the grade and the
/// flashes carry the storm.
const INDOORS: Place =
    Place { mist_top: [120.0, 80.0], sheet: 1500.0, bolt: NO_BOLT, wall: -5000.0, opening: NO_BOLT, indoor_rain: 0.0 };
/// A distance no scene reaches.
const NO_BOLT: f32 = 1e9;

/// The place of the stage `stage_key` (`indoor` its row's word). The distances are where each stage's sky starts
/// (the stands of Sky Arena, Tree Fort's and the mansion's painted hills, the Batcave's rock all lie nearer).
fn place(stage_key: &str, indoor: bool) -> Place {
    let base = if indoor { INDOORS } else { OUTDOORS };
    let bolt = |bolt| Place { bolt, ..base };
    match stage_key {
        // (Moonbridge: Sky Arena under its own sky)
        "m011" | "m011_small" | "m011_largenoplat" | "m011_smallnoplat" | "moonbridge" => bolt(25_500.0),
        "treehouse" | "treehousesmall" | "treehouse_1plat_large" | "m010" => bolt(18_500.0),
        "scoobydoo_noroof" => bolt(16_500.0),
        "trophyroom_largeplatform" | "trophyroom_2platforms" | "trophyroom_tutorial" => bolt(50_000.0),
        // The cave's openings show the night far beyond: the rain falls there, past its back wall.
        "batcave" => Place { wall: -8000.0, opening: 45_000.0, indoor_rain: 1.2, ..base },
        _ => base,
    }
}

/// The look's form of `kind` (Rain or Thunder). Indoors and out share it: the rows tell them apart.
pub(super) fn form(kind: WeatherKind, indoor: bool) -> Option<Form> {
    let _ = indoor;
    let screen: &[&str] = match kind {
        WeatherKind::Rain => &["RainSky", "RainFall"],
        WeatherKind::Thunder => &["ThunderSky", "ThunderRain"],
        _ => return None,
    };
    Some(Form::new(screen, "weather_rain.hlsl", SHADER))
}

/// Whether the stage `stage_key` does not take the look (the stage select screen shows it disabled there): only
/// where it cannot be made to read well, indoors included.
pub(super) fn off(kind: WeatherKind, stage_key: &str) -> bool {
    match stage_key {
        // A grid in a void: nothing outside to rain or flash in.
        "trainingroomsmall" | "trainingroomlarge" => true,
        // The throne room has no opening and its window is painted: Rain's grade alone does not read as rain there;
        // Thunder's flashes do.
        "m008" => kind == WeatherKind::Rain,
        _ => false,
    }
}

/// Its Params rows of the look `kind` (Rain or Thunder) of `at` on the stage `stage_key` (`row` its weather row).
pub(super) fn rows(kind: WeatherKind, at: &WeatherAt, stage_key: &str, row: &StageWeather) -> [[f32; 4]; 8] {
    let p = place(stage_key, row.indoor);
    let thunder = kind == WeatherKind::Thunder;
    let rain = match (thunder, row.indoor) {
        (false, false) => RAIN,
        (false, true) => RAIN_INDOORS,
        (true, false) => THUNDER,
        (true, true) => THUNDER_INDOORS,
    };
    let (mist, mist_in, sky, dark_in) = if thunder {
        (THUNDER_MIST, THUNDER_MIST_INDOORS, THUNDER_SKY, THUNDER_DARK_INDOORS)
    } else {
        (RAIN_MIST, RAIN_MIST_INDOORS, RAIN_SKY, RAIN_DARK_INDOORS)
    };
    let mut rows = [[0.0f32; 4]; 8];
    rows[0] = [rain[0], rain[1], TimeOfDay::code(at.time), p.sheet];
    rows[1] = [p.mist_top[usize::from(thunder)], if row.indoor { mist_in } else { mist[0] }, mist[1], mist[2]];
    rows[2] = sky;
    rows[3] = [0.0, 0.0, 0.0, p.bolt];
    if row.indoor {
        rows[2][0] = dark_in;
        rows[4] = [1.0, p.wall, p.opening, p.indoor_rain];
    }
    rows[5] = NO_STRIKE;
    rows[6] = NO_STRIKE;
    if thunder {
        rows[3][0] = LIGHTNING;
        for (k, s) in super::strikes(at.seed, at.clock).into_iter().enumerate() {
            if let Some(s) = s {
                rows[5 + k] = [at.clock - s.at, s.strength, s.side, if s.bolt { 1.0 } else { 0.0 }];
                // (the seed the shader hashes the bolt's shape and the light's slant of)
                rows[3][1 + k] = (s.side * 7.31 + s.strength * 3.17).fract();
            }
        }
    }
    let light = at.time.map_or([0.0; 2], |t| super::sun::light_uv(t, stage_key));
    rows[7] = [at.fade, super::seed_unit(at.seed), light[0], light[1]];
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thunder_rows_hold_the_schedule_strikes() {
        let at = WeatherAt { time: None, precip: Some(super::super::Precip::Thunder), clock: 30.0, seed: 4, fade: 0.5 };
        let row = super::super::stage("m011");
        let r = rows(WeatherKind::Thunder, &at, "m011", &row);
        let [last, next] = super::super::strikes(4, 30.0);
        let (last, next) = (last.expect("a strike before 30 s"), next.expect("one after"));
        assert_eq!(r[5][0], 30.0 - last.at);
        assert!(r[6][0] < 0.0 && r[6][1] == next.strength);
        assert_eq!(r[7][0], 0.5);
        let rain = rows(WeatherKind::Rain, &at, "m011", &row);
        assert_eq!((rain[3][0], rain[5][1], rain[6][1]), (0.0, 0.0, 0.0), "no lightning in the rain");
        assert_eq!((rain[0][2], rain[7][2], rain[7][3]), (0.0, 0.0, 0.0), "no time under it");
        let night = rows(WeatherKind::Rain, &WeatherAt { time: Some(TimeOfDay::Night), ..at }, "m011", &row);
        assert_eq!(night[0][2], 3.0);
        assert_eq!([night[7][2], night[7][3]], super::super::sun::light_uv(TimeOfDay::Night, "m011"));
    }
}
