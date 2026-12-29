//! Match-local events and clip cues. The rig or stage owns the media, the audio thread
//! receives only the chosen sample. Selection never advances the match or bank RNG.
use crate::{
    Audio, Cmd, Key, V3,
    ctl::Rng,
    key_hash,
    tape::post::{Call, Line},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

// Keep the checked WAV payload at its original width. A large mono voice
// table should cost two bytes per frame, even when the device is stereo.
pub type Pcm = Arc<Pcm16>;

#[derive(Debug, PartialEq)]
pub enum Pcm16 {
    Mono(Box<[i16]>),
    Stereo(Box<[[i16; 2]]>),
}

impl Pcm16 {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Mono(data) => data.len(),
            Self::Stereo(data) => data.len(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn frame(&self, index: usize) -> [f32; 2] {
        let pair = match self {
            Self::Mono(data) => [data[index]; 2],
            Self::Stereo(data) => data[index],
        };
        pair.map(|x| f32::from(x) / 32768.)
    }
}

// The first two routes retain the legacy effect and voice choices. Keep
// these in Mix order for the pause mask and native volume hierarchy.
pub(crate) const BUSES: [u32; 6] =
    [1_799_302_694, 1_199_225_261, 3_255_596_341, 3_518_625_407, 3_406_152_838, 2_054_245_787];

/// Only fixed routes can be addressed, never an arbitrary bus in the store.
#[derive(Clone, Copy, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mix {
    Impact,
    Dialogue,
    Fighter,
    Effort,
    Announcer,
    /// Only a stage's track can request the native music route.
    #[serde(skip)]
    Music,
}

impl Mix {
    pub fn voice(self) -> bool {
        matches!(self, Self::Dialogue | Self::Effort | Self::Announcer)
    }
}

#[derive(Clone, Copy, Debug, Default, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Spatial {
    #[default]
    None,
    Fighter,
    Dialogue,
    Close,
}

impl Spatial {
    pub(crate) fn attenuation(self) -> Option<u32> {
        match self {
            Self::None => None,
            Self::Fighter => Some(762_270_123),
            Self::Dialogue => Some(645_935_210),
            Self::Close => Some(190_505_557),
        }
    }
}

/// Read-only responses to the mixer's existing game parameters. No script
/// runs on the render thread, and a fighter cannot set another object's level.
#[derive(Clone, Copy, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Tutorial,
    Polymorph,
    Opponent,
    OpponentFoley,
    Charge,
    Impact,
    Landing,
    Duck,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuxSend {
    #[default]
    None,
    Opponent,
    AddOpponent,
    Both,
}

/// Up to six breakpoints of contribution to the shared dynamics window.
/// The value is independent of the actual recording's level.
#[derive(Clone, Copy, Debug, Default)]
pub struct Level {
    pub limit: Option<Limit>,
    pub gain_db: f64,
    pub lpf: u8,
    pub hpf: u8,
    pub reverb_db: Option<f32>,
    pub envelope: [[f32; 2]; 6],
    pub points: u8,
    /// PCM frame to return to after the first pass through a loop.
    pub loop_start: u32,
}

