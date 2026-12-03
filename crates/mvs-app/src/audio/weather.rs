//! (the port's own) The weather's sound: a quiet bed per weather under the match's own sound (a fall's, over the time
//! of day's air where the two fit), Thunder's claps at its strikes and a snow or wet layer on the fighters' steps.
//! The weather is a picture only (the sim never knows it): the frame's [`WeatherAt`] comes from the program, the
//! claps from the strikes the look draws ([`mvs_render::weather::strikes`]), so every game hears the same claps at
//! the same moments.
//!
//! The beta has no weather and so no sound for it; every sound here is a stage's or an item's event picked by its
//! name and spectrum. Its level is set by how far from the listener it plays: the events are 3D with the stage
//! ambience's or the fighters' attenuation, which leaves a sound whole to 110 m or more and fades it past that
//! ([`Att`]), so a level under the event's own is a distance past 110 m (and a little duller there). The beds play
//! on the stage ambience's bus (`hdr_amb`) as a stage's own beds do. [`WeatherSound`] holds no World: the stage
//! select screen's backdrop can play a bed with it (`Level::Backdrop`).

use mvs_audio::tape::post::Call;
use mvs_render::weather::{Precip, Strike, TimeOfDay, WeatherAt, strikes};

type V3 = [f64; 3];

/// The beds' game objects (one per layer), the claps' and the steps' layer's.
const AK_BED: i32 = 5004;
const AK_CLAP: i32 = 5008;
const AK_STEP: i32 = 5010;

// Unverified: the beta has no weather and so no sound for it; each layer is a build event picked by its name and
// its spectrum (none is named rain, snow or night): the Court's bed is a steady hiss over 2.5 kHz (light rain), the
// trophy room's waterfall a low steady wash (rain's body), the cliff wind the podium's gusty wind, the Sky Arena's
// wind bed a thin steady wind and its gust emitter single gusts at random times (its own timers), the trophy room's
// bed quiet air (no cricket or insect is in the build), the Tree Fort's bed a soft low forest air (no bird call in it:
// the build's bird emitters play 30 dB and more under a bed when whole).
const HISS: &str = "amb_map_m010_bed_main";
const WASH: &str = "amb_map_trophyroom_emit_waterfall";
const STORM_WIND: &str = "amb_map_shared_bed_wind_cliff";
const COLD_WIND: &str = "amb_map_m011_bed_wind";
const GUSTS: &str = "amb_map_m011_emit_gust";
const NIGHT_AIR: &str = "amb_map_trophyroom_bed_main";
const DAY_AIR: &str = "amb_map_treehouse_bed_main";
// Unverified: the claps, picked by name and spectrum: four short bright cracks (Black Adam's thunderclap and small
// bolt, Garnet's bolt, the big bolt) for a near strike; the haunted mansion's own lightning roll (a random pick of
// ten, 2D: always at its stage's level) under a near one; the low layers of Black Adam's intro blast and thunderclap
// for a far one.
const CRACKS: [&str; 4] = [
    "sfx_cha_c021_thunderclap_hit",
    "sfx_cha_garnet_hit_lightningbolt",
    "sfx_cha_c021_lightning_strike_preliminary_hit",
    "sfx_cha_c021_lightning_strike_bigbolt_hit",
];
const NEAR_ROLL: &str = "amb_map_scoobydoo_emit_lightning";
const FAR_ROLLS: [&str; 2] =
    ["sfx_cha_c021_emote_intro_explosion_sweetener", "sfx_cha_c021_thunderclap_impact_sweetener"];
// Unverified: the steps' layers: the snowball's break (a soft crunch with a thud) on snow, Taz's small slurp (the
// quietest wet sound of the build) on a wet floor.
pub(super) const CRUNCH: &str = "sfx_shared_item_snowball_destroy";
const WET: &str = "sfx_cha_c015_foley_slurp";

/// Every event of the weather's sound: the scope a match with a weather loads.
pub const SOUNDS: [&str; 16] = [
    HISS,
    WASH,
    STORM_WIND,
    COLD_WIND,
    GUSTS,
    NIGHT_AIR,
    DAY_AIR,
    CRACKS[0],
    CRACKS[1],
    CRACKS[2],
    CRACKS[3],
    NEAR_ROLL,
    FAR_ROLLS[0],
    FAR_ROLLS[1],
    CRUNCH,
    WET,
];

