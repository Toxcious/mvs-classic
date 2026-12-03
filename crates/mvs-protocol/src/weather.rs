//! (the port's own) A match's weather: a picture over the stage, never a rule of the match. The pick is made on the
//! stage select screen, a lobby holds its leader's for each of its maps, and a match's start tells every game the
//! one of its map. It is two picks drawn together: the time of day and what the sky does (sunny snow, a rainy night).

use serde::{Deserialize, Deserializer, Serialize};

/// The time of day picked, on the wire its name in lower case. A name this build does not know reads as Default
/// (a bad id never fails the message that holds it); a value that is no string still fails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimePick {
    /// The map's own: the stage as the build draws it, or a custom map's own time.
    #[default]
    Default,
    Day,
    Sunset,
    Night,
    /// One of the times the stage takes (its own among them), drawn from the match's seed (the same on every game).
    Random,
    /// (a secret one, shown once found) The house goes down and a club's lights play over the stage; never
    /// drawn by Random.
    Rave,
}

/// Whether the Rave pick is offered (the sun's reveal, a kept pick): parked until its look is finished. Off, a kept
/// Rave reads as the stage's own time.
pub const RAVE_OPEN: bool = false;

impl<'de> Deserialize<'de> for TimePick {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(TimePick::of_id(&String::deserialize(d)?).unwrap_or_default())
    }
}

impl TimePick {
    /// The picks in the stage select screen's order.
    pub const ALL: [TimePick; 6] =
        [TimePick::Default, TimePick::Day, TimePick::Sunset, TimePick::Night, TimePick::Random, TimePick::Rave];

    /// Its name on the wire and in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            TimePick::Default => "default",
            TimePick::Day => "day",
            TimePick::Sunset => "sunset",
            TimePick::Night => "night",
            TimePick::Random => "random",
            TimePick::Rave => "rave",
        }
    }

    pub fn of_id(id: &str) -> Option<TimePick> {
        TimePick::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// What the sky does, picked; on the wire its name in lower case. A name this build does not know reads as Default
/// (as `TimePick`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkyPick {
    /// The map's own: clear on every beta stage, or a custom map's own sky.
    #[default]
    Default,
    /// Nothing falls.
    Clear,
    Rain,
    Thunder,
    Snow,
    /// Clear or one of the skies the stage takes, drawn from the match's seed (the same on every game).
    Random,
}

impl<'de> Deserialize<'de> for SkyPick {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(SkyPick::of_id(&String::deserialize(d)?).unwrap_or_default())
    }
}

impl SkyPick {
    /// The picks in the stage select screen's order.
    pub const ALL: [SkyPick; 6] =
        [SkyPick::Default, SkyPick::Clear, SkyPick::Rain, SkyPick::Thunder, SkyPick::Snow, SkyPick::Random];

    /// Its name on the wire and in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            SkyPick::Default => "default",
            SkyPick::Clear => "clear",
            SkyPick::Rain => "rain",
            SkyPick::Thunder => "thunder",
            SkyPick::Snow => "snow",
            SkyPick::Random => "random",
        }
    }

    pub fn of_id(id: &str) -> Option<SkyPick> {
        SkyPick::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// A weather pick: its time of day and its sky, on the wire an object of the two ids (`{"time":"night",
/// "sky":"rain"}`; a part left out, or a name this build does not know, is Default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Weather {
    #[serde(default)]
    pub time: TimePick,
    #[serde(default)]
    pub sky: SkyPick,
}

impl Weather {
    /// The map's own time and sky.
    pub const DEFAULT: Weather = Weather { time: TimePick::Default, sky: SkyPick::Default };

    pub const fn new(time: TimePick, sky: SkyPick) -> Weather {
        Weather { time, sky }
    }

    pub fn is_default(&self) -> bool {
        *self == Weather::DEFAULT
    }

    /// The pick's name: `<time>+<sky>` (`night+rain`).
    pub fn name(self) -> String {
        format!("{}+{}", self.time.id(), self.sky.id())
    }

    /// The pick of a name: `<time>+<sky>` (`night+rain`), one part's id alone (`night`, `rain`, `clear`; the other
    /// part Default), or an id of the port's earlier single pick (`of_old_id`: `sunny`). The dev flags'.
    pub fn of_name(name: &str) -> Option<Weather> {
        if let Some((t, s)) = name.split_once('+') {
            return Some(Weather::new(TimePick::of_id(t)?, SkyPick::of_id(s)?));
        }
        Weather::of_old_id(name)
            .or_else(|| TimePick::of_id(name).map(|t| Weather::new(t, SkyPick::Default)))
            .or_else(|| SkyPick::of_id(name).map(|s| Weather::new(TimePick::Default, s)))
    }

