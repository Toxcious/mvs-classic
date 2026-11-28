//! (the port's own) A match's weather: a picture over the stage, never a rule of the match. The pick is made on the
//! stage select screen, a lobby holds its leader's for each of its maps, and a match's start tells every game the
//! one of its map.

use serde::{Deserialize, Serialize};

/// A weather pick, on the wire its name in lower case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weather {
    /// The stage as the build draws it.
    #[default]
    Default,
    Sunny,
    Sunset,
    Night,
    Rain,
    Thunder,
    Snow,
    /// One of the weathers the stage takes, drawn from the match's seed (the same on every game).
    Random,
}

impl Weather {
    /// The picks in the stage select screen's order.
    pub const ALL: [Weather; 8] = [
        Weather::Default,
        Weather::Sunny,
        Weather::Sunset,
        Weather::Night,
        Weather::Rain,
        Weather::Thunder,
        Weather::Snow,
        Weather::Random,
    ];

    /// Its name on the wire and in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Weather::Default => "default",
            Weather::Sunny => "sunny",
            Weather::Sunset => "sunset",
            Weather::Night => "night",
            Weather::Rain => "rain",
            Weather::Thunder => "thunder",
            Weather::Snow => "snow",
            Weather::Random => "random",
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Weather::Default
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_travels_as_its_id() {
        for w in Weather::ALL {
            let json = serde_json::to_string(&w).unwrap();
            assert_eq!(json, format!("\"{}\"", w.id()));
            assert_eq!(serde_json::from_str::<Weather>(&json).unwrap(), w);
        }
        assert!(serde_json::from_str::<Weather>("\"fog\"").is_err());
    }
}