/// An attenuation as measured through the port's mixer: the level (dB under the event's own) by the distance in
/// front of the listener (m), the last point silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Att {
    /// The stage ambience's (55537229) and the fighters' (762270123): whole to 112.5 m, silent at 300 m.
    Near,
    /// The wide beds' (268412202): whole to 125 m, silent at 500 m.
    Wide,
}

impl Att {
    fn pts(self) -> &'static [(f64, f64)] {
        match self {
            Att::Near => {
                &[(110.0, 0.0), (150.0, -5.9), (200.0, -16.5), (240.0, -30.0), (270.0, -48.0), (300.0, -120.0)]
            }
            // Unverified: measured to 310 m; past that the curve's last stretch is taken as a fall to silence at 500 m.
            Att::Wide => &[
                (110.0, 0.0),
                (150.0, -1.7),
                (200.0, -5.7),
                (240.0, -9.4),
                (270.0, -12.4),
                (310.0, -17.1),
                (400.0, -30.0),
                (500.0, -120.0),
            ],
        }
    }

    /// The distance (cm) that plays an event `db` under its own level (0 or more: whole, at 100 m).
    pub(super) fn at(self, db: f64) -> f64 {
        let p = self.pts();
        if db >= 0.0 {
            return 10_000.0;
        }
        for w in p.windows(2) {
            let ((d0, g0), (d1, g1)) = (w[0], w[1]);
            if db >= g1 {
                return 100.0 * (d0 + (d1 - d0) * (db - g0) / (g1 - g0));
            }
        }
        100.0 * p[p.len() - 1].0 + 1000.0
    }
}

/// A bed's layer: its event, its attenuation, and its level when whole (dB under the event's own).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layer {
    ev: &'static str,
    att: Att,
    db: f64,
}

// The levels, against the match's own (the offline mixer at the listener 20 m from the fighters, 100 ms RMS):
// a footstep peaks near -43 dBFS, a landing -32, a light hit -20. The beds sit 12 to 20 dB under a footstep.
/// Indoors a layer is this much lower (and duller, being farther): the weather is outside the walls.
const INDOOR_DB: f64 = -9.0;
/// The stage select screen's backdrop plays its bed this much lower.
const BACKDROP_DB: f64 = -6.0;
/// A bed's fade out when it stops (s).
const STOP_FADE: f64 = 1.5;

/// A weather whose bed plays: its time of day and its fall.
type Bed = (Option<TimeOfDay>, Option<Precip>);

/// The layers of a fall's bed.
fn fall_bed(precip: Precip) -> &'static [Layer] {
    match precip {
        Precip::Rain => &[Layer { ev: HISS, att: Att::Near, db: 0.0 }, Layer { ev: WASH, att: Att::Near, db: -7.0 }],
        Precip::Thunder => &[
            Layer { ev: HISS, att: Att::Near, db: 0.0 },
            Layer { ev: WASH, att: Att::Near, db: -2.0 },
            Layer { ev: STORM_WIND, att: Att::Wide, db: -5.0 },
        ],
        Precip::Snow => {
            &[Layer { ev: COLD_WIND, att: Att::Near, db: -9.0 }, Layer { ev: GUSTS, att: Att::Near, db: -6.0 }]
        }
    }
}

/// The layers of a time of day's air under the fall `precip` (none: its own bed).
// Unverified: chosen for how the layers sit, not heard together. Under Rain and Thunder no air: the hiss and the wash
// fill the same band and a calm forest or night air under a downpour reads as two places at once. Under Snow the
// day's warm forest air gives way to the cold wind; the night's quiet air stays, lower, for a still snowy night.
fn time_bed(time: TimeOfDay, precip: Option<Precip>) -> &'static [Layer] {
    match (time, precip) {
        (TimeOfDay::Night, None) => &[Layer { ev: NIGHT_AIR, att: Att::Wide, db: -18.0 }],
        // (Rave has no air of its own: the match's music is the rave; a fall under it sounds as under Night)
        (TimeOfDay::Night | TimeOfDay::Rave, Some(Precip::Snow)) => {
            &[Layer { ev: NIGHT_AIR, att: Att::Wide, db: -22.0 }]
        }
        (TimeOfDay::Day, None) => &[Layer { ev: DAY_AIR, att: Att::Wide, db: -15.0 }],
        (TimeOfDay::Sunset, None) => &[Layer { ev: DAY_AIR, att: Att::Wide, db: -18.0 }],
        _ => &[],
    }
}

/// The layers of a weather's bed: the fall's, then the time's air under it.
fn bed((time, precip): Bed) -> Vec<Layer> {
    let fall = precip.map_or(&[][..], fall_bed);
    let air = time.map_or(&[][..], |t| time_bed(t, precip));
    fall.iter().chain(air).copied().collect()
}