impl Level {
    pub(crate) fn peak(&self, frame: f32) -> f64 {
        let pts = &self.envelope[..usize::from(self.points).min(self.envelope.len())];
        let Some([mut prev, mut db]) = pts.first().copied() else { return 0. };
        for &[x, y] in &pts[1..] {
            if frame <= x {
                let part = ((frame - prev) / (x - prev).max(1.)).clamp(0., 1.);
                return f64::from(db + (y - db) * part);
            }
            (prev, db) = (x, y);
        }
        f64::from(db)
    }
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limit {
    pub group: u8,
    pub count: u8,
    #[serde(default)]
    pub keep_first: bool,
    #[serde(default)]
    pub shared: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    pub mix: Option<Mix>,
    pub spatial: Spatial,
    pub responses: [Option<Response>; 5],
    pub send: AuxSend,
}
#[derive(Debug, Default)]
pub struct Bank {
    pub samples: BTreeMap<u16, (Pcm, String)>,
    /// Each post chooses one variant per layer. Empty means explicitly silent.
    pub events: BTreeMap<String, Vec<Event>>,
    /// Optional stop action before a post's layers, scoped to this source
    /// and the same emitter. The pair is the event id and fade in ms.
    pub stops: BTreeMap<String, (String, u16)>,
    /// Maximum playing time in ms for effects released by another event.
    pub repeat_ms: BTreeMap<String, u16>,
    pub clips: BTreeMap<(usize, usize), Event>,
}

impl Bank {
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

#[derive(Debug)]
pub struct Event {
    pub variants: Vec<u16>,
    pub surfaces: BTreeMap<String, Vec<u16>>,
    pub avoid_repeat: bool,
    pub chance_percent: u8,
    pub gain_percent: u8,
    pub levels: BTreeMap<u16, Level>,
    pub gain_variation_db: f64,
    pub delay_ms: u16,
    pub settings: Settings,
    pub pitch_cents: i16,
    pub pitch_variation: u16,
    pub distance: u16,
    pub voice: bool,
    pub looping: bool,
}

#[derive(Debug)]
pub struct Play {
    pub(crate) samples: Pcm,
    pub(crate) event: Option<u64>,
    pub(crate) owner: i32,
    pub(crate) emitter: i32,
    pub(crate) gain: f32,
    pub(crate) rate: f64,
    pub(crate) distance: u16,
    pub(crate) at: Option<V3>,
    pub(crate) voice: bool,
    pub(crate) settings: Settings,
    pub(crate) level: Level,
    pub(crate) delay_frames: u32,
    pub(crate) key: Option<Key>,
    pub(crate) looping: bool,
    pub(crate) repeat_frames: Option<u32>,
}

#[derive(Default)]
pub(crate) struct Bindings {
    owners: BTreeMap<i32, Owner>,
    surfaces: BTreeMap<i32, String>,
}

struct Owner {
    bank: Weak<Bank>,
    // A keyed stop can have a different name from its start. Keep one
    // clock for the bank while each layer retains its own random history.
    high: u32,
    events: BTreeMap<String, History>,
    clips: BTreeMap<(usize, usize), History>,
}

#[derive(Default)]
struct History {
    last: Option<u16>,
    draws: u64,
}

impl History {
    fn pick(&mut self, ev: &Event, seed: u64, surface: Option<&String>, sure: bool) -> Option<(u16, f64)> {
        let mut rng = Rng::Seeded(seed.wrapping_add(self.draws));
        self.draws = self.draws.wrapping_add(1);
        if ev.gain_percent == 0 || (!sure && rng.draw() * 100. >= f64::from(ev.chance_percent)) {
            return None;
        }
        let choices = surface.and_then(|s| ev.surfaces.get(s)).unwrap_or(&ev.variants);
        let allowed = |slot: &&u16| !ev.avoid_repeat || choices.len() == 1 || Some(**slot) != self.last;
        let size = choices.iter().filter(allowed).count();
        let index = (rng.draw() * size as f64) as usize;
        let slot = *choices.iter().filter(allowed).nth(index)?;
        self.last = Some(slot);
        let cents = f64::from(ev.pitch_cents) + f64::from(ev.pitch_variation) * (2. * rng.draw() - 1.);
        Some((slot, crate::math::pow(2., cents.clamp(-1200., 1200.) / 1200.)))
    }
}

#[derive(Clone, Copy)]
struct Post {
    owner: i32,
    emitter: i32,
    sure: bool,
    tick: u32,
    key: Option<Key>,
    at: Option<V3>,
}

enum Source<'a> {
    Clip(usize, usize),
    Named(&'a str, usize),
}

impl Bindings {
    fn choose(&mut self, post: Post, source: Source<'_>) -> Option<(u16, Play)> {
        let Post { owner, emitter, tick, key, at, sure } = post;
        let binding = self.owners.get_mut(&owner)?;
        let bank = binding.bank.upgrade()?;
        let (ev, history, seed, event) = match source {
            Source::Clip(clip, layer) => {
                let id = (clip, layer);
                let ev = bank.clips.get(&id)?;
                // The clip's activation mask already suppresses rewinds. A paused
                // loop may have to start again while still on the same frame.
                (ev, binding.clips.entry(id).or_default(), ((clip as u64) << 16) | layer as u64, None)
            }
            Source::Named(name, layer) => {
                let ev = bank.events.get(name)?.get(layer)?;
                // Colons cannot appear in a package event identifier.
                let label = if layer == 0 { name.to_owned() } else { format!("{name}:{layer}") };
                let seed = key_hash(&label);
                let history = binding.events.entry(label).or_default();
                (ev, history, seed, Some(key_hash(name)))
            }
        };
        let seed = seed ^ (u64::from(owner.cast_unsigned()) << 32) ^ u64::from(tick).rotate_left(17);
        let (slot, rate) = history.pick(ev, seed, self.surfaces.get(&emitter), sure)?;
        let samples = bank.samples.get(&slot)?.0.clone();
        let level = ev.levels.get(&slot).copied().unwrap_or_default();
        let mut db = level.gain_db;
        if ev.gain_variation_db > 0. {
            let mut rng = Rng::Seeded(!seed ^ history.draws.rotate_left(31));
            db += ev.gain_variation_db * (2. * rng.draw() - 1.);
        }
        let play = Play {
            samples,
            event,
            owner,
            emitter,
            gain: f32::from(ev.gain_percent.min(100)) / 100. * crate::math::db_to_gain(db.clamp(-96., 12.)) as f32,
            settings: ev.settings,
            level,
            delay_frames: u32::from(ev.delay_ms) * (crate::RATE / 1000),
            rate,
            distance: ev.distance,
            at,
            voice: ev.voice,
            key,
            // A one-shot post has no corresponding stop. Never leave it looping.
            looping: ev.looping && key.is_some(),
            repeat_frames: None,
        };
        Some((slot, play))
    }
}

impl Audio {
    /// Called before a match's first posts, including after a package reload.
    pub fn bind_packages<'a>(&mut self, tick: u32, banks: impl Iterator<Item = (i32, &'a Arc<Bank>)>) {
        self.bind_roster(tick, banks, None);
    }

