//! (the port's own) A weather pick (`mvs_protocol::weather::Weather`: a time of day and a sky) against what the
//! renderer draws (`mvs_render::weather`): which part is which look, the parts a stage takes, and the time and sky a
//! match's pick comes to on its stage and seed, the same on every game of the match.

use mvs_protocol::weather::{SkyPick, TimePick, Weather};
use mvs_render::weather::{Precip, StageWeather, TimeOfDay};

/// A package has its own preference key but draws on its base stage.
fn stage(key: &str) -> StageWeather {
    let base = mvs_stage::package::find(key).map_or(key, |p| p.layout.base.as_str());
    mvs_render::weather::stage(base)
}

/// A time pick's icon on the stage select screen: a picture of the port's own (`mvs_render::port_icons`).
pub fn time_icon(pick: TimePick) -> &'static str {
    use mvs_render::port_icons as i;
    match pick {
        TimePick::Default => i::WEATHER_DEFAULT,
        TimePick::Day => i::WEATHER_SUNNY,
        TimePick::Sunset => i::WEATHER_SUNSET,
        TimePick::Night => i::WEATHER_NIGHT,
        TimePick::Random => i::WEATHER_RANDOM,
        TimePick::Rave => i::WEATHER_RAVE,
    }
}

/// A sky pick's icon on the stage select screen.
pub fn sky_icon(pick: SkyPick) -> &'static str {
    use mvs_render::port_icons as i;
    match pick {
        SkyPick::Default => i::WEATHER_DEFAULT,
        SkyPick::Clear => i::WEATHER_CLEAR,
        SkyPick::Rain => i::WEATHER_RAIN,
        SkyPick::Thunder => i::WEATHER_THUNDER,
        SkyPick::Snow => i::WEATHER_SNOW,
        SkyPick::Random => i::WEATHER_RANDOM,
    }
}

/// The port's own soft edge: white, its alpha 0 at the top to 1 at the bottom (stretched and tinted for the stage
/// select screen's shades).
pub const RAMP: &str = "port_ramp_v";

/// The time a pick names; None for Default and Random.
pub fn time_of(pick: TimePick) -> Option<TimeOfDay> {
    match pick {
        TimePick::Default | TimePick::Random => None,
        TimePick::Day => Some(TimeOfDay::Day),
        TimePick::Sunset => Some(TimeOfDay::Sunset),
        TimePick::Night => Some(TimeOfDay::Night),
        TimePick::Rave => Some(TimeOfDay::Rave),
    }
}

/// What falls from a sky a pick names; None for Default, Clear and Random.
pub fn precip_of(pick: SkyPick) -> Option<Precip> {
    match pick {
        SkyPick::Default | SkyPick::Clear | SkyPick::Random => None,
        SkyPick::Rain => Some(Precip::Rain),
        SkyPick::Thunder => Some(Precip::Thunder),
        SkyPick::Snow => Some(Precip::Snow),
    }
}

/// Whether the stage `stage_key` takes the time `pick` (Default always; Random while it takes a time at all).
pub fn takes_time(stage_key: &str, pick: TimePick) -> bool {
    let row = stage(stage_key);
    match pick {
        TimePick::Default => true,
        TimePick::Random => TimeOfDay::ALL.iter().any(|&t| row.takes_time(t)),
        _ => time_of(pick).is_some_and(|t| row.takes_time(t)),
    }
}

/// Whether the stage `stage_key` takes the sky `pick` (Default and Clear always; Random while something can fall
/// on it at all).
pub fn takes_sky(stage_key: &str, pick: SkyPick) -> bool {
    let row = stage(stage_key);
    match pick {
        SkyPick::Default | SkyPick::Clear => true,
        SkyPick::Random => Precip::ALL.iter().any(|&p| row.takes_precip(p)),
        _ => precip_of(pick).is_some_and(|p| row.takes_precip(p)),
    }
}

/// The pick kept for the stage `stage_key`, each part Default where the stage does not take it.
pub fn kept(settings: &mvs_settings::WeatherSettings, stage_key: &str) -> Weather {
    let w = settings.of(stage_key);
    Weather::new(
        if takes_time(stage_key, w.time) { w.time } else { TimePick::Default },
        if takes_sky(stage_key, w.sky) { w.sky } else { SkyPick::Default },
    )
}

/// Whether the stage `stage_key` takes the pick: both its parts.
pub fn takes(stage_key: &str, pick: Weather) -> bool {
    takes_time(stage_key, pick.time) && takes_sky(stage_key, pick.sky)
}