/// Who plays the bed: a match, or the stage select screen's backdrop (quieter).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Match,
    Backdrop,
}

/// The frame's weather as the sound reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub at: Option<WeatherAt>,
    /// The stage is under a roof (`mvs_render::weather::stage(key).indoor`).
    pub indoor: bool,
    /// The player's switch (`settings.weather.effects`): off, no weather sound.
    pub effects: bool,
    /// Storm Flood's own fade (0 none .. 1 whole): its rain and thunder take the weather's place.
    pub storm: f32,
}

impl Frame {
    /// How much of the weather is heard: its fade, less the storm's, 0 with the switch off.
    pub fn heard(&self) -> f32 {
        match self.at {
            Some(at) if self.effects => (at.fade * (1.0 - self.storm.clamp(0.0, 1.0))).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

/// A level `db` at `heard` (0..1, an amplitude), indoors or not, for `level`.
fn level_db(db: f64, heard: f32, indoor: bool, level: Level) -> f64 {
    let h = f64::from(heard.clamp(0.0, 1.0)).max(1e-6);
    db + 20.0 * h.log10()
        + if indoor { INDOOR_DB } else { 0.0 }
        + if level == Level::Backdrop { BACKDROP_DB } else { 0.0 }
}

/// The distance (cm) of a layer at `heard`, indoors or not, for `level`.
fn distance(l: &Layer, heard: f32, indoor: bool, level: Level) -> f64 {
    l.att.at(level_db(l.db, heard, indoor, level))
}

// ---- thunder

/// The faintest strike the schedule gives (`mvs_render::weather::strikes`: strengths 0.4 to 1): it is the horizon.
const FAINTEST: f32 = 0.4;

/// How far a strike is, 0 at hand .. 1 at the horizon: a strong strike is near, a drawn bolt nearer.
pub fn reach(s: &Strike) -> f32 {
    let d = ((1.0 - s.strength) / (1.0 - FAINTEST)).clamp(0.0, 1.0);
    if s.bolt { d * 0.6 } else { d }
}

/// The clap's delay after the flash (s) at the horizon: sound's 340 m/s over a far flash's kilometre or so, short
/// enough that the clap is still heard as its flash's.
pub const DELAY_FAR: f32 = 2.6;
/// A strike nearer than this cracks (else it only rolls).
pub const NEAR_UNDER: f32 = 0.25;
/// A clap due longer ago than this when first seen is not played (a late start, a jump of the clock).
const STALE: f32 = 0.75;

/// The clap's delay after its flash (s): at once for a bolt at hand, `DELAY_FAR` at the horizon.
pub fn delay(s: &Strike) -> f32 {
    DELAY_FAR * reach(s)
}

/// A mix of a strike's own values, the same on every game.
fn mix(s: &Strike) -> u32 {
    let mut h = s.at.to_bits() ^ s.strength.to_bits().rotate_left(11) ^ s.side.to_bits().rotate_left(23);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^ (h >> 16)
}

/// The pick of `n` sounds for a strike, never `last` twice running.
pub fn pick(s: &Strike, n: usize, last: Option<usize>) -> usize {
    let n = n.max(1);
    let i = mix(s) as usize % n;
    if Some(i) == last { (i + 1) % n } else { i }
}

/// What a strike plays: a near strike's crack (its index in the cracks) and the roll under it, or a far strike's
/// roll (its index in the far rolls); each with its level (dB under the event's own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clap {
    Near { crack: usize, db: f64 },
    Far { roll: usize, db: f64 },
}

/// A crack's level at hand and at `NEAR_UNDER` (dB under its own: a crack at hand peaks between a landing and a light
/// hit, never over a hit); a far roll's at `NEAR_UNDER` and at the horizon.
const CRACK_DB: [f64; 2] = [-16.0, -23.0];
const ROLL_DB: [f64; 2] = [-6.0, -18.0];

/// The clap of a strike, the last near and far picks given.
pub fn clap(s: &Strike, last: (Option<usize>, Option<usize>)) -> Clap {
    let r = f64::from(reach(s));
    let near_under = f64::from(NEAR_UNDER);
    if r < near_under {
        let crack = pick(s, CRACKS.len(), last.0);
        Clap::Near { crack, db: CRACK_DB[0] + (CRACK_DB[1] - CRACK_DB[0]) * r / near_under }
    } else {
        let t = (r - near_under) / (1.0 - near_under);
        Clap::Far { roll: pick(s, FAR_ROLLS.len(), last.1), db: ROLL_DB[0] + (ROLL_DB[1] - ROLL_DB[0]) * t }
    }
}

/// The strikes seen and not yet heard, and the ones heard.
#[derive(Debug, Default)]
struct Thunder {
    due: Vec<Strike>,
    heard: Vec<f32>,
    last: (Option<usize>, Option<usize>),
    time: f32,
}

impl Thunder {
    /// The claps due by `time` of the strikes `seen` (each strike once, however often it is seen).
    fn claps(&mut self, seen: impl IntoIterator<Item = Strike>, time: f32) -> Vec<(Strike, Clap)> {
        if time < self.time {
            *self = Thunder::default();
        }
        self.time = time;
        for s in seen {
            let known = self.heard.contains(&s.at) || self.due.iter().any(|d| d.at == s.at);
            if !known {
                self.due.push(s);
            }
        }
        self.due.sort_by(|a, b| (a.at + delay(a)).total_cmp(&(b.at + delay(b))));
        let mut out = Vec::new();
        while let Some(s) = self.due.first().copied().filter(|s| s.at + delay(s) <= time) {
            self.due.remove(0);
            self.heard.push(s.at);
            if self.heard.len() > 16 {
                self.heard.remove(0);
            }
            if time - (s.at + delay(&s)) > STALE {
                continue;
            }
            let c = clap(&s, self.last);
            match c {
                Clap::Near { crack, .. } => self.last.0 = Some(crack),
                Clap::Far { roll, .. } => self.last.1 = Some(roll),
            }
            out.push((s, c));
        }
        out
    }
}

// ---- steps

/// The layer on a fighter's step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepLayer {
    Snow,
    Wet,
}

/// The snow cover's build-up: its time constant and the time it is whole (s). These mirror the snow look's
/// `BUILD_TAU` and `BUILD_END` (`mvs-render` `weather/snow.rs`, private there): a change there is made here too, or
/// the crunch starts before or after the floor whitens.
const COVER_BUILD: [f32; 2] = [10.0, 40.0];
/// The cover a step crunches on.
const COVER_STEP: f32 = 0.5;
/// How much of the weather is heard for the steps to take its layer.
const STEP_HEARD: f32 = 0.5;
/// The layers' levels (dB under the event's own): the crunch a little under the step it goes with, the slurp as
/// it is (already 10 dB under a step).
const CRUNCH_DB: f64 = -15.0;
const WET_DB: f64 = 0.0;

/// How far the snow's cover has built up (0..1) `time` seconds into the weather.
pub fn cover(time: f32) -> f32 {
    let [tau, end] = COVER_BUILD;
    let f = |t: f32| 1.0 - (-t / tau).exp();
    (f(time.max(0.0)) / f(end)).min(1.0)
}

/// The layer a step of a fighter takes in this frame's weather: snow outdoors once the cover is down, wet outdoors
/// in Rain and Thunder.
pub fn step_layer(f: &Frame) -> Option<StepLayer> {
    let at = f.at?;
    if f.indoor || f.heard() < STEP_HEARD {
        return None;
    }
    match at.precip {
        Some(Precip::Snow) if cover(at.clock) >= COVER_STEP => Some(StepLayer::Snow),
        Some(Precip::Rain | Precip::Thunder) => Some(StepLayer::Wet),
        _ => None,
    }
}

// ---- the bed and the whole

/// Thunder's strikes around a time for a seed (as [`strikes`]).
pub type Schedule = fn(u32, f32) -> [Option<Strike>; 2];

/// The weather's sound: the bed playing, the thunder's strikes, the listener of the last frame.
#[derive(Debug, Default)]
pub struct WeatherSound {
    level: Level,
    /// Events the stage's own ambience plays: a layer of them is left out (no doubled bed).
    own: Vec<String>,
    /// The weather whose bed plays.
    playing: Option<Bed>,
    scoped: bool,
    thunder: Thunder,
    frame: Frame,
    /// The last frame's listener: its place, right and front.
    pov: Option<(V3, V3, V3)>,
    /// The strikes' schedule: the look's ([`strikes`]) unless a tool gives its own.
    schedule: Option<Schedule>,
}

fn key(i: usize) -> String {
    format!("weather bed {i}")
}

fn obj(base: i32, i: usize) -> i32 {
    base + i32::try_from(i).unwrap_or(0)
}

impl WeatherSound {
    /// A weather's sound for `level`, the stage's own ambience events given (lower case).
    pub fn new(level: Level, own: Vec<String>) -> WeatherSound {
        WeatherSound { level, own, ..WeatherSound::default() }
    }