    /// The Lab's reset and kept-level swap already stop everything outside
    /// the stage group. Retain the stage's bank and cue clock, even when the
    /// old or new roster has no package fighters. An unfiltered sample stop
    /// here would also kill the music and loops that the group kept.
    pub fn bind_roster<'a>(
        &mut self,
        tick: u32,
        banks: impl Iterator<Item = (i32, &'a Arc<Bank>)>,
        keep_stage: Option<i32>,
    ) {
        let clearing = !self.packages.owners.is_empty();
        let kept = keep_stage.and_then(|id| self.packages.owners.remove_entry(&id));
        if clearing && kept.is_none() {
            self.send(tick, Cmd::StopLabSample { owner: None });
        }
        self.packages = Bindings::default();
        if let Some((id, stage)) = kept {
            self.packages.owners.insert(id, stage);
        }
        for (owner, bank) in banks {
            self.attach_bank(owner, bank);
        }
        if clearing || !self.packages.owners.is_empty() {
            self.send(tick, Cmd::HoldLabSamples(false));
        }
    }

    /// Add a stage's bank after the roster has been bound. Installing a
    /// different match still clears both sets of bindings in bind_packages.
    pub fn attach_bank(&mut self, owner: i32, bank: &Arc<Bank>) {
        self.packages.owners.insert(
            owner,
            Owner { bank: Arc::downgrade(bank), high: 0, events: BTreeMap::new(), clips: BTreeMap::new() },
        );
    }

    /// A replay seek or Lab restore moves every bound cue clock. Rollback never calls this.
    pub fn seek_banks(&mut self, tick: u32) {
        for bank in self.packages.owners.values_mut() {
            bank.high = tick;
        }
    }

    /// The chosen slot is also what goes on the clip cue tape.
    pub fn package_cue(&mut self, tick: u32, owner: i32, clip: usize, layer: usize, key: Option<Key>) -> Option<u16> {
        let post = Post { owner, emitter: owner, tick, key, at: None, sure: false };
        let (slot, play) = self.packages.choose(post, Source::Clip(clip, layer))?;
        self.send(tick, Cmd::LabSample(play));
        Some(slot)
    }

