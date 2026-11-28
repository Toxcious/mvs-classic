//! (the port's own) Sunny's, Sunset's and Night's looks (`look/weather_sun.hlsl`), one screen pass each, and where
//! each stage puts its sky, its sun and its moon.
//!
//! Every look's rows share two places: Params[7].x is the frame's fade (`WeatherAt::fade`, 0 not drawn .. 1 whole:
//! each pass ends in a lerp from the scene's colour by it) and Params[7].y the weather's seed as a float in 0..1.

use super::{Form, StageWeather, WeatherAt, WeatherKind};

const SHADER: &str = include_str!("../look/weather_sun.hlsl");
const SHADER_NAME: &str = "weather_sun.hlsl";

/// Sunny: the sun's size and strength (Params[0].zw); cloud shadow, motes, heat shimmer (Params[1].yzw); shafts,
/// flare, warm grade, saturation (Params[2]).
const SUNNY_SUN: [f32; 2] = [0.026, 1.0];
const SUNNY_AIR: [f32; 3] = [0.4, 0.22, 0.8];
const SUNNY_GRADE: [f32; 4] = [0.9, 1.0, 0.85, 1.22];
/// Sunset: the sun's size and strength; embers, haze, shafts; grade, side light, sky gradient, saturation.
const SUNSET_SUN: [f32; 2] = [0.046, 1.0];
const SUNSET_AIR: [f32; 3] = [0.26, 0.25, 1.2];
const SUNSET_GRADE: [f32; 4] = [1.0, 1.1, 0.9, 1.15];
/// Night: the moon's size and strength; fireflies, stars, shooting-star chance per 7 s; the fighters' plane's
/// brightness kept, rim, the plane's half-width (cm, UE X) (Params[2].yzw: the world's is the stage's own).
const NIGHT_MOON: [f32; 2] = [0.026, 1.0];
const NIGHT_AIR: [f32; 3] = [0.45, 1.0, 0.45];
const NIGHT_GRADE: [f32; 3] = [0.62, 0.5, 220.0];
/// Night's darkening of the far scenery outdoors and indoors.
const NIGHT_FAR: [f32; 2] = [0.35, 0.1];

/// The looks' clock starts this far in (s), plus up to `TIME_SPREAD` by the seed, so the clouds, the specks and the
/// shooting stars of two matches differ.
const TIME_START: f32 = 40.0;
const TIME_SPREAD: f32 = 600.0;

/// The indoor light's height above the picture's top (uv y), between the two by the seed: high and steep, or low and
/// slanting across.
const LIGHT_HIGH: [f32; 2] = [-0.25, -0.95];

/// A sky depth that no scene reaches: the stage shows no sky (the shader marches no shafts).
const NO_SKY: f32 = 1.0e9;

/// A stage's places for the three looks.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    /// Where its sky starts (cm along the view; the G-buffer is unwritten there and past it).
    sky: f32,
    /// The sun's place on the screen (uv) for Sunny and for Sunset, the moon's for Night.
    sun: [f32; 2],
    sunset: [f32; 2],
    moon: [f32; 2],
    /// The beams where no sky shows (0..1).
    beams: f32,
    /// Indoors: the light's place across the picture's top (uv x), between the two by the seed.
    light: [f32; 2],
    /// The floor's height (UE Z, cm): the fireflies fly about it.
    floor: f32,
    /// Night's brightness kept by the world behind the fighters' plane.
    night_world: f32,
    /// A stage that is already night, under Sunny and Sunset: how much of its sky turns a day blue (0..1) and the
    /// lift of its world's darks (1 none).
    day: [f32; 2],
    /// How much of a painted backdrop in its sky (figures, not clouds) each look keeps (0..1).
    backdrop: f32,
    /// The looks the stage does not take: Sunny, Sunset, Night.
    off: [bool; 3],
}

const OUTDOOR: Place = Place {
    sky: 15_000.0,
    sun: [0.2, 0.075],
    sunset: [0.15, 0.13],
    moon: [0.875, 0.07],
    beams: 0.5,
    light: [0.0, 0.0],
    floor: 0.0,
    night_world: 0.3,
    day: [0.0, 1.0],
    backdrop: 0.0,
    off: [false; 3],
};

/// The day a stage already at night takes under Sunny and Sunset.
const NIGHT_STAGE_DAY: [f32; 2] = [0.85, 1.8];

const INDOORS: Place = Place { sky: NO_SKY, beams: 1.0, light: [-0.2, 1.2], ..OUTDOOR };

/// Each stage's places (`crate::stage::stage_key`); a stage not named takes `OUTDOOR`.
const PLACES: &[(&[&str], Place)] = &[
    (&["m011", "m011_small", "m011_largenoplat", "m011_smallnoplat"], OUTDOOR),
    (&["treehouse", "treehousesmall"], OUTDOOR),
    // (the waterfalls and the statue of the trophy room are unlit and far: its sky starts past them)
    (
        &["trophyroom_largeplatform", "trophyroom_2platforms", "trophyroom_tutorial"],
        Place { sky: 200_000.0, ..OUTDOOR },
    ),
    // (stages already at night)
    (&["m010", "scoobydoo_noroof", "treehouse_1plat_large"], Place { day: NIGHT_STAGE_DAY, ..OUTDOOR }),
    // (the faces and the disco ball over the concert are painted on its sky: they stay under the looks)
    (&["m009", "m009_small"], Place { backdrop: 0.6, ..OUTDOOR }),
    // (indoors the light comes from either side, by the seed)
    (&["scoobydoo"], Place { beams: 0.6, ..INDOORS }),
    (&["batcave", "m008", "trainingroomsmall", "trainingroomlarge"], INDOORS),
];