    /// The same with the strikes of `schedule` in place of the look's (a tool's or a test's own strikes).
    #[must_use]
    pub fn with_schedule(mut self, schedule: Schedule) -> WeatherSound {
        self.schedule = Some(schedule);
        self
    }

    /// The scope a weather loads, its events the build has.
    pub fn scope(has: impl Fn(&str) -> bool) -> Vec<String> {
        SOUNDS.iter().filter(|e| has(e)).map(|e| (*e).to_owned()).collect()
    }

    /// Whether a weather of `time` and `precip` plays a sound: a bed (Rave alone has none), and with it the claps and
    /// the steps' layer.
    pub fn sounds(time: Option<TimeOfDay>, precip: Option<Precip>) -> bool {
        !bed((time, precip)).is_empty()
    }

    /// The bed's layers this weather plays (the stage's own left out).
    fn layers(&self, b: Bed) -> Vec<(usize, Layer)> {
        bed(b).into_iter().enumerate().filter(|(_, l)| !self.own.iter().any(|e| e == l.ev)).collect()
    }

    /// The frame's weather and the listener (`pos`, `right`, `front`): the bed started, placed, or stopped, the claps
    /// due played. `has` says which events the build has (the scope's). A match's scope is one of its begin's
    /// (`MatchAudio`'s `begin_match_calls`); another level scopes the first frame it is heard.
    pub fn frame(&mut self, f: Frame, pos: V3, right: V3, front: V3, has: &dyn Fn(&str) -> bool, out: &mut Vec<Call>) {
        self.frame = f;
        self.pov = Some((pos, right, front));
        let heard = f.heard();
        let kind = f.at.map(|a| (a.time, a.precip)).filter(|_| heard > 0.0);
        if kind.is_some() && !self.scoped && self.level != Level::Match {
            self.scoped = true;
            // (a name of its own: a match's begin sets "weather")
            out.push(Call::Scope { name: "backdrop-weather".into(), keep: Self::scope(has), lazy: Vec::new() });
        }
        let start = self.playing != kind;
        if start {
            self.stop(out);
        }
        if let Some(k) = kind {
            for (i, l) in self.layers(k) {
                let d = distance(&l, heard, f.indoor, self.level);
                out.push(Call::SetEmitter { owner: obj(AK_BED, i), pos: ahead(pos, front, d), front: neg(front) });
                if start {
                    let (ev, owner) = (l.ev.to_owned(), Some(obj(AK_BED, i)));
                    out.push(Call::Post { ev, owner, key: Some(key(i)), stop_key: None, at: None });
                }
            }
            self.playing = kind;
        }
        self.claps(pos, right, front, out);
    }