/// The weather's seed of a match's seed: its Random draws and its lightning come from it, never from the World's
/// random stream.
pub fn weather_seed(match_seed: i32) -> u32 {
    mix(match_seed.cast_unsigned() ^ 0x5745_4154)
}

/// What `pick` comes to on `stage_key` in a match of `seed` (`weather_seed`): its time of day and what falls, each
/// part on its own. A part's own look where the stage takes it; for Random one the stage takes, drawn from the seed
/// (a time among the stage as built, Day, Sunset and Night; a sky among Clear, Rain, Thunder and Snow); None for
/// Default (the stage as built: a custom map's own comes in through `with_map_default` first), for Clear and for a
/// look the stage does not take. Thunder under Rave comes to Rain.
pub fn resolve(pick: Weather, stage_key: &str, seed: u32) -> (Option<TimeOfDay>, Option<Precip>) {
    let row = stage(stage_key);
    let time = match pick.time {
        TimePick::Random => {
            let on: Vec<Option<TimeOfDay>> =
                [None].into_iter().chain(TimeOfDay::ALL.into_iter().filter(|&t| row.takes_time(t)).map(Some)).collect();
            on[mix(seed ^ 0x9e37_79b9) as usize % on.len()]
        }
        p => time_of(p).filter(|&t| row.takes_time(t)),
    };
    let precip = match pick.sky {
        SkyPick::Random => {
            let on: Vec<Option<Precip>> =
                [None].into_iter().chain(Precip::ALL.into_iter().filter(|&p| row.takes_precip(p)).map(Some)).collect();
            on[mix(seed ^ 0x7f4a_7c15) as usize % on.len()]
        }
        p => precip_of(p).filter(|&p| row.takes_precip(p)),
    };
    // (no thunder under the rave: its flashes would pass the strobe's cap; the rain stays, so the draw, the loads and
    // the sounds agree)
    let precip = match (time, precip) {
        (Some(TimeOfDay::Rave), Some(Precip::Thunder)) => Some(Precip::Rain),
        _ => precip,
    };
    (time, precip)
}

/// A map's own time and sky as a pick (a shipped layout's `time` and `sky`, each a part's id): Default for a part it
/// has none of, or one that does not read.
pub fn map_own(time: Option<&str>, sky: Option<&str>) -> Weather {
    Weather::new(time.and_then(TimePick::of_id).unwrap_or_default(), sky.and_then(SkyPick::of_id).unwrap_or_default())
}

/// Reject bad authored defaults before the stage reaches the picker. Saved settings
/// from an older game can still fall back to the stage's own look.
pub fn check_layout(layout: &mvs_stage::Layout) -> Result<(), String> {
    let base = &layout.base;
    if let Some(id) = &layout.time
        && TimePick::of_id(id).is_none_or(|t| !takes_time(base, t))
    {
        return Err(format!("layout.time: {base} cannot use {id:?}"));
    }
    if let Some(id) = &layout.sky
        && SkyPick::of_id(id).is_none_or(|s| !takes_sky(base, s))
    {
        return Err(format!("layout.sky: {base} cannot use {id:?}"));
    }
    Ok(())
}