fn place(stage_key: &str) -> Place {
    PLACES.iter().find(|(keys, _)| keys.contains(&stage_key)).map_or(OUTDOOR, |(_, p)| *p)
}

/// The look's form of `kind` (Sunny, Sunset or Night): one shader indoors and outdoors (the rows say which).
pub(super) fn form(kind: WeatherKind, indoor: bool) -> Option<Form> {
    let _ = indoor;
    let entry = match kind {
        WeatherKind::Sunny => "Sunny",
        WeatherKind::Sunset => "Sunset",
        WeatherKind::Night => "Night",
        _ => return None,
    };
    Some(Form::new(&[entry], SHADER_NAME, SHADER))
}

/// Whether the stage `stage_key` does not take the look (the stage select screen shows it disabled there): only
/// where it cannot be made to read well, indoors included.
pub(super) fn off(kind: WeatherKind, stage_key: &str) -> bool {
    let off = place(stage_key).off;
    match kind {
        WeatherKind::Sunny => off[0],
        WeatherKind::Sunset => off[1],
        WeatherKind::Night => off[2],
        _ => false,
    }
}

/// Its Params rows of `at` on the stage `stage_key` (`row` its weather row).
pub(super) fn rows(at: &WeatherAt, stage_key: &str, row: &StageWeather) -> [[f32; 4]; 8] {
    let p = place(stage_key);
    let seed = super::seed_unit(at.seed);
    let time = TIME_START + seed * TIME_SPREAD;
    let (indoor, sky) = if row.indoor { (1.0, NO_SKY) } else { (0.0, p.sky) };
    // (indoors the light comes from a place across the top and a height above it picked by the seed, so its beams'
    // side and slant differ every match)
    let light = p.light[0] + (p.light[1] - p.light[0]) * (seed * 7.31).fract();
    let high = LIGHT_HIGH[0] + (LIGHT_HIGH[1] - LIGHT_HIGH[0]) * (seed * 13.7 + 0.29).fract();
    let mut rows = [[0.0f32; 4]; 8];
    match at.kind {
        WeatherKind::Sunny => {
            rows[0] = [p.sun[0], p.sun[1], SUNNY_SUN[0], SUNNY_SUN[1]];
            rows[1] = [time, SUNNY_AIR[0], SUNNY_AIR[1], SUNNY_AIR[2]];
            rows[2] = SUNNY_GRADE;
            rows[3] = [sky, p.beams, indoor, light];
            rows[4] = [p.day[0], p.day[1], high, p.backdrop];
        }
        WeatherKind::Sunset => {
            rows[0] = [p.sunset[0], p.sunset[1], SUNSET_SUN[0], SUNSET_SUN[1]];
            rows[1] = [time, SUNSET_AIR[0], SUNSET_AIR[1], SUNSET_AIR[2]];
            rows[2] = SUNSET_GRADE;
            rows[3] = [sky, p.beams, indoor, light];
            rows[4] = [p.day[0], p.day[1], high, p.backdrop];
        }
        _ => {
            rows[0] = [p.moon[0], p.moon[1], NIGHT_MOON[0], NIGHT_MOON[1]];
            rows[1] = [time, NIGHT_AIR[0], NIGHT_AIR[1], NIGHT_AIR[2]];
            rows[2] = [p.night_world, NIGHT_GRADE[0], NIGHT_GRADE[1], NIGHT_GRADE[2]];
            let far = if row.indoor { NIGHT_FAR[1] } else { NIGHT_FAR[0] };
            rows[3] = [sky, far, indoor, p.floor];
            rows[4] = [0.0, 0.0, 0.0, p.backdrop];
        }
    }
    rows[7] = [at.fade, seed, 0.0, 0.0];
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(kind: WeatherKind, seed: u32) -> WeatherAt {
        WeatherAt { kind, time: 3.0, seed, fade: 1.0 }
    }

    #[test]
    fn every_stage_takes_the_three_looks() {
        for kind in [WeatherKind::Sunny, WeatherKind::Sunset, WeatherKind::Night] {
            for key in ["m011", "batcave", "scoobydoo", "m008", "trainingroomsmall", "classic3platform_large"] {
                assert!(!off(kind, key), "{key} {kind:?}");
            }
        }
    }

    #[test]
    fn the_indoor_light_moves_with_the_seed() {
        let row = super::super::stage("trainingroomlarge");
        let lights: Vec<[f32; 2]> = (0..64u32)
            .map(|s| {
                let r = rows(&at(WeatherKind::Sunny, s.wrapping_mul(2_654_435_761)), "trainingroomlarge", &row);
                [r[3][3], r[4][2]]
            })
            .collect();
        assert!(lights.iter().any(|l| l[0] < 0.3) && lights.iter().any(|l| l[0] > 0.7), "both sides");
        assert!(lights.iter().any(|l| l[1] > -0.4) && lights.iter().any(|l| l[1] < -0.8), "steep and slanting");
    }

    #[test]
    fn the_rows_hold_the_fade_and_the_seed() {
        let row = super::super::stage("m011");
        let r = rows(&WeatherAt { fade: 0.25, ..at(WeatherKind::Night, 7 << 8) }, "m011", &row);
        assert_eq!(r[7][0], 0.25);
        assert!(r[7][1] > 0.0);
        assert_eq!(r[3][2], 0.0, "outdoors");
    }
}
