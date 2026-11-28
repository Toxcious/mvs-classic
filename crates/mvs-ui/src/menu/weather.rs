//! (the port's own) A weather pick (`mvs_protocol::weather::Weather`) against what the renderer draws
//! (`mvs_render::weather`): which pick is which look, the picks a stage takes, and the look a match's pick comes to
//! on its stage and seed, the same on every game of the match.

use mvs_protocol::weather::Weather;
use mvs_render::weather::{WeatherKind, stage};

/// The pick's icon on the stage select screen: a picture of the port's own (`mvs_render::port_icons`).
pub fn icon(pick: Weather) -> String {
    format!("port_icon_weather_{}", pick.id())
}

/// The port's own soft edge: white, its alpha 0 at the top to 1 at the bottom (stretched and tinted for the stage
/// select screen's shades).
pub const RAMP: &str = "port_ramp_v";

/// The look a pick names; None for Default and Random.
pub fn kind_of(pick: Weather) -> Option<WeatherKind> {
    match pick {
        Weather::Default | Weather::Random => None,
        Weather::Sunny => Some(WeatherKind::Sunny),
        Weather::Sunset => Some(WeatherKind::Sunset),
        Weather::Night => Some(WeatherKind::Night),
        Weather::Rain => Some(WeatherKind::Rain),
        Weather::Thunder => Some(WeatherKind::Thunder),
        Weather::Snow => Some(WeatherKind::Snow),
    }
}

/// Whether the stage `stage_key` takes `pick` (Default always; Random while it takes a weather at all).
pub fn takes(stage_key: &str, pick: Weather) -> bool {
    let row = stage(stage_key);
    match pick {
        Weather::Default => true,
        Weather::Random => WeatherKind::ALL.iter().any(|&k| row.takes(k)),
        _ => kind_of(pick).is_some_and(|k| row.takes(k)),
    }
}

/// The weather's seed of a match's seed: its Random pick and its lightning come from it, never from the World's
/// random stream.
pub fn weather_seed(match_seed: i32) -> u32 {
    mix(match_seed.cast_unsigned() ^ 0x5745_4154)
}

/// The look `pick` comes to on `stage_key` in a match of `seed` (`weather_seed`): the pick's own where the stage
/// takes it, one of the stage's weathers for Random; None for Default and for a pick the stage does not take.
pub fn resolve(pick: Weather, stage_key: &str, seed: u32) -> Option<WeatherKind> {
    let row = stage(stage_key);
    match pick {
        Weather::Random => {
            let on: Vec<WeatherKind> = WeatherKind::ALL.into_iter().filter(|&k| row.takes(k)).collect();
            (!on.is_empty()).then(|| on[mix(seed ^ 0x9e37_79b9) as usize % on.len()])
        }
        _ => kind_of(pick).filter(|&k| row.takes(k)),
    }
}

/// The pick a match on a map draws: the map's own weather (a shipped layout's `weather`, a pick's id) where the
/// player's pick is Default, else the player's.
pub fn with_map_default(pick: Weather, map_weather: Option<&str>) -> Weather {
    match map_weather.and_then(|id| Weather::ALL.into_iter().find(|w| w.id() == id)) {
        Some(own) if pick.is_default() => own,
        _ => pick,
    }
}

/// A 32-bit mix (the lowbias32 finalizer).
fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_comes_to_its_look() {
        assert_eq!(resolve(Weather::Default, "m011", 1), None);
        assert_eq!(resolve(Weather::Snow, "m011", 1), Some(WeatherKind::Snow));
        assert!(Weather::ALL.iter().all(|&w| takes("m011", w)));
        // Random: a look the stage takes, the same for the same seed, and not one look for every seed.
        let seen: Vec<_> = (0..64).map(|s| resolve(Weather::Random, "m011", weather_seed(s))).collect();
        assert!(seen.iter().all(Option::is_some));
        assert_eq!(seen[5], resolve(Weather::Random, "m011", weather_seed(5)));
        assert!(WeatherKind::ALL.iter().all(|k| seen.contains(&Some(*k))), "{seen:?}");
    }

    #[test]
    fn a_map_s_own_weather_stands_in_for_default() {
        assert_eq!(with_map_default(Weather::Default, Some("sunny")), Weather::Sunny);
        assert_eq!(with_map_default(Weather::Rain, Some("sunny")), Weather::Rain);
        assert_eq!(with_map_default(Weather::Random, Some("sunny")), Weather::Random);
        assert_eq!(with_map_default(Weather::Default, None), Weather::Default);
        // (every shipped map's own weather is a look its base stage takes)
        for l in mvs_stage::shipped() {
            let Some(id) = l.weather.as_deref() else { continue };
            let own = with_map_default(Weather::Default, Some(id));
            assert!(kind_of(own).is_some() && takes(&l.base, own), "{}: its weather {id}", l.key);
        }
    }
}
