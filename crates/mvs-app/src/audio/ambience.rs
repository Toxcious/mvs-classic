//! Camera-relative layers, world emitters and signal-driven cues. This owns
//! playback history for one match, separate from the stage's rollback state.
use super::{Calls, Index, LabMusic, Pov, STAGE_AMBIENCE, STAGE_BANK, V3, weather::Att};
use mvs_audio::package::{Bank, Event, Level, Mix, Pcm16, Settings, Spatial};
use mvs_audio::tape::post::Call;
use mvs_sim::World;
use mvs_stage::audio::{Ambience, Emitter, pcm};
use mvs_stage::logic::Logic;
use std::collections::BTreeMap;
use std::sync::Arc;

const FIRST_OWNER: i32 = 5020;
const MUSIC: &str = "pkg_stage_music";
const GRACE: u32 = 12;

/// The camera looks along -X. Project a source onto its stereo field, retaining
/// the attenuation radius even at a hard pan. UE positions are centimetres.
fn place(pov: &Pov, side: f64, distance: f64) -> V3 {
    let d = distance / (1.0 + side * side).sqrt();
    std::array::from_fn(|i| pov.pos[i] + d * (pov.front[i] + side * pov.right[i]))
}

/// Decode once on the match loader. The catalog has already checked the WAV.
fn sample(bytes: &[u8], end: Option<u32>) -> Option<Pcm16> {
    let (channels, data) = pcm(bytes)?;
    // A looping track never reads beyond its exclusive end.
    let data = match end {
        Some(n) => data.get(..(n as usize).checked_mul(2 * usize::from(channels))?)?,
        None => data,
    };
    Some(if channels == 1 {
        Pcm16::Mono(data.as_chunks::<2>().0.iter().copied().map(i16::from_le_bytes).collect())
    } else {
        Pcm16::Stereo(
            data.as_chunks::<4>()
                .0
                .iter()
                .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
                .collect(),
        )
    })
}

fn sample_event(slot: u16, looping: bool, level: Level, settings: Settings) -> Event {
    Event {
        variants: vec![slot],
        surfaces: BTreeMap::new(),
        avoid_repeat: false,
        chance_percent: 100,
        gain_percent: 100,
        levels: BTreeMap::from([(slot, level)]),
        gain_variation_db: 0.,
        delay_ms: 0,
        settings,
        pitch_cents: 0,
        pitch_variation: 0,
        distance: 0,
        voice: false,
        looping,
    }
}

struct Track {
    owner: i32,
    event: String,
    key: String,
    object: Option<usize>,
    at: Option<V3>,
    active: bool,
    playing: bool,
    next: Option<u32>,
    step: usize,
}

impl Track {
    fn position(&self, source: &Emitter, pov: &Pov, tick: u32, pan: f64) -> V3 {
        if let Some(at) = self.at {
            return at;
        }
        let travel = (pov.pos[1] / 2600.0).clamp(-1.0, 1.0);
        let height = ((pov.pos[2] - 400.0) / 1500.0).clamp(-1.0, 1.0);
        let breeze = (f64::from(tick) / 60.0 * 0.39).sin();
        let curve = |base, [x, y, z]: [f64; 3]| base + x * travel + y * height + z * breeze;
        let attenuation = if source.wide { Att::Wide } else { Att::Near };
        let distance = attenuation.at(curve(source.gain, source.gain_curve));
        place(pov, curve(source.pan + pan, source.pan_curve), distance)
    }

    /// Keep a timed cue on the far side of the current time without playing
    /// skipped events. Seeking over hours of loops takes at most one cycle.
    fn seek(&mut self, source: &Emitter, tick: u32) {
        self.step = 0;
        self.next = source.first_tick;
        self.advance(source, tick);
    }