    /// Thunder's claps due this frame (the backdrop hears them too, lower).
    fn claps(&mut self, pos: V3, right: V3, front: V3, out: &mut Vec<Call>) {
        let f = self.frame;
        let Some(at) = f.at.filter(|a| a.precip == Some(Precip::Thunder) && f.heard() > 0.0) else {
            self.thunder = Thunder::default();
            return;
        };
        let seen = self.schedule.unwrap_or(strikes)(at.seed, at.clock).into_iter().flatten();
        for (s, c) in self.thunder.claps(seen, at.clock) {
            // (across the screen as the flash is: to the listener's right for a strike on the right)
            let across = f64::from(s.side.clamp(0.0, 1.0) - 0.5);
            let mut place = |ev: &str, db: f64| {
                let d = Att::Near.at(level_db(db, f.heard(), f.indoor, self.level));
                let p = ahead(ahead(pos, front, d), right, across * d);
                let lc = "cha_locally_controlled".to_owned();
                out.push(Call::SetRtpc { name: lc, value: 1.0, owner: AK_CLAP, interp_ms: 0.0 });
                out.push(Call::Post {
                    ev: ev.to_owned(),
                    owner: Some(AK_CLAP),
                    key: None,
                    stop_key: None,
                    at: Some(p),
                });
            };
            match c {
                Clap::Near { crack, db } => {
                    place(CRACKS[crack], db);
                    // (2D: its own level, whatever the place)
                    place(NEAR_ROLL, 0.0);
                }
                Clap::Far { roll, db } => place(FAR_ROLLS[roll], db),
            }
        }
    }