    /// A pooled hit uses the pool's surface and the instigator's sounds. The
    /// match tags these posts with the fighter id before handing them over.
    pub(crate) fn package_call(&mut self, line: &Line) -> bool {
        let tick = line.tick;
        let (event, emitter, key, stop, at) = match &line.call {
            Call::Post { ev, owner, key, stop_key, at } => {
                (ev.as_str(), *owner, key.as_deref(), stop_key.as_deref(), *at)
            }
            Call::PostSure { ev, owner } => (ev.as_str(), Some(*owner), None, None, None),
            Call::SetSwitch { owner, group, value } if group == "physmat" && !self.packages.owners.is_empty() => {
                self.packages.surfaces.insert(*owner, value.clone());
                return false;
            }
            _ => return false,
        };
        if !event.starts_with("pkg_") {
            if event == "mix_stop_all_character_sfx" && emitter.is_some() && !self.packages.owners.is_empty() {
                self.send(tick, Cmd::StopLabSample { owner: emitter });
            }
            return false;
        }
        let (owner, name) = match event.split_once('#') {
            Some((who, name)) => (who[4..].parse().ok(), name),
            None => (emitter, event),
        };
        if let Some(owner) = owner {
            let post = Post {
                owner,
                emitter: emitter.unwrap_or(owner),
                tick,
                key: key.map(Key::new),
                at,
                sure: matches!(line.call, Call::PostSure { .. }),
            };
            let Some(binding) = self.packages.owners.get_mut(&owner) else { return true };
            let Some(bank) = binding.bank.upgrade() else { return true };
            let Some(layers) = bank.events.get(name) else { return true };
            // MatchAudio suppresses replay of the tick. Within a tick,
            // grants and collisions are separate posts, even on one key.
            if tick < binding.high {
                return true;
            }
            binding.high = tick;
            // Accept the post before sending either stop. A silent event
            // still carries both actions, an undeclared or stale one neither.
            if let Some(k) = stop {
                self.send(tick, Cmd::StopKey { key: Key::new(k), fade: 0.05, curve: None });
            }
            if let Some((target, fade_ms)) = bank.stops.get(name) {
                self.send(
                    tick,
                    Cmd::StopLabEvent { owner, emitter: post.emitter, event: key_hash(target), fade_ms: *fade_ms },
                );
            }
            for layer in 0..layers.len().min(4) {
                let Some((_, mut play)) = self.packages.choose(post, Source::Named(name, layer)) else { continue };
                if stop.is_some() || key.is_some_and(|k| k.contains(":vo")) {
                    play.looping = false;
                } else if key.is_none()
                    && !play.voice
                    && let Some(ms) = bank.repeat_ms.get(name)
                {
                    play.repeat_frames = Some(u32::from((*ms).min(15_000)) * (crate::RATE / 1000));
                }
                self.send(tick, Cmd::LabSample(play));
            }
        }
        // Unbound package events are silent. Never hash them into a native bank.
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event() -> Event {
        Event {
            variants: vec![1, 2],
            surfaces: BTreeMap::from([("rock".into(), vec![3])]),
            avoid_repeat: true,
            chance_percent: 100,
            gain_percent: 50,
            levels: BTreeMap::new(),
            gain_variation_db: 0.,
            settings: Settings::default(),
            delay_ms: 0,
            pitch_cents: 1200,
            pitch_variation: 0,
            distance: 1000,
            voice: true,
            looping: true,
        }
    }

    #[test]
    fn selection_is_repeatable_and_local_to_the_owner_and_event() {
        let mut h = History::default();
        let mut ev = event();
        ev.pitch_cents = 0;
        ev.pitch_variation = 600;
        ev.chance_percent = 0;
        assert!(h.pick(&ev, 8, None, false).is_none());
        assert!(h.pick(&ev, 8, None, true).is_some());
        ev.chance_percent = 100;
        let mut last = None;
        for seed in 0..50 {
            let (slot, rate) = h.pick(&ev, seed, None, false).unwrap();
            assert_ne!(last, Some(slot));
            assert!((0.7..1.42).contains(&rate));
            last = Some(slot);
        }
        ev.chance_percent = 50;
        let choices = || {
            let mut h = History::default();
            (0..100).map(|seed| h.pick(&ev, seed, None, false)).collect::<Vec<_>>()
        };
        let draws = choices();
        assert!(draws.iter().any(Option::is_none) && draws.iter().any(Option::is_some));
        assert_eq!(draws, choices());
    }

    #[test]
    fn mono_and_stereo_retain_the_original_pcm16_values() {
        let mono = Pcm16::Mono(Box::new([i16::MIN, 16384]));
        let stereo = Pcm16::Stereo(Box::new([[-8192, i16::MAX]]));
        assert_eq!(mono.len(), 2);
        assert_eq!(mono.frame(0), [-1.; 2]);
        assert_eq!(mono.frame(1), [0.5; 2]);
        assert_eq!(stereo.frame(0), [-0.25, 32767. / 32768.]);
    }

    #[test]
    fn all_layers_post_once_and_silent_events_never_fall_back() {
        let (mut audio, mut commands) = crate::tests::bare(Default::default());
        let mut data = Bank::default();
        for id in [256, 2047] {
            let pcm = Pcm16::Mono(Box::new([i16::try_from(id).unwrap()]));
            data.samples.insert(id, (Arc::new(pcm), String::new()));
        }
        let layers = [256, 2047].map(|id| Event { variants: vec![id], looping: false, ..event() });
        data.events.insert("pkg_layers".into(), layers.into());
        data.events.insert("pkg_silent".into(), vec![]);
        let bank = Arc::new(data);
        audio.bind_packages(0, [(1, &bank)].into_iter());
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        for (tick, name) in [(12, "pkg_layers"), (11, "pkg_layers"), (13, "pkg_silent")] {
            audio.call(&Line { tick, call: Call::PostSure { ev: name.into(), owner: 1 } }).unwrap();
        }
        for id in [256, 2047] {
            let Cmd::LabSample(play) = commands.pop().unwrap().cmd else { panic!() };
            assert!(Arc::ptr_eq(&play.samples, &bank.samples[&id].0));
        }
        assert!(commands.pop().is_err());
    }

    #[test]
    fn silent_stop_keeps_the_sending_bank_and_physical_emitter_on_rewind() {
        let (mut audio, mut commands) = crate::tests::bare(Default::default());
        let mut data = Bank::default();
        data.events.insert("pkg_begin".into(), vec![event()]);
        data.events.insert("pkg_end".into(), vec![]);
        data.stops.insert("pkg_end".into(), ("pkg_begin".into(), 30));
        let bank = Arc::new(data);
        audio.bind_packages(0, [(5, &bank)].into_iter());
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        for tick in [17, 16] {
            audio
                .call(&Line {
                    tick,
                    call: Call::Post {
                        ev: "pkg_5#pkg_end".into(),
                        owner: Some(9),
                        at: None,
                        key: None,
                        stop_key: Some("9:charge0".into()),
                    },
                })
                .unwrap();
        }
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::StopKey { key, .. } if key == Key::new("9:charge0")));
        let Cmd::StopLabEvent { owner, emitter, event, fade_ms } = commands.pop().unwrap().cmd else { panic!() };
        assert_eq!((owner, emitter, event, fade_ms), (5, 9, key_hash("pkg_begin"), 30));
        assert!(commands.pop().is_err());
    }

    #[test]
    fn only_a_current_declared_stop_releases_a_key() {
        let (mut audio, mut commands) = crate::tests::bare(Default::default());
        let mut data = Bank::default();
        data.events.insert("pkg_mark".into(), vec![]);
        data.events.insert("pkg_silent".into(), vec![]);
        let bank = Arc::new(data);
        audio.bind_packages(0, [(5, &bank)].into_iter());
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        audio.call(&Line { tick: 12, call: Call::PostSure { ev: "pkg_mark".into(), owner: 5 } }).unwrap();
        let stop = |tick, ev: &str| Line {
            tick,
            call: Call::Post { ev: ev.into(), owner: Some(9), key: None, at: None, stop_key: Some("9:charge0".into()) },
        };
        for line in [stop(11, "pkg_5#pkg_silent"), stop(20, "pkg_5#pkg_missing"), stop(20, "pkg_4#pkg_silent")] {
            audio.call(&line).unwrap();
            assert!(commands.pop().is_err());
        }
        audio.call(&stop(12, "pkg_5#pkg_silent")).unwrap();
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::StopKey { key, .. } if key == Key::new("9:charge0")));
        assert!(commands.pop().is_err());
    }

    #[test]
    fn bounded_effect_respects_its_named_stop_across_rewind() {
        let (mut audio, mut commands) = crate::tests::bare(Default::default());
        let mut data = Bank::default();
        data.samples.insert(1, (Arc::new(Pcm16::Mono(Box::new([1]))), String::new()));
        data.events
            .insert("pkg_begin".into(), vec![Event { variants: vec![1], voice: false, looping: false, ..event() }]);
        data.events.insert("pkg_end".into(), vec![]);
        data.stops.insert("pkg_end".into(), ("pkg_begin".into(), 80));
        data.repeat_ms.insert("pkg_begin".into(), 1000);
        let bank = Arc::new(data);
        audio.bind_packages(0, [(5, &bank)].into_iter());
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        for (tick, name) in [(12, "pkg_begin"), (11, "pkg_end"), (20, "pkg_end"), (19, "pkg_begin")] {
            audio.call(&Line { tick, call: Call::PostSure { ev: name.into(), owner: 5 } }).unwrap();
        }
        let Cmd::LabSample(play) = commands.pop().unwrap().cmd else { panic!() };
        assert!(!play.looping && play.key.is_none());
        assert_eq!(play.repeat_frames, Some(crate::RATE));
        let Cmd::StopLabEvent { owner, emitter, event, fade_ms } = commands.pop().unwrap().cmd else { panic!() };
        assert_eq!((owner, emitter, Some(event), fade_ms), (5, 5, play.event, 80));
        assert!(commands.pop().is_err());
    }

    #[test]
    fn stage_bank_coexists_with_fighters_and_only_rearms_after_a_seek() {
        let (mut audio, mut commands) = crate::tests::bare(Default::default());
        let mut data = Bank::default();
        data.samples.insert(1, (Arc::new(Pcm16::Mono(Box::new([1]))), String::new()));
        data.events.insert("pkg_sound".into(), vec![Event { variants: vec![1], ..event() }]);
        let fighter = Arc::new(data);
        let mut stage = Bank::default();
        stage.samples.insert(1, (Arc::new(Pcm16::Mono(Box::new([2]))), String::new()));
        stage.events.insert("pkg_sound".into(), vec![Event { variants: vec![1], ..event() }]);
        let stage = Arc::new(stage);
        audio.bind_packages(0, [(5, &fighter)].into_iter());
        audio.attach_bank(5020, &stage);
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        let post = |tick, owner| Line { tick, call: Call::PostSure { ev: "pkg_sound".into(), owner } };
        for (id, bank) in [(5, &fighter), (5020, &stage)] {
            audio.call(&post(24, id)).unwrap();
            let Cmd::LabSample(s) = commands.pop().unwrap().cmd else { panic!() };
            assert!(Arc::ptr_eq(&s.samples, &bank.samples[&1].0));
        }
        // A rollback suppresses old posts. A replay seek or checkpoint restore
        // rewinds both the stage and the fighters, even with no new roster.
        for owner in [5020, 5] {
            audio.call(&post(12, owner)).unwrap();
            assert!(commands.pop().is_err());
        }
        audio.seek_banks(10);
        for owner in [5020, 5] {
            audio.call(&post(12, owner)).unwrap();
            assert!(matches!(commands.pop().unwrap().cmd, Cmd::LabSample(s) if s.owner == owner));
        }
        assert!(commands.pop().is_err());
        // Respawn without a custom fighter. The old fighter goes away, a
        // rewound cue stays suppressed, and a fresh stage cue still plays.
        audio.bind_roster(13, std::iter::empty(), Some(5020));
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        audio.call(&post(25, 5)).unwrap();
        audio.call(&post(11, 5020)).unwrap();
        assert!(commands.pop().is_err());
        audio.call(&post(25, 5020)).unwrap();
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::LabSample(s) if s.owner == 5020));
        // A kept map's new match attaches the stage at its new tick 0.
        audio.bind_roster(0, [(6, &fighter)].into_iter(), Some(5020));
        audio.attach_bank(5020, &stage);
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        for owner in [5020, 6] {
            audio.call(&post(0, owner)).unwrap();
            assert!(matches!(commands.pop().unwrap().cmd, Cmd::LabSample(s) if s.owner == owner));
        }
        audio.bind_packages(0, std::iter::empty());
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::StopLabSample { owner: None }));
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        audio.call(&post(25, 5020)).unwrap();
        assert!(commands.pop().is_err());
    }

    #[test]
    fn package_calls_obey_owner_surface_key_clock_and_match_lifetime() {
        let (mut a, mut commands) = crate::tests::bare(Default::default());
        let mut data = Bank::default();
        for id in 1..=3 {
            data.samples.insert(id, (Arc::new(Pcm16::Mono(Box::new([i16::try_from(id).unwrap()]))), String::new()));
        }
        data.events.insert("pkg_test".into(), vec![event()]);
        data.events.insert("pkg_end".into(), vec![]);
        data.clips.insert((2, 0), event());
        let bank = Arc::new(data);
        a.bind_packages(0, [(5, &bank)].into_iter());
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::HoldLabSamples(false)));
        let post = |tick, owner| Line { tick, call: Call::PostSure { ev: "pkg_test".into(), owner } };
        a.call(&post(8, 6)).unwrap();
        assert!(commands.pop().is_err());
        a.call(&post(9, 5)).unwrap();
        let Cmd::LabSample(first) = commands.pop().unwrap().cmd else { panic!() };
        assert!(first.voice && !first.looping);
        assert_eq!(first.rate, 2.);
        assert_eq!(first.gain, 0.5);
        for t in [7, 8] {
            a.call(&post(t, 5)).unwrap();
        }
        assert!(commands.pop().is_err());
        a.call(&post(9, 5)).unwrap();
        let Cmd::LabSample(next) = commands.pop().unwrap().cmd else { panic!() };
        assert!(!Arc::ptr_eq(&first.samples, &next.samples));
        // The sender's class can be active on several teammates at once.
        for ally in [1, 2] {
            a.call(&Line {
                tick: 10,
                call: Call::Post {
                    ev: "pkg_5#pkg_test".into(),
                    owner: Some(ally),
                    key: None,
                    stop_key: None,
                    at: None,
                },
            })
            .unwrap();
            let Cmd::LabSample(grant) = commands.pop().unwrap().cmd else { panic!() };
            assert_eq!((grant.owner, grant.emitter), (5, ally));
        }
        a.call(&Line {
            tick: 11,
            call: Call::SetSwitch { owner: 1000, group: "physmat".into(), value: "rock".into() },
        })
        .unwrap();
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::SetSwitch { .. }));
        a.call(&Line {
            tick: 11,
            call: Call::Post {
                ev: "pkg_5#pkg_test".into(),
                owner: Some(1000),
                at: Some([0., 1., 2.]),
                key: Some("charge:5".into()),
                stop_key: None,
            },
        })
        .unwrap();
        let Cmd::LabSample(hit) = commands.pop().unwrap().cmd else { panic!() };
        assert!(Arc::ptr_eq(&hit.samples, &bank.samples[&3].0));
        assert!(hit.looping && hit.at == Some([0., 1., 2.]) && hit.owner == 5);
        a.call(&Line {
            tick: 12,
            call: Call::Post {
                ev: "pkg_5#pkg_end".into(),
                owner: None,
                at: None,
                key: None,
                stop_key: Some("charge:5".into()),
            },
        })
        .unwrap();
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::StopKey { key, .. } if Some(key) == hit.key));
        let slot = a.package_cue(13, 5, 2, 0, None).unwrap();
        let Cmd::LabSample(cue) = commands.pop().unwrap().cmd else { panic!() };
        assert!(Arc::ptr_eq(&cue.samples, &bank.samples[&slot].0));
        drop(bank);
        a.call(&post(14, 5)).unwrap();
        assert!(commands.pop().is_err());
        a.bind_packages(0, std::iter::empty());
        assert!(matches!(commands.pop().unwrap().cmd, Cmd::StopLabSample { owner: None }));
    }
}