    /// Keep the scheduled tick as the origin. A late draw can skip pulses but cannot delay the next one.
    fn advance(&mut self, source: &Emitter, tick: u32) {
        let Some(mut time) = self.next.filter(|&t| t <= tick) else { return };
        let period = source.sequence.iter().map(|p| u64::from(p.gap)).sum::<u64>();
        self.next = None;
        if period == 0 {
            return;
        }
        let elapsed = u64::from(tick - time);
        time += u32::try_from(elapsed / period * period).unwrap_or(0);
        for _ in &source.sequence {
            let Some(t) = time.checked_add(source.sequence[self.step].gap) else { return };
            self.step = (self.step + 1) % source.sequence.len();
            if t > tick {
                self.next = Some(t);
                return;
            }
            time = t;
        }
    }

    fn due(&mut self, source: &Emitter, tick: u32) -> Option<f64> {
        let next = self.next.filter(|&n| n <= tick)?;
        let pulse = source.sequence.get(self.step);
        self.advance(source, tick);
        (tick - next < GRACE).then(|| pulse.map_or(0., |p| p.pan))
    }

    fn post_cue(&self, source: &Emitter, pov: &Pov, pan: f64, at: Option<V3>, c: &mut Calls) {
        if source.event.is_some() {
            c.rtpc("cha_locally_controlled", 1.0, self.owner, 0.0);
        }
        let at = at.unwrap_or_else(|| self.position(source, pov, c.tick, pan));
        c.post(&self.event, Some(self.owner), Some(self.key.clone()), None, Some(at));
    }
}

pub(super) struct StageSound {
    pub profile: Ambience,
    pub silent_map: bool,
    music_started: bool,
    bank: Arc<Bank>,
    tracks: Vec<Track>,
    high: Option<u32>,
    pending: Vec<(usize, u32, Option<V3>)>,
}

impl StageSound {
    pub fn selected(world: &World, kept: bool) -> Option<Self> {
        world.data.stage.name.strip_prefix(mvs_stage::CUSTOM_PREFIX)?;
        let p = mvs_stage::package::for_stage(&world.data.stage)?;
        if !p.layout.blank && p.audio == Ambience::default() {
            return None;
        }
        let mut stage = Self::new(p.audio.clone(), p.logic.as_ref(), &p.files, kept, p.layout.blank);
        stage.update(world);
        Some(stage)
    }

    fn new(
        mut profile: Ambience,
        logic: Option<&Logic>,
        files: &BTreeMap<String, Arc<[u8]>>,
        kept: bool,
        blank: bool,
    ) -> Self {
        profile.replace |= blank;
        // A kept level's cues start at their resume offset, including after a Lab checkpoint restore.
        if kept {
            for cue in &mut profile.cues {
                cue.first_tick = cue.resume_tick.or(cue.first_tick);
            }
        }
        let silent_map = profile.music.is_some() || (blank && profile.music_map.is_none());
        let mut bank = Bank::default();
        let mut tracks = Vec::new();
        for (i, source) in profile.sources().enumerate() {
            let layer = i < profile.layers.len();
            let slot = u16::try_from(i).expect("bounded emitter count");
            let owner = FIRST_OWNER + i32::from(slot);
            let event = if let Some(path) = &source.sample {
                let name = format!("pkg_stage_{slot}");
                if let Some(data) = files.get(path).and_then(|b| sample(b, None)) {
                    let gain_db = if source.at.is_some() { source.gain } else { 0. };
                    let level = Level { gain_db, ..Level::default() };
                    let settings = Settings { spatial: Spatial::Fighter, ..Settings::default() };
                    bank.samples.insert(slot, (Arc::new(data), path.clone()));
                    bank.events.insert(name.clone(), vec![sample_event(slot, layer, level, settings)]);
                }
                format!("pkg_{STAGE_BANK}#{name}")
            } else {
                source.event.clone().unwrap_or_default()
            };
            let object = source.object.as_deref().and_then(|name| logic?.index(name));
            // A sample loop replaces another loop on the same bank and key.
            // Moving layers can also stop independently. A replay seek keeps
            // the beds, but stops any pending or long-running feedback.
            let key = if !layer && (source.signal.is_some() || source.sample.is_some()) {
                format!("stageCue:{owner}")
            } else if object.is_some() || source.sample.is_some() {
                format!("{STAGE_AMBIENCE}:{owner}")
            } else {
                STAGE_AMBIENCE.into()
            };
            tracks.push(Track {
                owner,
                event,
                key,
                object,
                at: source.at,
                active: object.is_none(),
                playing: kept && layer && source.sample.is_none(),
                next: source.first_tick,
                step: 0,
            });
        }
        if let Some(m) = &profile.music
            && let Some(data) = files.get(&m.sample).and_then(|b| sample(b, m.loop_end))
        {
            let slot = u16::try_from(tracks.len()).expect("bounded emitter count");
            let level = Level { gain_db: m.gain, loop_start: m.loop_start.unwrap_or(0), ..Level::default() };
            let settings = Settings { mix: Some(Mix::Music), ..Settings::default() };
            bank.samples.insert(slot, (Arc::new(data), m.sample.clone()));
            bank.events.insert(MUSIC.into(), vec![sample_event(slot, m.looping, level, settings)]);
        }
        Self {
            profile,
            silent_map,
            music_started: false,
            bank: Arc::new(bank),
            tracks,
            high: None,
            pending: Vec::new(),
        }
    }