    /// The layer of a fighter's step at `pos` (UE), posted in the step's way from the listener, at its level (none in
    /// this frame's weather).
    pub fn step(&self, pos: V3, out: &mut Vec<Call>) {
        let Some((lis, _, front)) = self.pov else { return };
        let (ev, db) = match step_layer(&self.frame) {
            Some(StepLayer::Snow) => (CRUNCH, CRUNCH_DB),
            Some(StepLayer::Wet) => (WET, WET_DB),
            None => return,
        };
        let to = [pos[0] - lis[0], pos[1] - lis[1], pos[2] - lis[2]];
        let len = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
        let way = if len > 1.0 { [to[0] / len, to[1] / len, to[2] / len] } else { front };
        let d = Att::Near.at(db).max(len);
        let lc = "cha_locally_controlled".to_owned();
        out.push(Call::SetRtpc { name: lc, value: 1.0, owner: AK_STEP, interp_ms: 0.0 });
        out.push(Call::Post {
            ev: ev.to_owned(),
            owner: Some(AK_STEP),
            key: None,
            stop_key: None,
            at: Some(ahead(lis, way, d)),
        });
    }

    /// Every voice of it stopped by someone else (a Lab reset's stop-all, the match's end): the next frame starts
    /// the bed again.
    pub fn forget(&mut self) {
        self.playing = None;
        self.thunder = Thunder::default();
    }

