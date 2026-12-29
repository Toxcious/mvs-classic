//! (the port's own) A match's weather: the pick a match takes, the look it comes to on the match's stage and seed, and
//! the look's clock and fade each frame. A picture only: the sim, the set-up, the prepared parts' key and the trace
//! and tape headers never see it.

use mvs_protocol::weather::Weather;
use mvs_render::Renderer;
use mvs_render::weather::{Precip, RaveTier, TimeOfDay, WeatherAt, WeatherKind};
use mvs_settings::WeatherSettings;

use crate::app::MatchKind;
use crate::rave_tier::TierWatch;
use crate::run::STEP;

/// How long the weather fades in at a match's start, s of the look's clock.
pub const FADE_IN: f64 = 1.5;

/// The pick a match of `kind` on the stage `stage_key` (`mvs_render::stage::stage_key`) takes: the stage select
/// screen's for that stage where its time and weather rows show (the Lab, Local Play, a custom game played
/// offline); Default for the rest (Waves, the Gauntlet, Arcade, the tutorials, the queues, replays, the default
/// match). An online lobby's match takes its start message's pick (the host's).
pub fn pick_of(kind: &MatchKind, settings: &WeatherSettings, stage_key: &str) -> Weather {
    match kind {
        MatchKind::Lab { .. } | MatchKind::LocalPlay | MatchKind::Custom { .. } => {
            // A replacement may keep the same map ID but change its scenery. Use only the
            // preferences the picker still shows for the new base, without changing the save.
            if mvs_stage::is_custom_map(stage_key) {
                mvs_ui::menu::weather::kept(settings, stage_key)
            } else {
                settings.of(stage_key)
            }
        }
        MatchKind::Waves { .. }
        | MatchKind::Gauntlet
        | MatchKind::Default
        | MatchKind::Replay { .. }
        | MatchKind::Arcade
        | MatchKind::Online { .. }
        | MatchKind::Tutorial
        | MatchKind::Playback { .. } => Weather::DEFAULT,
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

/// The weather a match draws (its time of day, its fall, either or both), and whether its looks are loaded on the
/// renderer.
#[derive(Debug)]
pub struct MatchWeather {
    pub time: Option<TimeOfDay>,
    pub precip: Option<Precip>,
    /// `mvs_ui::menu::weather::weather_seed` of the World's seed.
    pub seed: u32,
    /// The stage key the look is placed for.
    pub stage: String,
    /// A Rave's tier: High at the match's start, lowered by the GPU's frames (`crate::rave_tier`).
    pub tier: TierWatch,
    loaded: bool,
    /// Its load failed: not tried again this match.
    failed: bool,
}

impl MatchWeather {
    /// The weather `pick` comes to on `stage_key` in a match of the World seed `seed`; None where it comes to none.
    /// Logged once. `forced`: `--rave-tier`'s.
    pub fn resolve(pick: Weather, stage_key: &str, seed: i32, forced: Option<RaveTier>) -> Option<MatchWeather> {
        let seed = mvs_ui::menu::weather::weather_seed(seed);
        let (time, precip) = mvs_ui::menu::weather::resolve(pick, stage_key, seed);
        let name = |k: Option<WeatherKind>| k.map_or("none", WeatherKind::name);
        if time.is_some() || precip.is_some() || !pick.is_default() {
            let (t, p) = (name(time.map(TimeOfDay::kind)), name(precip.map(Precip::kind)));
            eprintln!("mvs: weather {} on {stage_key}: time {t}, sky {p}", pick.name());
        }
        (time.is_some() || precip.is_some()).then(|| MatchWeather {
            time,
            precip,
            seed,
            stage: stage_key.to_owned(),
            tier: TierWatch::new(forced),
            loaded: false,
            failed: false,
        })
    }

    /// With Lab Tools the stage picker leaves the live level in place. Keep its loaded effects and
    /// adaptive quality when the player returns to the same look.
    pub(crate) fn repick(current: &mut Option<Self>, pick: Weather, stage: &str, seed: i32, forced: Option<RaveTier>) {
        let old = current.as_ref().map_or((None, None), |w| (w.time, w.precip));
        if mvs_ui::menu::weather::resolve(pick, stage, mvs_ui::menu::weather::weather_seed(seed)) != old {
            *current = Self::resolve(pick, stage, seed, forced);
        }
    }

    /// Its looks loaded on `r` (once; a failed load is logged and not tried again). False while they are not loaded.
    pub fn load(&mut self, r: &mut Renderer) -> bool {
        if !self.loaded && !self.failed {
            let mut looks = self.at(0, 0.0).kinds();
            match looks.try_for_each(|k| r.load_weather(k, &self.stage).map_err(|e| (k, e))) {
                Ok(()) => self.loaded = true,
                Err((k, e)) => {
                    eprintln!("mvs: the weather {}: {e}", k.name());
                    self.failed = true;
                }
            }
        }
        self.loaded
    }

    /// A drawn match frame's time and GPU time (ms) to a Rave's tier watch; logs the drop to Low once.
    pub fn frame_drawn(&mut self, dt: f64, gpu: Option<f64>) {
        if self.time != Some(TimeOfDay::Rave) {
            return;
        }
        if let Some(avg) = self.tier.frame(dt, gpu) {
            eprintln!(
                "mvs: rave tier low: the GPU averaged {avg:.1} ms over {} s (limit {} ms)",
                crate::rave_tier::WINDOW_S,
                crate::rave_tier::LIMIT_MS
            );
        }
    }

    /// The weather drawn at the World's `tick` and the step's `alpha`.
    pub fn at(&self, tick: i32, alpha: f32) -> WeatherAt {
        let time = clock(tick, alpha);
        WeatherAt { time: self.time, precip: self.precip, clock: time as f32, seed: self.seed, fade: fade(time) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_protocol::weather::{SkyPick, TimePick};

    #[test]
    fn the_player_picked_stage_takes_its_pick() {
        let mut s = WeatherSettings::default();
        let rain = Weather::new(TimePick::Night, SkyPick::Rain);
        s.set("m011", rain);
        let picked = [MatchKind::Lab { carry: None }, MatchKind::LocalPlay];
        for k in &picked {
            assert_eq!(pick_of(k, &s, "m011"), rain, "{k:?}");
            assert_eq!(pick_of(k, &s, "m009"), Weather::DEFAULT, "{k:?}");
        }
        let unpicked = [
            MatchKind::Default,
            MatchKind::Replay { name: "x".into() },
            MatchKind::Arcade,
            MatchKind::Online { net: None },
            MatchKind::Tutorial,
            MatchKind::Waves { variant: mvs_sim::setup::WavesVariant::Endless },
            MatchKind::Gauntlet,
        ];
        for k in &unpicked {
            assert_eq!(pick_of(k, &s, "m011"), Weather::DEFAULT, "{k:?}");
        }
    }

    #[test]
    fn lab_resume_changes_the_current_weather_without_restarting_the_fight() {
        let mut current = None;
        let both = Weather::new(TimePick::Night, SkyPick::Rain);
        MatchWeather::repick(&mut current, both, "m011", 3, None);
        let active = current.as_mut().unwrap();
        assert_eq!((active.time, active.precip), (Some(TimeOfDay::Night), Some(Precip::Rain)));
        active.loaded = true;
        MatchWeather::repick(&mut current, both, "m011", 3, None);
        assert!(current.as_ref().unwrap().loaded);
        MatchWeather::repick(&mut current, Weather::DEFAULT, "m011", 3, None);
        assert!(current.is_none());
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
        let w = MatchWeather {
            time: Some(TimeOfDay::Night),
            precip: Some(Precip::Rain),
            seed: 7,
            stage: "m011".into(),
            tier: TierWatch::new(None),
            loaded: false,
            failed: false,
        };
        assert_eq!(w.at(120, 0.25), w.at(120, 0.25));
        assert_eq!(w.at(120, 0.25).seed, 7);
    }

    #[test]
    fn rave_is_a_dev_pick_and_a_tier_of_its_own() {
        let rave = Weather::of_name("rave+clear").unwrap();
        assert_eq!(rave, Weather::new(TimePick::Rave, SkyPick::Clear));
        assert_eq!(Weather::of_name("rave"), Some(Weather::new(TimePick::Rave, SkyPick::Default)));
        let pair = |w: MatchWeather| (w.time, w.precip);
        assert_eq!(MatchWeather::resolve(rave, "m011", 3, None).map(pair), Some((Some(TimeOfDay::Rave), None)));
        // (Thunder under Rave is Rain: the prep's rule)
        let both = Weather::new(TimePick::Rave, SkyPick::Thunder);
        let want = Some((Some(TimeOfDay::Rave), Some(Precip::Rain)));
        assert_eq!(MatchWeather::resolve(both, "m011", 3, None).map(pair), want);
        let mut w = MatchWeather::resolve(rave, "m011", 3, None).unwrap();
        assert_eq!(w.tier.tier(), RaveTier::High);
        for _ in 0..300 {
            w.frame_drawn(1.0 / 60.0, Some(20.0));
        }
        assert_eq!(w.tier.tier(), RaveTier::Low);
        // (a forced tier, and a time that is not Rave, never move)
        let mut w = MatchWeather::resolve(rave, "m011", 3, Some(RaveTier::High)).unwrap();
        let night = Weather::new(TimePick::Night, SkyPick::Clear);
        let mut n = MatchWeather::resolve(night, "m011", 3, None).unwrap();
        for _ in 0..300 {
            w.frame_drawn(1.0 / 60.0, Some(20.0));
            n.frame_drawn(1.0 / 60.0, Some(20.0));
        }
        assert_eq!((w.tier.tier(), n.tier.tier()), (RaveTier::High, RaveTier::High));
    }

    #[test]
    fn a_pick_resolves_on_the_stage_and_seed() {
        assert!(MatchWeather::resolve(Weather::DEFAULT, "m011", 3, None).is_none());
        let pair = |w: MatchWeather| (w.time, w.precip);
        let random = Weather::new(TimePick::Random, SkyPick::Random);
        let a = MatchWeather::resolve(random, "m011", 3, None).map(pair);
        assert_eq!(a, MatchWeather::resolve(random, "m011", 3, None).map(pair));
        let snow = Weather::new(TimePick::Default, SkyPick::Snow);
        assert_eq!(MatchWeather::resolve(snow, "m011", 3, None).map(pair), Some((None, Some(Precip::Snow))));
        let night = Weather::new(TimePick::Night, SkyPick::Clear);
        assert_eq!(MatchWeather::resolve(night, "m011", 3, None).map(pair), Some((Some(TimeOfDay::Night), None)));
        let both = Weather::new(TimePick::Night, SkyPick::Rain);
        let want = Some((Some(TimeOfDay::Night), Some(Precip::Rain)));
        assert_eq!(MatchWeather::resolve(both, "m011", 3, None).map(pair), want);
    }
}