    pub fn bind(&self, audio: &mut mvs_audio::Audio) {
        if !self.bank.is_empty() {
            audio.attach_bank(STAGE_BANK, &self.bank);
        }
    }

    /// A roster change keeps playing voices. Carry only the posts the
    /// sound engine kept, never a pending one-shot from the previous world.
    pub fn carry(&self, flow: &mut LabMusic) {
        flow.stage_music_started = self.music_started;
        flow.stage_layers = self.tracks[..self.profile.layers.len()].iter().map(|t| t.playing).collect();
    }

    pub fn resume(&mut self, flow: &LabMusic) {
        self.music_started = flow.stage_music_started;
        for (track, &playing) in self.tracks.iter_mut().zip(&flow.stage_layers) {
            track.playing = playing;
        }
    }

    /// Map cover stops one exact key, unlike the reset that keeps a group.
    pub fn cover(&self, c: &mut Calls, fade: f64) {
        if self.music_started {
            c.push(Call::StopKey { key: format!("{STAGE_AMBIENCE}:music"), fade, curve: None });
        }
        for track in &self.tracks {
            if track.key != STAGE_AMBIENCE {
                c.push(Call::StopKey { key: track.key.clone(), fade, curve: None });
            }
        }
    }

    pub fn seek(&mut self, world: &World) {
        let tick = u32::try_from(world.flow.tick).unwrap_or(0);
        self.pending.clear();
        self.high = Some(tick);
        for (track, source) in self.tracks.iter_mut().zip(self.profile.sources()) {
            track.seek(source, tick);
        }
        self.update(world);
    }

    /// A frame can cover multiple ticks. Keep each cue's position at the tick
    /// of the signal, while layers follow the most recent restored transforms.
    pub fn update(&mut self, world: &World) {
        let Some(logic) = world.stage_logic() else { return };
        let tick = u32::try_from(world.flow.tick).unwrap_or(0);
        self.update_logic(logic, tick);
    }

    fn update_logic(&mut self, logic: &mvs_sim::world::stage_logic::StageLogic, tick: u32) {
        let fresh = self.high.is_none_or(|t| t < tick);
        if fresh {
            self.high = Some(tick);
        }
        for (i, (track, source)) in self.tracks.iter_mut().zip(self.profile.sources()).enumerate() {
            if let Some(index) = track.object {
                let Some(state) = logic.objects.get(index) else { continue };
                track.active = state.active;
                track.at = source.at.map(|[x, y, z]| [x, y - f64::from(state.x), z + f64::from(state.y)]);
            }
            if fresh && let Some(signal) = source.signal {
                for &s in &logic.signals {
                    if s == signal && self.pending.len() < 64 {
                        self.pending.push((i, tick, track.at));
                    }
                }
            }
        }
    }

