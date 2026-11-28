//! (the port's own) Sunny's, Sunset's and Night's looks (`look/weather_sun.hlsl`).
//!
//! Every look's rows share two places: Params[7].x is the frame's fade (`WeatherAt::fade`, 0 not drawn .. 1 whole:
//! each pass ends in a lerp from the scene's colour by it) and Params[7].y the weather's seed as a float in 0..1.

use super::{Form, StageWeather, WeatherAt, WeatherKind};

/// The look's form of `kind` (Sunny, Sunset or Night); None until it is written.
pub(super) fn form(kind: WeatherKind, indoor: bool) -> Option<Form> {
    let _ = (kind, indoor);
    None
}

/// Whether the stage `stage_key` does not take the look (the stage select screen shows it disabled there): only
/// where it cannot be made to read well, indoors included.
pub(super) fn off(kind: WeatherKind, stage_key: &str) -> bool {
    let _ = (kind, stage_key);
    false
}

/// Its Params rows of `at` on the stage `stage_key` (`row` its weather row).
pub(super) fn rows(at: &WeatherAt, stage_key: &str, row: &StageWeather) -> [[f32; 4]; 8] {
    let _ = (stage_key, row, WeatherKind::ALL);
    let mut rows = [[0.0f32; 4]; 8];
    rows[7] = [at.fade, super::seed_unit(at.seed), 0.0, 0.0];
    rows
}