    /// The pick of an id of the port's earlier single weather pick (a kept setting, an older replay): a time's
    /// look is that time under the map's own sky, a sky's look that sky at the map's own time, Random both random.
    pub fn of_old_id(id: &str) -> Option<Weather> {
        let (time, sky) = match id {
            "default" => (TimePick::Default, SkyPick::Default),
            "sunny" => (TimePick::Day, SkyPick::Default),
            "sunset" => (TimePick::Sunset, SkyPick::Default),
            "night" => (TimePick::Night, SkyPick::Default),
            "rain" => (TimePick::Default, SkyPick::Rain),
            "thunder" => (TimePick::Default, SkyPick::Thunder),
            "snow" => (TimePick::Default, SkyPick::Snow),
            "random" => (TimePick::Random, SkyPick::Random),
            _ => return None,
        };
        Some(Weather { time, sky })
    }
}

/// A pick read from either form (`deserialize_with`): the object of the two ids, or an id of the earlier single
/// pick (`Weather::of_old_id`), for what was written before the split (the settings file, a replay's header). The
/// wire reads the object alone.
pub fn old_or_new<'de, D: Deserializer<'de>>(d: D) -> Result<Weather, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        Old(String),
        New(Weather),
    }
    match Either::deserialize(d)? {
        Either::New(w) => Ok(w),
        Either::Old(id) => {
            Weather::of_old_id(&id).ok_or_else(|| serde::de::Error::custom(format!("{id} is no weather pick")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_travels_as_its_two_ids() {
        for time in TimePick::ALL {
            for sky in SkyPick::ALL {
                let w = Weather::new(time, sky);
                let json = serde_json::to_string(&w).unwrap();
                assert_eq!(json, format!(r#"{{"time":"{}","sky":"{}"}}"#, time.id(), sky.id()));
                assert_eq!(serde_json::from_str::<Weather>(&json).unwrap(), w);
                assert_eq!(Weather::of_name(&w.name()), Some(w));
            }
        }
        assert_eq!(serde_json::from_str::<Weather>(r#"{"sky":"snow"}"#).unwrap(), Weather::of_name("snow").unwrap());
        // (an id this build does not know reads as the map's own, per part)
        assert_eq!(serde_json::from_str::<Weather>(r#"{"time":"fog"}"#).unwrap(), Weather::DEFAULT);
        assert_eq!(
            serde_json::from_str::<Weather>(r#"{"time":"night","sky":"fog"}"#).unwrap(),
            Weather::new(TimePick::Night, SkyPick::Default)
        );
        assert!(serde_json::from_str::<Weather>(r#"{"time":3}"#).is_err());
        // (the wire takes the object alone: an id of the earlier single pick does not read)
        assert!(serde_json::from_str::<Weather>("\"rain\"").is_err());
    }

    #[test]
    fn an_earlier_pick_reads_as_its_pair() {
        let read = |s: &str| old_or_new(&mut serde_json::Deserializer::from_str(s)).ok();
        assert_eq!(read("\"sunny\""), Some(Weather::new(TimePick::Day, SkyPick::Default)));
        assert_eq!(read("\"night\""), Some(Weather::new(TimePick::Night, SkyPick::Default)));
        assert_eq!(read("\"rain\""), Some(Weather::new(TimePick::Default, SkyPick::Rain)));
        assert_eq!(read("\"random\""), Some(Weather::new(TimePick::Random, SkyPick::Random)));
        assert_eq!(read("\"default\""), Some(Weather::DEFAULT));
        assert_eq!(read(r#"{"time":"sunset","sky":"snow"}"#), Some(Weather::new(TimePick::Sunset, SkyPick::Snow)));
        assert_eq!(read("\"fog\""), None);
    }

    #[test]
    fn a_name_reads_as_a_pick() {
        assert_eq!(Weather::of_name("night+rain"), Some(Weather::new(TimePick::Night, SkyPick::Rain)));
        assert_eq!(Weather::of_name("day"), Some(Weather::new(TimePick::Day, SkyPick::Default)));
        assert_eq!(Weather::of_name("clear"), Some(Weather::new(TimePick::Default, SkyPick::Clear)));
        assert_eq!(Weather::of_name("sunny"), Some(Weather::new(TimePick::Day, SkyPick::Default)));
        assert_eq!(Weather::of_name("random+clear"), Some(Weather::new(TimePick::Random, SkyPick::Clear)));
        assert_eq!(Weather::of_name("night+fog"), None);
    }
}