    pub fn frame(&mut self, pov: &Pov, known: &Index, quiet: bool, c: &mut Calls) {
        // Post after binding the stage bank. Seeks and kept-level Lab
        // roster changes leave the song running on its original clock.
        if self.profile.music.is_some() && !self.music_started {
            c.post(MUSIC, Some(STAGE_BANK), Some(format!("{STAGE_AMBIENCE}:music")), None, None);
            self.music_started = true;
        }
        let front = pov.front.map(|v| -v);
        let n = self.profile.layers.len();
        let ready = |source: &Emitter| source.event.as_deref().is_none_or(|ev| known.has(ev));
        for (track, source) in self.tracks[..n].iter_mut().zip(&self.profile.layers) {
            if !ready(source) {
                continue;
            }
            if !track.active {
                if track.playing {
                    c.push(Call::StopKey { key: track.key.clone(), fade: 0.03, curve: None });
                    track.playing = false;
                }
                continue;
            }
            c.emitter(track.owner, track.position(source, pov, c.tick, 0.), front);
            if !track.playing {
                c.post(&track.event, Some(track.owner), Some(track.key.clone()), None, None);
                track.playing = true;
            }
        }
        for (track, source) in self.tracks[n..].iter_mut().zip(&self.profile.cues) {
            if let Some(pan) = track.due(source, c.tick)
                && (!source.quiet_only || quiet)
                && ready(source)
                && track.active
            {
                track.post_cue(source, pov, pan, None, c);
            }
        }
        for (index, tick, at) in self.pending.drain(..) {
            let source = &self.profile.cues[index - n];
            if c.tick.saturating_sub(tick) < GRACE && (!source.quiet_only || quiet) && ready(source) {
                self.tracks[index].post_cue(source, pov, 0., at, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_stage::audio::{CUES, LOOPS};

    fn bridge(kept: bool) -> StageSound {
        let p = mvs_stage::package::included();
        StageSound::new(p.audio.clone(), p.logic.as_ref(), &p.files, kept, false)
    }

    fn calls(stage: &mut StageSound, events: &[&str], tick: u32, quiet: bool) -> Vec<super::super::Line> {
        let known = Index::new(events.iter().map(|s| (*s).to_owned()));
        let mut lines = Vec::new();
        let pov = Pov { pos: [9000., 0., 800.], right: [0., -1., 0.], up: [0., 0., 1.], front: [-1., 0., 0.] };
        stage.frame(&pov, &known, quiet, &mut Calls { tick, out: &mut lines });
        lines
    }

    fn posts(stage: &mut StageSound, events: &[&str], tick: u32, quiet: bool) -> Vec<String> {
        calls(stage, events, tick, quiet)
            .into_iter()
            .filter_map(|line| match line.call {
                Call::Post { ev, key, .. } => {
                    assert_eq!(key.as_deref(), Some(STAGE_AMBIENCE));
                    Some(ev)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn beds_start_once_and_survive_a_lab_reset() {
        let mut v = bridge(false);
        assert!(v.profile.replace);
        assert_eq!(v.profile.music_map.as_deref(), Some("mus_map_lionwatch"));
        assert_eq!(posts(&mut v, LOOPS, 0, true), &LOOPS[..4]);
        assert!(posts(&mut v, LOOPS, 1, true).is_empty());
        assert!(posts(&mut bridge(true), LOOPS, 0, true).is_empty());
        assert_eq!(posts(&mut bridge(false), &[LOOPS[2]], 0, true), [LOOPS[2]]);
    }

    #[test]
    fn bridge_layer_positions_follow_the_original_attenuation_curves() {
        let mut v = bridge(false);
        let lines = calls(&mut v, LOOPS, 0, true);
        let positions: Vec<_> = lines
            .into_iter()
            .filter_map(|line| match line.call {
                Call::SetEmitter { owner, pos, .. } => Some((owner, pos)),
                _ => None,
            })
            .collect();
        let height = 400. / 1500.;
        let expected = [
            (0.12, Att::Wide.at(-8.)),
            (-0.46, Att::Wide.at(-13. - 2. * height)),
            (0., Att::Near.at(-5. + 2. * height)),
            (0.53, Att::Near.at(-2.)),
        ];
        assert_eq!(positions.len(), 4);
        for ((owner, pos), (index, (pan, dist))) in positions.iter().zip((5020..).zip(expected)) {
            assert_eq!(*owner, index);
            let d = dist / (1.0_f64 + pan * pan).sqrt();
            assert_eq!(*pos, [9000. - d, -pan * d, 800.]);
        }
    }

    #[test]
    fn chimes_skip_busy_or_missed_cues_and_never_repeat_on_rewind() {
        let mut v = bridge(false);
        posts(&mut v, CUES, 0, true);
        assert_eq!(posts(&mut v, CUES, 124, true), [CUES[0]]);
        for (tick, quiet) in [(118, true), (124, true), (1559, false), (1560, true), (4000, true)] {
            assert!(posts(&mut v, CUES, tick, quiet).is_empty());
        }
        let cue = &mut v.tracks[4];
        cue.seek(&v.profile.cues[0], 24);
        assert_eq!(posts(&mut v, CUES, 124, true), [CUES[0]]);
        let mut kept = bridge(true);
        kept.tracks[4].seek(&kept.profile.cues[0], 24);
        assert!(posts(&mut kept, CUES, 124, true).is_empty());
        assert_eq!(posts(&mut kept, CUES, 1510, true), [CUES[0]]);
    }

    #[test]
    fn timed_cues_keep_their_phase_between_draws_and_after_seeking() {
        let mut v = bridge(false);
        let source = &mut v.profile.cues[0];
        source.first_tick = Some(60);
        source.sequence.truncate(2);
        for pulse in &mut source.sequence {
            pulse.gap = 7;
        }
        let cue = &mut v.tracks[4];
        cue.seek(source, 0);
        let heard: Vec<_> = (0..=88).step_by(2).filter(|&t| cue.due(source, t).is_some()).collect();
        assert_eq!(heard, [60, 68, 74, 82, 88]);
        let missed = 100_000;
        assert!(cue.due(source, missed).is_none());
        let next = (cue.next, cue.step);
        cue.seek(source, missed);
        assert_eq!((cue.next, cue.step), next);
        assert!(cue.due(source, missed).is_none());
    }

    #[test]
    fn music_replaces_the_map_and_stops_under_the_cover() {
        let profile =
            Ambience::read(br#"{"music":{"sample":"music.wav","gain":-4,"loop_start":1,"loop_end":2}}"#).unwrap();
        let wav: Arc<[u8]> = Arc::from(
            b"RIFF\x2a\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\x00\x77\x01\0\x02\0\x10\0data\x06\0\0\0\x08\x01\x02\x03\x04\x05"
                .as_slice(),
        );
        let files = BTreeMap::from([("music.wav".into(), wav)]);
        profile.validate_samples(&files).unwrap();
        let mut stage = StageSound::new(profile, None, &files, false, false);
        assert!(stage.silent_map);
        assert!(!stage.profile.replace);
        let event = &stage.bank.events[MUSIC][0];
        assert!(event.looping);
        assert_eq!(event.settings.mix, Some(Mix::Music));
        assert_eq!(event.settings.spatial, Spatial::None);
        assert_eq!(event.levels[&0].loop_start, 1);
        assert_eq!(event.levels[&0].gain_db, -4.);
        assert_eq!(*stage.bank.samples[&0].0, Pcm16::Mono(Box::new([264, 770])));
        let posted = calls(&mut stage, &[], 0, true);
        let Call::Post { ev, owner: Some(STAGE_BANK), key: Some(key), .. } = &posted[0].call else { panic!() };
        assert_eq!(ev, MUSIC);
        assert_eq!(mvs_audio::Key::new(key).under, mvs_audio::Key::group(STAGE_AMBIENCE));
        assert!(calls(&mut stage, &[], 1, true).is_empty());
        let mut flow = LabMusic::default();
        stage.carry(&mut flow);
        let mut restart = StageSound::new(stage.profile.clone(), None, &files, true, false);
        restart.resume(&flow);
        assert!(calls(&mut restart, &[], 0, true).is_empty());
        let mut lines = Vec::new();
        stage.cover(&mut Calls { tick: 2, out: &mut lines }, 0.1);
        assert!(matches!(&lines[0].call, Call::StopKey { key: k, .. } if k == key));

        let mut blank = StageSound::new(Ambience::default(), None, &BTreeMap::new(), false, true);
        assert!(blank.silent_map && blank.profile.replace);
        assert!(calls(&mut blank, LOOPS, 0, true).is_empty());
        assert!(!bridge(false).silent_map);
    }

    /// Optional local check against the imported mix. MVS_STAGE_MUSIC_TEST
    /// points at a stage folder. Its first six seconds of music should be
    /// audible. MVS_STAGE_MUSIC_WAV can name a new file to hear the result.
    #[test]
    fn replay_stage_music_through_the_imported_mix() {
        use mvs_audio::{Audio, Backend, QUANTUM, RATE, tape::post::Line};
        use mvs_stage::package;
        use std::{env, path::PathBuf};

        let Some(folder) = env::var_os("MVS_STAGE_MUSIC_TEST").map(PathBuf::from) else {
            eprintln!("skip: set MVS_STAGE_MUSIC_TEST to a stage folder with music");
            return;
        };
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("skip: no store for the imported mix");
            return;
        };
        let p = package::load(&folder).expect("a stage package");
        let layout = package::replay(&folder, &p.map, &p.digest, &p.layout.base).unwrap();
        drop(p);
        let stage = package::for_layout(&layout).expect("the replay package");
        let mut profile = stage.audio.clone();
        assert!(profile.music.is_some(), "the stage needs a music sample");
        // Isolate only this package's song. Neither imported events nor a
        // looping ambience should mask a broken or misrouted track.
        profile.layers.clear();
        profile.cues.clear();
        let mut audio = Audio::new(Arc::new(store), Backend::Offline).unwrap();
        let line = |call| Line { tick: 0, call };
        audio.call(&line(Call::Resume)).unwrap();
        let volume = |name: &str, value| line(Call::SetRtpc { name: name.into(), value, owner: -1, interp_ms: 0. });
        audio.call(&volume("menu_slider_master", 1.)).unwrap();
        let mut peaks = [0.; 3];
        for (i, gain) in [1., 0., 1.].into_iter().enumerate() {
            // Restart each time so short tracks and non-looping songs
            // contribute exactly the same part at each setting.
            audio.bind_packages(0, std::iter::empty());
            audio.call(&volume(super::super::MUSIC_SLIDER, gain)).unwrap();
            audio.pump(0, 2 * RATE as usize / QUANTUM * QUANTUM);
            audio.take_output();
            let mut sound = StageSound::new(profile.clone(), None, &stage.files, false, layout.blank);
            sound.bind(&mut audio);
            assert!(sound.silent_map);
            for call in calls(&mut sound, &[], 0, true) {
                audio.call(&call).unwrap();
            }
            audio.pump(0, 6 * RATE as usize);
            let out = audio.take_output();
            peaks[i] = out.iter().map(|s| s.abs()).fold(0., f32::max);
            if i == 0
                && let Some(path) = env::var_os("MVS_STAGE_MUSIC_WAV").map(PathBuf::from)
            {
                assert!(!path.exists(), "choose a new path for the local mix");
                mvs_audio::out::write_wav(&path, RATE, 2, &out).unwrap();
            }
        }
        let [on, muted, restored] = peaks;
        eprintln!("{} music peaks on {on}, muted {muted}, restored {restored}", stage.name);
        assert!(on > 1e-5 && restored > 1e-5 && muted < on * 0.001);
    }

    #[test]
    fn sample_loops_have_independent_keys_and_only_the_loops_survive_a_seek() {
        let profile = Ambience::read(
            br#"{
                "layers":[{"sample":"air.wav"},{"sample":"rail.wav"}],
                "cues":[{"sample":"bell.wav","first_tick":0}]
            }"#,
        )
        .unwrap();
        let wav: Arc<[u8]> = Arc::from(
            b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\x00\x77\x01\0\x02\0\x10\0data\x02\0\0\0\x08\x01"
                .as_slice(),
        );
        let files = profile.samples().map(|name| (name.into(), wav.clone())).collect();
        profile.validate_samples(&files).unwrap();
        let mut s = StageSound::new(profile, None, &files, false, false);
        assert_eq!(s.bank.samples.len(), 3);
        let keys: Vec<_> = calls(&mut s, &[], 0, true)
            .into_iter()
            .filter_map(|line| match line.call {
                Call::Post { key, .. } => key,
                _ => None,
            })
            .collect();
        assert_eq!(keys.len(), 3);
        assert_ne!(keys[0], keys[1]);
        let keep = mvs_audio::Key::group(STAGE_AMBIENCE);
        assert_eq!(mvs_audio::Key::new(&keys[0]).under, keep);
        assert_eq!(mvs_audio::Key::new(&keys[1]).under, keep);
        assert_ne!(mvs_audio::Key::new(&keys[2]).under, keep);
        let mut flow = LabMusic::default();
        s.carry(&mut flow);
        let mut restart = StageSound::new(s.profile.clone(), None, &files, true, false);
        restart.resume(&flow);
        let posts: Vec<_> = calls(&mut restart, &[], 0, true)
            .into_iter()
            .filter_map(|line| match line.call {
                Call::Post { key, .. } => key,
                _ => None,
            })
            .collect();
        assert_eq!(posts, keys[2..]);
        let mut lines = Vec::new();
        s.cover(&mut Calls { tick: 1, out: &mut lines }, 0.1);
        assert_eq!(lines.len(), 3);
        for (line, posted) in lines.into_iter().zip(keys) {
            assert!(matches!(line.call, Call::StopKey { key, .. } if key == posted));
        }
    }

    #[test]
    fn moving_emitters_track_restored_positions_but_only_signal_once_per_event() {
        use mvs_sim::world::stage_logic::{ObjectState, StageLogic};
        let profile = Ambience::read(
            br#"{
           "layers":[{"event":"amb_map_m011_bed_wind","at":[0,0,50],"object":"lift"}],
           "cues":[{"event":"sfx_cha_c021_thunderclap_hit","at":[0,0,10],"object":"lift","signal":1}]
        }"#,
        )
        .unwrap();
        let logic: Logic = serde_json::from_str(r#"{"objects":[{"name":"lift"}]}"#).unwrap();
        let mut s = StageSound::new(profile, Some(&logic), &BTreeMap::new(), false, false);
        let mut state = StageLogic::default();
        state.objects.push(ObjectState::default());
        state.objects[0].active = true;
        state.objects[0].x = 70;
        state.objects[0].y = 23;
        state.signals.push(1);
        s.update_logic(&state, 3);
        state.objects[0].x = 80;
        s.update_logic(&state, 3);
        let events = [LOOPS[2], CUES[1]];
        let lines = calls(&mut s, &events, 3, true);
        assert_eq!(lines.iter().filter(|l| matches!(l.call, Call::Post { .. })).count(), 2);
        assert!(lines.iter().any(|l| matches!(l.call, Call::SetEmitter {pos, ..} if pos == [0., -80., 73.])));
        assert!(lines.iter().any(|l| matches!(l.call, Call::Post {at:Some(pos), ..} if pos == [0., -70., 33.])));
        state.objects[0].active = false;
        s.update_logic(&state, 2);
        let lines = calls(&mut s, &events, 2, true);
        assert!(matches!(lines.as_slice(), [super::super::Line { call: Call::StopKey { .. }, .. }]));
    }
}
