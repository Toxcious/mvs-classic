//! (the port's own) A match's weather: the pick a match takes, the look it comes to on the match's stage and seed, and
//! the look's clock and fade each frame. A picture only: the sim, the set-up, the prepared parts' key and the trace
//! and tape headers never see it.

use mvs_protocol::weather::Weather;
use mvs_render::Renderer;
use mvs_render::weather::{WeatherAt, WeatherKind};
use mvs_settings::WeatherSettings;

use crate::app::MatchKind;
use crate::run::STEP;

/// How long the weather fades in at a match's start, s of the look's clock.
pub const FADE_IN: f64 = 1.5;

/// The pick a match of `kind` on the stage `stage_key` (`mvs_render::stage::stage_key`) takes: the stage select
/// screen's for that stage where the player picked the stage (the Lab, Local Play, a custom game played offline,
/// Waves); Default for the rest (Arcade, the tutorials, the queues, replays, the default match). An online lobby's
/// match takes its start message's pick.
pub fn pick_of(kind: &MatchKind, settings: &WeatherSettings, stage_key: &str) -> Weather {
    match kind {
        MatchKind::Lab { .. } | MatchKind::LocalPlay | MatchKind::Custom { .. } | MatchKind::Waves { .. } => {
            settings.of(stage_key)
        }
        MatchKind::Default
        | MatchKind::Replay { .. }
        | MatchKind::Arcade
        | MatchKind::Online { .. }
        | MatchKind::Tutorial
        | MatchKind::Playback { .. } => Weather::Default,
    }
}

/// The look's clock, s: the ticks presented (the last tick's state at `alpha` 1, the one before it at 0), so every
/// game of a match and its replay show the same moment: the lightning flashes together. It follows the World's
/// ticks: it runs on through hitstop (the World ticks on), stands while a local match is paused (as the effects
/// do), and is never the effects player's game time.
pub fn clock(tick: i32, alpha: f32) -> f64 {
    ((f64::from(tick) + f64::from(alpha) - 1.0) * STEP).max(0.0)
}

/// The fade at the clock's `time`: 0 to 1 over the match's first `FADE_IN` seconds.
pub fn fade(time: f64) -> f32 {
    (time / FADE_IN).clamp(0.0, 1.0) as f32
}

/// The look a match draws, and whether it is loaded on the renderer.
#[derive(Debug)]
pub struct MatchWeather {
    pub kind: WeatherKind,
    /// `mvs_ui::menu::weather::weather_seed` of the World's seed.
    pub seed: u32,
    /// The stage key the look is placed for.
    pub stage: String,
    loaded: bool,
    /// Its load failed: not tried again this match.
    failed: bool,
}

impl MatchWeather {
    /// The look `pick` comes to on `stage_key` in a match of the World seed `seed`; None where it comes to none.
    /// Logged once.
    pub fn resolve(pick: Weather, stage_key: &str, seed: i32) -> Option<MatchWeather> {
        let seed = mvs_ui::menu::weather::weather_seed(seed);
        let kind = mvs_ui::menu::weather::resolve(pick, stage_key, seed);
        match kind {
            Some(k) => eprintln!("mvs: weather {} on {stage_key}: {}", pick.id(), k.name()),
            None if !pick.is_default() => {
                eprintln!("mvs: weather {} on {stage_key}: none (the stage takes no such look)", pick.id())
            }
            None => {}
        }
        kind.map(|kind| MatchWeather { kind, seed, stage: stage_key.to_owned(), loaded: false, failed: false })
    }

    /// The look loaded on `r` (once; a failed load is logged and not tried again). False while it is not loaded.
    pub fn load(&mut self, r: &mut Renderer) -> bool {
        if !self.loaded && !self.failed {
            match r.load_weather(self.kind, &self.stage) {
                Ok(()) => self.loaded = true,
                Err(e) => {
                    eprintln!("mvs: the weather {}: {e}", self.kind.name());
                    self.failed = true;
                }
            }
        }
        self.loaded
    }

    /// The weather drawn at the World's `tick` and the step's `alpha`.
    pub fn at(&self, tick: i32, alpha: f32) -> WeatherAt {
        let time = clock(tick, alpha);
        WeatherAt { kind: self.kind, time: time as f32, seed: self.seed, fade: fade(time) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_picked_stage_takes_its_pick() {
        let mut s = WeatherSettings::default();
        s.set("m011", Weather::Rain);
        let picked = [
            MatchKind::Lab { carry: None },
            MatchKind::LocalPlay,
            MatchKind::Waves { variant: mvs_sim::setup::WavesVariant::Endless },
        ];
        for k in &picked {
            assert_eq!(pick_of(k, &s, "m011"), Weather::Rain, "{k:?}");
            assert_eq!(pick_of(k, &s, "m009"), Weather::Default, "{k:?}");
        }
        let unpicked = [
            MatchKind::Default,
            MatchKind::Replay { name: "x".into() },
            MatchKind::Arcade,
            MatchKind::Online { net: None },
            MatchKind::Tutorial,
        ];
        for k in &unpicked {
            assert_eq!(pick_of(k, &s, "m011"), Weather::Default, "{k:?}");
        }
    }

    #[test]
    fn the_clock_follows_the_ticks() {
        assert_eq!(clock(0, 0.0), 0.0);
        assert_eq!(clock(1, 0.0), 0.0);
        assert_eq!(clock(61, 1.0), 61.0 * STEP);
        assert_eq!(clock(60, 0.5), clock(60, 0.5));
        assert!((clock(60, 0.5) - 59.5 * STEP).abs() < 1e-12);
        // (the fade: none at the start, half way at 0.75 s, whole from 1.5 s)
        assert_eq!(fade(0.0), 0.0);
        assert!((fade(0.75) - 0.5).abs() < 1e-6);
        assert_eq!(fade(clock(91, 1.0)), 1.0);
        assert_eq!(fade(100.0), 1.0);
        let w = MatchWeather { kind: WeatherKind::Rain, seed: 7, stage: "m011".into(), loaded: false, failed: false };
        assert_eq!(w.at(120, 0.25), w.at(120, 0.25));
        assert_eq!(w.at(120, 0.25).seed, 7);
    }

    #[test]
    fn a_pick_resolves_on_the_stage_and_seed() {
        assert!(MatchWeather::resolve(Weather::Default, "m011", 3).is_none());
        let a = MatchWeather::resolve(Weather::Random, "m011", 3).map(|w| w.kind);
        assert_eq!(a, MatchWeather::resolve(Weather::Random, "m011", 3).map(|w| w.kind));
        assert_eq!(MatchWeather::resolve(Weather::Snow, "m011", 3).map(|w| w.kind), Some(WeatherKind::Snow));
    }
}