    /// The bed stopped (the switch turned off, the weather changed, the backdrop left).
    pub fn stop(&mut self, out: &mut Vec<Call>) {
        if let Some(k) = self.playing.take() {
            for (i, _) in self.layers(k) {
                out.push(Call::StopKey { key: key(i), fade: STOP_FADE, curve: None });
            }
        }
    }
}

fn ahead(p: V3, dir: V3, d: f64) -> V3 {
    [p[0] + dir[0] * d, p[1] + dir[1] * d, p[2] + dir[2] * d]
}

fn neg(v: V3) -> V3 {
    [-v[0], -v[1], -v[2]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_render::weather::WeatherKind;

    fn strike(at: f32, strength: f32, side: f32, bolt: bool) -> Strike {
        Strike { at, strength, side, bolt }
    }

    fn weather(kind: WeatherKind, clock: f32, fade: f32) -> Option<WeatherAt> {
        let (time, precip) = kind.parts();
        Some(WeatherAt { time, precip, clock, seed: 7, fade })
    }

    const RIGHT: V3 = [0.0, 1.0, 0.0];
    const FRONT: V3 = [1.0, 0.0, 0.0];

    #[test]
    fn a_clap_is_a_pure_function_of_its_strike() {
        let s = strike(12.25, 0.95, 0.3, true);
        assert_eq!(clap(&s, (None, None)), clap(&s, (None, None)));
        assert!(matches!(clap(&s, (None, None)), Clap::Near { .. }), "a strong bolt is near: it cracks");
        let far = strike(14.0, 0.1, 0.7, false);
        assert!(matches!(clap(&far, (None, None)), Clap::Far { .. }), "a faint flash only rolls");
        assert!(delay(&s) < 0.2 && delay(&far) > 2.0, "{} {}", delay(&s), delay(&far));
        let fainter = strike(14.0, 0.6, 0.7, false);
        let (Clap::Far { db: a, .. }, Clap::Far { db: b, .. }) =
            (clap(&far, (None, None)), clap(&fainter, (None, None)))
        else {
            panic!("both far")
        };
        assert!(a < b, "a farther roll is quieter: {a} {b}");
    }

    #[test]
    fn no_clap_twice_running() {
        let mut last = (None, None);
        for k in 0..200u16 {
            let s = strike(f32::from(k) * 3.7, 0.2 + f32::from(k % 7) * 0.1, f32::from(k % 5) * 0.2, k % 3 == 0);
            match clap(&s, last) {
                Clap::Near { crack, .. } => {
                    assert_ne!(Some(crack), last.0, "crack {k}");
                    last.0 = Some(crack);
                }
                Clap::Far { roll, .. } => {
                    assert_ne!(Some(roll), last.1, "roll {k}");
                    last.1 = Some(roll);
                }
            }
        }
    }

    #[test]
    fn a_strike_seen_twice_plays_once_and_a_far_one_waits_for_its_delay() {
        let a = strike(10.0, 0.1, 0.5, false);
        let b = strike(11.0, 0.95, 0.5, true);
        let mut t = Thunder::default();
        let mut played = Vec::new();
        for k in 0..420u16 {
            let time = 9.0 + f32::from(k) / 60.0;
            // (the pair the schedule gives: the last flashed and the next; A drops out once B has flashed)
            let seen: Vec<Strike> = if time < 10.0 {
                vec![a]
            } else if time < 11.0 {
                vec![a, b]
            } else {
                vec![b]
            };
            for (s, _) in t.claps(seen, time) {
                played.push((s.at, time));
            }
        }
        assert_eq!(played.len(), 2, "{played:?}");
        assert!((played[0].0 - 11.0).abs() < 1e-6, "the near bolt cracks at once, before the far flash's roll");
        assert!((played[0].1 - 11.0 - delay(&b)).abs() < 0.02);
        assert!((played[1].0 - 10.0).abs() < 1e-6);
        assert!((played[1].1 - 10.0 - delay(&a)).abs() < 0.02, "{played:?}");
    }

    #[test]
    fn a_clap_due_long_ago_is_not_played() {
        let mut t = Thunder::default();
        assert!(t.claps([strike(5.0, 0.9, 0.5, true)], 30.0).is_empty());
    }

    #[test]
    fn the_bed_follows_the_fade_indoors_and_the_switch() {
        let f = Frame { at: weather(WeatherKind::Rain, 5.0, 1.0), indoor: false, effects: true, storm: 0.0 };
        assert!((f.heard() - 1.0).abs() < 1e-6);
        assert!(Frame { effects: false, ..f }.heard() == 0.0, "the switch off: silent");
        assert!(Frame { storm: 1.0, ..f }.heard() == 0.0, "Storm Flood risen: its own rain plays");
        assert!(Frame { at: None, ..f }.heard() == 0.0);
        let l = Layer { ev: HISS, att: Att::Near, db: -3.0 };
        let whole = distance(&l, 1.0, false, Level::Match);
        assert!(whole > 11_000.0 && whole < 15_000.0, "{whole}");
        assert!(distance(&l, 0.5, false, Level::Match) > whole);
        assert!(distance(&l, 0.0, false, Level::Match) >= 30_000.0, "faded out: silent");
        assert!(distance(&l, 1.0, true, Level::Match) > whole, "indoors: lower");
        assert!(distance(&l, 1.0, false, Level::Backdrop) > whole, "the backdrop: lower");
        let mut prev = f64::INFINITY;
        for k in 0..=20u8 {
            let d = distance(&l, f32::from(k) / 20.0, false, Level::Match);
            assert!(d <= prev, "nearer as it fades in");
            prev = d;
        }
        // (the measured curve read back: -16.5 dB at 200 m)
        assert!((Att::Near.at(-16.5) - 20_000.0).abs() < 1.0);
        assert!((Att::Wide.at(-5.7) - 20_000.0).abs() < 1.0);
    }

    #[test]
    fn a_bed_starts_once_moves_with_the_fade_and_stops_cleanly() {
        let mut w = WeatherSound::new(Level::Match, Vec::new());
        let has = |_: &str| true;
        let mut out = Vec::new();
        let mut f = Frame { at: weather(WeatherKind::Thunder, 0.0, 0.2), indoor: false, effects: true, storm: 0.0 };
        w.frame(f, [0.0; 3], RIGHT, FRONT, &has, &mut out);
        let posts = |out: &[Call]| out.iter().filter(|c| matches!(c, Call::Post { key: Some(_), .. })).count();
        assert!(!out.iter().any(|c| matches!(c, Call::Scope { .. })), "a match's scope is its begin's");
        assert_eq!(posts(&out), 3, "rain, its wash and the storm's wind");
        let far = out.iter().find_map(|c| match c {
            Call::SetEmitter { owner: AK_BED, pos, .. } => Some(pos[0]),
            _ => None,
        });
        out.clear();
        f.at = weather(WeatherKind::Thunder, 0.5, 1.0);
        w.frame(f, [0.0; 3], RIGHT, FRONT, &has, &mut out);
        assert_eq!(posts(&out), 0, "no second post");
        let near = out.iter().find_map(|c| match c {
            Call::SetEmitter { owner: AK_BED, pos, .. } => Some(pos[0]),
            _ => None,
        });
        assert!(near < far, "{near:?} {far:?}");
        out.clear();
        w.frame(Frame { effects: false, ..f }, [0.0; 3], RIGHT, FRONT, &has, &mut out);
        assert_eq!(out.iter().filter(|c| matches!(c, Call::StopKey { .. })).count(), 3);
        // (a stage that plays a layer itself: the layer is left out)
        let mut own = WeatherSound::new(Level::Match, vec![HISS.to_owned()]);
        out.clear();
        own.frame(f, [0.0; 3], RIGHT, FRONT, &has, &mut out);
        assert_eq!(posts(&out), 2);
    }

    #[test]
    fn a_fall_plays_over_the_time_s_air_where_they_fit() {
        let evs = |time, precip| bed((time, precip)).iter().map(|l| l.ev).collect::<Vec<_>>();
        assert_eq!(evs(Some(TimeOfDay::Night), None), [NIGHT_AIR]);
        assert_eq!(evs(None, Some(Precip::Rain)), [HISS, WASH], "a fall alone: its own bed");
        assert_eq!(evs(Some(TimeOfDay::Night), Some(Precip::Rain)), [HISS, WASH], "no night air in the rain");
        assert_eq!(evs(Some(TimeOfDay::Day), Some(Precip::Thunder)), [HISS, WASH, STORM_WIND]);
        assert_eq!(evs(Some(TimeOfDay::Night), Some(Precip::Snow)), [COLD_WIND, GUSTS, NIGHT_AIR]);
        assert_eq!(evs(Some(TimeOfDay::Sunset), Some(Precip::Snow)), [COLD_WIND, GUSTS]);
        // (Rave has no air of its own: the match's music is the rave; a fall under it sounds as under Night)
        assert_eq!(evs(Some(TimeOfDay::Rave), None), [] as [&str; 0]);
        assert_eq!(evs(Some(TimeOfDay::Rave), Some(Precip::Rain)), evs(Some(TimeOfDay::Night), Some(Precip::Rain)));
        assert_eq!(evs(Some(TimeOfDay::Rave), Some(Precip::Snow)), evs(Some(TimeOfDay::Night), Some(Precip::Snow)));
        // (a bed of four layers at most: the beds' game objects run up to the claps')
        for time in [None, Some(TimeOfDay::Day), Some(TimeOfDay::Sunset), Some(TimeOfDay::Night)] {
            for precip in [None, Some(Precip::Rain), Some(Precip::Thunder), Some(Precip::Snow)] {
                assert!(obj(AK_BED, bed((time, precip)).len()) <= AK_CLAP);
            }
        }
        // (the pair's change restarts the bed: Night to Night and Rain)
        let mut w = WeatherSound::new(Level::Match, Vec::new());
        let has = |_: &str| true;
        let mut out = Vec::new();
        let f = Frame { at: weather(WeatherKind::Night, 5.0, 1.0), indoor: false, effects: true, storm: 0.0 };
        w.frame(f, [0.0; 3], RIGHT, FRONT, &has, &mut out);
        out.clear();
        let at = f.at.map(|a| WeatherAt { precip: Some(Precip::Rain), ..a });
        w.frame(Frame { at, ..f }, [0.0; 3], RIGHT, FRONT, &has, &mut out);
        assert_eq!(out.iter().filter(|c| matches!(c, Call::StopKey { .. })).count(), 1, "the night air stops");
        let posts: Vec<&str> = out
            .iter()
            .filter_map(|c| match c {
                Call::Post { ev, key: Some(_), .. } => Some(ev.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(posts, [HISS, WASH]);
    }

    #[test]
    fn steps_crunch_on_settled_snow_outdoors_and_are_wet_in_rain() {
        let f = |kind, time, indoor| Frame { at: weather(kind, time, 1.0), indoor, effects: true, storm: 0.0 };
        assert_eq!(step_layer(&f(WeatherKind::Snow, 2.0, false)), None, "no cover yet");
        assert_eq!(step_layer(&f(WeatherKind::Snow, 20.0, false)), Some(StepLayer::Snow));
        assert_eq!(step_layer(&f(WeatherKind::Snow, 20.0, true)), None, "indoors: no snow on the floor");
        assert_eq!(step_layer(&f(WeatherKind::Rain, 1.0, false)), Some(StepLayer::Wet));
        assert_eq!(step_layer(&f(WeatherKind::Thunder, 1.0, false)), Some(StepLayer::Wet));
        assert_eq!(step_layer(&f(WeatherKind::Rain, 1.0, true)), None);
        assert_eq!(step_layer(&f(WeatherKind::Night, 99.0, false)), None);
        assert_eq!(step_layer(&Frame { effects: false, ..f(WeatherKind::Rain, 1.0, false) }), None);
        assert!(cover(0.0).abs() < 1e-6 && (cover(COVER_BUILD[1]) - 1.0).abs() < 1e-6);
    }
}