/// The pick a match on a map draws: each part the map's own (`map_own`) where the player's is Default, else the
/// player's.
pub fn with_map_default(pick: Weather, own: Weather) -> Weather {
    Weather::new(
        if pick.time == TimePick::Default { own.time } else { pick.time },
        if pick.sky == SkyPick::Default { own.sky } else { pick.sky },
    )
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

    fn w(t: TimePick, s: SkyPick) -> Weather {
        Weather::new(t, s)
    }

    #[test]
    fn a_pick_comes_to_its_time_and_sky() {
        assert_eq!(resolve(Weather::DEFAULT, "m011", 1), (None, None));
        assert_eq!(resolve(w(TimePick::Default, SkyPick::Snow), "m011", 1), (None, Some(Precip::Snow)));
        assert_eq!(resolve(w(TimePick::Night, SkyPick::Rain), "m011", 1), (Some(TimeOfDay::Night), Some(Precip::Rain)));
        assert_eq!(resolve(w(TimePick::Day, SkyPick::Clear), "m011", 1), (Some(TimeOfDay::Day), None));
        // (Rave takes every sky but thunder, which comes to rain; Random never draws Rave)
        let rave = |s| resolve(w(TimePick::Rave, s), "m011", 1);
        assert_eq!(rave(SkyPick::Thunder), (Some(TimeOfDay::Rave), Some(Precip::Rain)));
        assert_eq!(rave(SkyPick::Snow), (Some(TimeOfDay::Rave), Some(Precip::Snow)));
        let wild = w(TimePick::Rave, SkyPick::Random);
        assert!((0..512).all(|s| resolve(wild, "m011", weather_seed(s)).1 != Some(Precip::Thunder)));
        let any = w(TimePick::Random, SkyPick::Default);
        assert!((0..512).all(|s| resolve(any, "m011", weather_seed(s)).0 != Some(TimeOfDay::Rave)));
        assert!(TimePick::ALL.iter().all(|&t| SkyPick::ALL.iter().all(|&s| takes("m011", w(t, s)))));
        // Random: each part one the stage takes, the same for the same seed, the parts drawn apart (every pair
        // seen across the seeds)
        let random = w(TimePick::Random, SkyPick::Random);
        let seen: Vec<_> = (0..512).map(|s| resolve(random, "m011", weather_seed(s))).collect();
        assert_eq!(seen[5], resolve(random, "m011", weather_seed(5)));
        for t in [None].into_iter().chain(TimeOfDay::ALL.map(Some)) {
            for p in [None].into_iter().chain(Precip::ALL.map(Some)) {
                assert!(seen.contains(&(t, p)), "{t:?} {p:?} never drawn");
            }
        }
        // (one part random, the other kept)
        let night: Vec<_> = (0..64).map(|s| resolve(w(TimePick::Night, SkyPick::Random), "m011", s)).collect();
        assert!(night.iter().all(|&(t, _)| t == Some(TimeOfDay::Night)));
        assert!(night.iter().any(|&(_, p)| p.is_some()) && night.iter().any(|&(_, p)| p.is_none()));
    }

    #[test]
    fn a_part_the_stage_does_not_take_comes_to_none() {
        // (the throne room takes Thunder and not Rain; the training rooms nothing falling)
        let rain = w(TimePick::Default, SkyPick::Rain);
        assert!(!takes("m008", rain) && takes_sky("m008", SkyPick::Thunder));
        assert!(!takes("m008", w(TimePick::Night, SkyPick::Rain)), "a pair is taken where both parts are");
        assert_eq!(resolve(rain, "m008", 1).1, None);
        let random = w(TimePick::Default, SkyPick::Random);
        assert!((0..256).all(|s| resolve(random, "m008", s).1 != Some(Precip::Rain)));
        assert!(!takes_sky("trainingroomsmall", SkyPick::Random) && takes_sky("trainingroomsmall", SkyPick::Clear));
    }

    #[test]
    fn a_map_s_own_weather_stands_in_for_default() {
        let own = map_own(Some("day"), None);
        assert_eq!(own, w(TimePick::Day, SkyPick::Default));
        assert_eq!(with_map_default(Weather::DEFAULT, own), own);
        assert_eq!(with_map_default(w(TimePick::Night, SkyPick::Default), own), w(TimePick::Night, SkyPick::Default));
        assert_eq!(with_map_default(w(TimePick::Default, SkyPick::Rain), own), w(TimePick::Day, SkyPick::Rain));
        assert_eq!(with_map_default(w(TimePick::Random, SkyPick::Default), own), w(TimePick::Random, SkyPick::Default));
        let snowy = map_own(None, Some("snow"));
        assert_eq!(with_map_default(w(TimePick::Night, SkyPick::Default), snowy), w(TimePick::Night, SkyPick::Snow));
        assert_eq!(with_map_default(w(TimePick::Night, SkyPick::Clear), snowy), w(TimePick::Night, SkyPick::Clear));
        assert_eq!(with_map_default(Weather::DEFAULT, Weather::DEFAULT), Weather::DEFAULT);
        // (every shipped map's own time and sky read, each a look its base stage takes)
        for l in mvs_stage::shipped() {
            check_layout(&l).unwrap();
            let own = map_own(l.time.as_deref(), l.sky.as_deref());
            assert_eq!(time_of(own.time).is_some(), l.time.is_some(), "{}: its time {:?}", l.key, l.time);
            assert_eq!(precip_of(own.sky).is_some(), l.sky.is_some(), "{}: its sky {:?}", l.key, l.sky);
            assert!(takes(&l.base, own), "{}: its own weather", l.key);
        }
        let mut layout = mvs_stage::package::included().layout.clone();
        layout.time = Some("unknown".into());
        assert!(check_layout(&layout).is_err());
        layout.time = None;
        layout.base = "trainingroomsmall".into();
        layout.sky = Some("rain".into());
        assert!(check_layout(&layout).is_err());
        layout.sky = Some("clear".into());
        check_layout(&layout).unwrap();
    }
}
