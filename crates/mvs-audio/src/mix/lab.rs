//! Package PCM voices use the native listener, speaker panner and bus tree.
//! The fixed pool returns retired sample references to the game thread.
use super::bus::{Buses, MAX_DEPTH, db_lin};
use crate::{
    Emitter, Garbage, Key, Listener, Note, RATE,
    ctl::{
        Ctl,
        curves::{interp, stop_transition},
        pan::{PAN_DIRS, att_curve, att_lin, speaker_volumes},
        voice::bus_under,
    },
    package::{AuxSend, BUSES, Mix, Play, Response},
};
use mvs_data::sound::{Att, Curve, Id};

#[cfg(test)]
mod comparison;
mod space;

type Notes = rtrb::Producer<Note>;

impl Play {
    fn route(&self) -> usize {
        self.settings.mix.map_or_else(|| usize::from(self.voice), |m| m as usize)
    }

    fn paused(&self, ctl: &Ctl) -> bool {
        // A replay seek or review holds fighter cues. Music keeps its own clock.
        ctl.package_paused[self.route()] || (ctl.package_hold && self.settings.mix != Some(Mix::Music))
    }

    pub(super) fn bus(&self) -> Id {
        BUSES[self.route()]
    }

    pub(super) fn aux(&self) -> Option<Id> {
        (self.settings.send != AuxSend::None).then_some(if self.voice { 4_083_448_956 } else { 1_101_599_670 })
    }

    // The local-player switch is read at the post, before a pooled object is reused.
    pub(super) fn route_send(&self, ctl: &Ctl) -> [f32; 2] {
        let local = ctl.syncs.rtpc(202_583_649, crate::GameObj(self.emitter)).clamp(0., 1.) as f32;
        match self.settings.send {
            AuxSend::None => [1., 0.],
            AuxSend::Opponent => [local, 1. - local],
            AuxSend::AddOpponent => [1., 1. - local],
            AuxSend::Both => [1., 1.],
        }
    }

    // Gain curves in the sound banks store linear gain less one. Volume
    // enters the dynamics window, while make-up gain does not.
    fn response(&self, ctl: &Ctl) -> (f32, f64, f64) {
        let read = |id| ctl.syncs.rtpc(id, crate::GameObj(self.emitter));
        let unit = |id| read(id).clamp(0., 1.);
        let mut gain = 1.;
        let mut rate = 1.;
        let mut volume = 0.;
        for &r in self.settings.responses.iter().flatten() {
            gain *= match r {
                Response::Tutorial => 1. - 0.6451866 * unit(3_140_112_985),
                Response::Polymorph => 1. - 0.99998415 * unit(3_521_290_776),
                Response::Opponent => {
                    let g = 1. - 0.6018928 * (1. - unit(202_583_649));
                    volume = 20. * crate::math::log10(g);
                    g
                }
                Response::OpponentFoley => 1. - 0.74881136 * (1. - unit(202_583_649)),
                Response::Charge => {
                    let charge = unit(4_237_805_226);
                    rate = crate::math::pow(2., charge / 12.);
                    1. + 0.36904266 * charge
                }
                Response::Impact => 1. + 0.20567177 * unit(1_566_291_291),
                Response::Landing => {
                    let v = unit(2_499_402_453);
                    if v <= 0.25059 {
                        1. + 0.028196407 * v / 0.25059
                    } else {
                        interp(Curve::Linear, (v - 0.25059) / 0.74941, 1.028196407, 1.36904266)
                    }
                }
                Response::Duck => {
                    interp(Curve::Log1, ((read(3_736_750_038) + 12.) / 12.).clamp(0., 1.), 1., 1. - 0.49881276)
                }
            }
        }
        (gain as f32, rate, volume)
    }

    // As in ctl::voice, Volume and MakeUpGain belong on the voices.
    // BusVolume is already applied to the summed bus by Buses::run.
    fn slider_gain(&self, ctl: &Ctl) -> f32 {
        let mut bus = self.bus();
        let mut db = 0.;
        for _ in 0..MAX_DEPTH {
            let Some(b) = ctl.init.buses.get(&bus) else { break };
            db += ctl.syncs.rtpc_of(&b.rtpc, crate::GameObj(self.emitter)).0;
            let Some(parent) = b.parent else { break };
            bus = parent;
        }
        db_lin(db) as f32
    }
}

struct Voice {
    space: space::Space,
    play: Play,
    sends: [f32; 2],
    distance: [f32; 2],
    rate: f64,
    order: u64,
    paused: bool,
    pos: f64,
    gains: [f32; 2],
    fade: Option<Fade>,
}

struct Fade {
    start: f32,
    left: u32,
    total: u32,
    curve: Curve,
}

impl Fade {
    fn gain(&self) -> f32 {
        let t = f64::from(self.total - self.left) / f64::from(self.total);
        interp(self.curve, t, f64::from(self.start), 0.) as f32
    }
}

#[derive(Default)]
pub(super) struct Voices([Option<Voice>; 32], u64);

fn retire(slot: &mut Option<Voice>, notes: &mut Notes) {
    if let Some(v) = slot.take() {
        let _ = notes.push(Note::Free(Garbage::LabSample(v.play.samples)));
    }
}

impl Voice {
    fn fade(&mut self, seconds: f64, curve: Option<Curve>) {
        let (duration, shape) = stop_transition(curve, seconds);
        let curve = shape.unwrap_or(Curve::Linear);
        let total = if self.paused { 0 } else { (duration * f64::from(RATE)).round() as u32 };
        // A short match-end stop must win over a long authored fade.
        if self.fade.as_ref().is_some_and(|f| f.left <= total) {
            return;
        }
        let start = self.fade.as_ref().map_or(1., Fade::gain);
        self.fade = Some(Fade { left: total, total, curve, start });
    }

    fn place(&mut self, listener: Option<Listener>, emitter: Option<Emitter>, att: Option<&Att>) {
        let profile = self.play.settings.mix.is_some() || self.play.settings.spatial.attenuation().is_some();
        let mono = matches!(self.play.samples.as_ref(), crate::package::Pcm16::Mono(_));
        self.gains = [self.play.gain * if profile && mono { std::f32::consts::FRAC_1_SQRT_2 } else { 1. }; 2];
        self.distance = [1.; 2];
        if self.play.distance == 0 && self.play.settings.spatial.attenuation().is_none() {
            return;
        }
        let fixed = self.play.at.map(|pos| Emitter { pos, front: [1., 0., 0.], top: [0., 0., 1.] });
        let (Some(lis), Some(em)) = (listener, fixed.or(emitter)) else { return };
        let [x, y, z] = std::array::from_fn(|i| em.pos[i] - lis.pos[i]);
        let dist = mvs_math::hypot::hypot3(x, y, z);
        let attenuation = if self.play.distance != 0 {
            (1. - dist / f64::from(self.play.distance)).clamp(0., 1.)
        } else {
            self.distance = [att_lin(att, 0, dist) as f32, att_lin(att, 2, dist) as f32];
            1.
        };
        let project = |v: [f64; 3]| x * v[0] + y * v[1] + z * v[2];
        let flat = mvs_math::hypot::hypot2(project(lis.right), project(lis.front));
        let param = |i| (att_curve(att, i, flat).unwrap_or(0.) / 100.).clamp(0., 1.);
        let mut pan = [[0.; 2]];
        speaker_volumes(&lis, &em, PAN_DIRS[1], param(5), param(6), &mut pan);
        self.gains = pan[0].map(|p| self.play.gain * (p * attenuation) as f32);
    }

    // True when the voice ends in this block. A pitched loop can overshoot
    // both ends of a one-frame sample in a single output frame.
    fn render(&mut self, out: &mut [impl AsMut<[f32]>]) -> bool {
        if self.paused {
            return self.fade.as_ref().is_some_and(|f| f.left == 0);
        }
        let data = &self.play.samples;
        let wraps = self.play.looping || self.play.repeat_frames.is_some();
        let start = (self.play.level.loop_start as usize).min(data.len() - 1);
        let (l, r) = out.split_at_mut(1);
        for (x, y) in l[0].as_mut().iter_mut().zip(r[0].as_mut()) {
            if self.play.delay_frames > 0 {
                if self.fade.is_some() {
                    return true;
                }
                self.play.delay_frames -= 1;
                continue;
            }
            let gain = if let Some(f) = &mut self.fade {
                if f.left == 0 {
                    return true;
                }
                let gain = f.gain();
                f.left -= 1;
                gain
            } else {
                1.
            };
            let i = self.pos as usize;
            let a = data.frame(i);
            let b = if i + 1 < data.len() {
                data.frame(i + 1)
            } else if wraps {
                data.frame(start)
            } else {
                // A pitched one-shot interpolates its last frame towards silence.
                [0.; 2]
            };
            let fraction = (self.pos - i as f64) as f32;
            let sample = |c: usize| a[c] + (b[c] - a[c]) * fraction;
            *x += sample(0) * gain;
            *y += sample(1) * gain;
            // Count output frames so pitch cannot extend the safety limit.
            if let Some(left) = &mut self.play.repeat_frames {
                *left = left.saturating_sub(1);
                if *left == 0 {
                    return true;
                }
            }
            self.pos += self.rate;
            if self.pos >= data.len() as f64 {
                if !wraps {
                    return true;
                }
                self.pos = start as f64 + (self.pos - data.len() as f64) % (data.len() - start) as f64;
            }
        }
        self.fade.as_ref().is_some_and(|f| f.left == 0)
    }
}

impl Voices {
    pub(super) fn start(&mut self, play: Play, notes: &mut Notes) {
        self.start_routed(play, [1., 0.], notes);
    }
    pub(super) fn start_routed(&mut self, play: Play, sends: [f32; 2], notes: &mut Notes) {
        // A restart replaces the old loop even when the previous stop is
        // still fading. An unrelated player's layer stays in its own slot.
        if play.looping {
            for slot in &mut self.0 {
                if slot.as_ref().is_some_and(|v| v.play.looping && v.play.owner == play.owner && v.play.key == play.key)
                {
                    retire(slot, notes);
                }
            }
        }
        // A limit belongs to the posting package and emitter. Keep unrelated
        // packages and other fighters with the same group number independent.
        if let Some(limit) = play.level.limit {
            let mut active = 0;
            let mut oldest = None;
            for (index, v) in self.0.iter().enumerate() {
                let Some(v) = v else { continue };
                if v.play.owner == play.owner
                    && (limit.shared || v.play.emitter == play.emitter)
                    && v.play.level.limit.is_some_and(|l| l.group == limit.group)
                    && v.fade.is_none()
                {
                    active += 1;
                    if oldest.is_none_or(|(o, _)| v.order < o) {
                        oldest = Some((v.order, index));
                    }
                }
            }
            if active >= limit.count
                && let Some((_, index)) = oldest
            {
                if limit.keep_first {
                    let _ = notes.push(Note::Free(Garbage::LabSample(play.samples)));
                    return;
                }
                retire(&mut self.0[index], notes);
            }
        }
        let Some(slot) = self.0.iter_mut().find(|s| s.is_none() && !play.samples.is_empty()) else {
            let _ = notes.push(Note::Free(Garbage::LabSample(play.samples)));
            return;
        };
        self.1 = self.1.wrapping_add(1);
        *slot = Some(Voice {
            space: space::Space::default(),
            order: self.1,
            rate: play.rate,
            sends,
            distance: [1.; 2],
            gains: [play.gain; 2],
            play,
            pos: 0.,
            fade: None,
            paused: false,
        });
    }

    pub(super) fn release(&mut self, key: Key, fade: f64, curve: Option<Curve>) {
        for v in self.0.iter_mut().flatten().filter(|v| v.play.key == Some(key)) {
            v.fade(fade, curve);
        }
    }

    pub(super) fn stop_event(&mut self, owner: i32, emitter: i32, event: u64, fade_ms: u16) {
        for v in self.0.iter_mut().flatten() {
            if v.play.owner == owner && v.play.emitter == emitter && v.play.event == Some(event) {
                v.fade(f64::from(fade_ms) / 1000., Some(Curve::Linear));
            }
        }
    }

    pub(super) fn stop_all(&mut self, keep: Option<u64>, fade: f64) {
        for v in self.0.iter_mut().flatten() {
            if let (Some(k), Some(group)) = (v.play.key, keep)
                && (k.id == group || k.under == group)
            {
                continue;
            }
            v.fade(fade, None);
        }
    }

    pub(super) fn stop(&mut self, owner: Option<i32>, notes: &mut Notes) {
        for slot in &mut self.0 {
            if owner.is_none_or(|id| slot.as_ref().is_some_and(|v| v.play.emitter == id)) {
                retire(slot, notes);
            }
        }
    }

    pub(super) fn peak(&self, ctl: &Ctl) -> Option<f64> {
        self.0
            .iter()
            .flatten()
            .filter(|v| {
                v.play.level.points > 0
                    && v.play.gain > 0.
                    && v.fade.as_ref().is_none_or(|f| f.left > 0)
                    && v.play.delay_frames == 0
                    && !v.play.voice
                    && !v.play.paused(ctl)
                    && !bus_under(ctl, Some(v.play.bus()), &ctl.muted)
            })
            .map(|v| v.play.level.peak(v.pos as f32) + v.play.response(ctl).2)
            .reduce(f64::max)
    }
    pub(super) fn place(&mut self, ctl: &Ctl) {
        for v in self.0.iter_mut().flatten() {
            v.paused = v.play.paused(ctl);
            if !ctl.muted.is_empty() && bus_under(ctl, Some(v.play.bus()), &ctl.muted) {
                v.gains = [0.; 2];
            } else {
                let att = v.play.settings.spatial.attenuation().and_then(|id| ctl.init.atts.get(&id));
                v.space.place(&v.play, ctl);
                v.place(ctl.listener, ctl.emitters.get(&v.play.emitter).copied(), att);
                let (gain, rate, _) = v.play.response(ctl);
                let slider = v.play.slider_gain(ctl) * gain;
                v.rate = v.play.rate * rate;
                v.gains = v.gains.map(|v| v * slider);
            }
        }
    }

    pub(super) fn mix(&mut self, now: u64, buses: &mut Buses, notes: &mut Notes) {
        for slot in &mut self.0 {
            let Some(v) = slot else { continue };
            // A missing bus must never bypass the user's voice or effects mute.
            let Some(bus) = buses.index(v.play.bus()) else {
                retire(slot, notes);
                continue;
            };
            let mut signal = [[0.; crate::QUANTUM]; 2];
            let ended = v.render(&mut signal);
            if !v.paused {
                v.space.filter(&v.play.level, now, buses, bus, &mut signal);
            }
            // Both the dry signal and its room sends follow the speaker
            // gains. A mute also silences any tail from the filter history.
            if v.play.settings.spatial.attenuation().is_some() && v.gains != [0.; 2] {
                v.space.pan(now, v.gains, &mut signal);
            } else {
                v.space.reset_pan();
                for (ch, gain) in signal.iter_mut().zip(v.gains) {
                    for sample in ch {
                        *sample *= gain;
                    }
                }
            }
            let dry = (Some(bus), v.sends[0] * v.distance[0]);
            let aux = (v.play.aux().and_then(|b| buses.index(b)), v.sends[1] * v.distance[1]);
            let room = v.space.sends.iter().flatten().map(|&(id, scale)| (buses.index(id), scale));
            let mut routes = [dry, aux, (None, 0.), (None, 0.), (None, 0.), (None, 0.)];
            for (target, route) in routes[2..].iter_mut().zip(room) {
                *target = route;
            }
            for (target, scale) in routes {
                if let Some(target) = target
                    && scale != 0.
                {
                    for (ch, source) in buses.list[target].input.ch.iter_mut().zip(&signal) {
                        for (out, &x) in ch.iter_mut().zip(source) {
                            *out += x * scale;
                        }
                    }
                }
            }
            if ended {
                retire(slot, notes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Pcm16;
    use mvs_data::sound::{Bus, InitBank};
    use std::sync::Arc;

    const EFFECTS: Id = BUSES[0];
    const VOICE: Id = BUSES[1];

    fn buses() -> Buses {
        let mut init = InitBank::default();
        for id in [EFFECTS, VOICE] {
            init.buses.insert(id, Bus::default());
        }
        Buses::new(&init)
    }

    fn sample(owner: i32) -> Play {
        Play {
            samples: Arc::new(Pcm16::Stereo(Box::new([[16384, -16384]; 3]))),
            gain: 0.25,
            rate: 1.,
            owner,
            emitter: owner,
            event: None,
            repeat_frames: None,
            key: None,
            at: None,
            voice: false,
            delay_frames: 0,
            settings: Default::default(),
            level: Default::default(),
            distance: 0,
            looping: false,
        }
    }

    #[test]
    fn stage_music_uses_the_music_slider_and_loops_after_an_intro() {
        use crate::{Cmd, GameObj, QUANTUM, RtpcMirror, mix::Mixer};
        use mvs_data::sound::{Pt, Rtpc, Scaling, short_id};

        // The imported music bus inherits the menu_slider_mus MakeUpGain curve from its parent.
        let mut init = InitBank::default();
        let slider = short_id("menu_slider_mus");
        let parent = 2_086_042_571;
        let curve = Rtpc {
            id: slider,
            param: 7,
            scaling: Scaling::Db,
            accum: None,
            pts: vec![Pt { x: 0., y: -1., curve: Curve::Linear }, Pt { x: 1., y: 0., curve: Curve::Linear }],
        };
        init.buses.insert(2_054_245_787, Bus { parent: Some(parent), ..Bus::default() });
        init.buses.insert(parent, Bus { rtpc: vec![curve], ..Bus::default() });
        init.rtpc_defaults.insert(slider, 1.);
        let init = Arc::new(init);
        let (mut audio, commands) = crate::tests::bare(Default::default());
        let stage = Arc::new(crate::package::Bank::default());
        audio.attach_bank(5100, &stage);
        let (notes, _rx) = rtrb::RingBuffer::new(32);
        let mut mixer = Mixer::new(init.clone(), commands, notes, Arc::new(RtpcMirror::new(&init)), 2);
        let key = Key::new("stageAmbience:music");
        let mut play = sample(5100);
        play.samples = Arc::new(Pcm16::Stereo(Box::new([[8192, 0], [16384, -16384], [0, -8192]])));
        play.key = Some(key);
        play.looping = true;
        play.level.loop_start = 1;
        play.settings.mix = Some(Mix::Music);
        mixer.take(Cmd::LabSample(play));
        let mut out = [0.; 4 * QUANTUM];
        mixer.render(&mut out);
        assert_eq!(&out[..8], &[0.0625, 0., 0.125, -0.125, 0., -0.0625, 0.125, -0.125]);

        // Lab respawn rebinds the fighter banks, then stops all but the
        // stage group. The next frame is mid-loop, not silence or the intro.
        audio.bind_roster(1, std::iter::empty(), Some(5100));
        audio.send(1, Cmd::StopAll { keep: Some(Key::group("stageAmbience")), fade: 0.1 });
        mixer.render(&mut out);
        assert_eq!(&out[..4], &[0., -0.0625, 0.125, -0.125]);

        // A seek keeps the track running. Changing volume to zero must
        // silence the output, and raising it must not replay the intro.
        mixer.take(Cmd::StopAll { keep: Some(Key::group("stageAmbience")), fade: 0. });
        mixer.take(Cmd::HoldLabSamples(true));
        for gain in [0., 0.5, 1.] {
            mixer.take(Cmd::SetRtpc { id: slider, obj: GameObj::GLOBAL, value: gain, interp_ms: 0. });
            mixer.render(&mut out);
            let peak = out[2 * QUANTUM..].iter().copied().fold(0., f32::max);
            assert!((peak - gain as f32 * 0.125).abs() < 1e-5, "gain {gain} peak {peak}");
            assert_eq!(out[2 * QUANTUM], 0.);
        }
        mixer.take(Cmd::StopKey { key, fade: 0., curve: None });
        mixer.render(&mut out);
        // An unshaped stop still fades for the first 10 ms.
        assert!(out[..960].iter().any(|&x| x != 0.));
        assert!(out[960..].iter().all(|&x| x == 0.));
    }

    #[test]
    fn mono_profile_starts_at_constant_power_after_its_delay() {
        let init = Arc::new(InitBank::default());
        let mirror = Arc::new(crate::RtpcMirror::new(&init));
        let ctl = Ctl::new(init, mirror, crate::ctl::Rng::Seeded(0));
        let (mut notes, _recv) = rtrb::RingBuffer::new(8);
        let mut voices = Voices::default();
        let mut buses = buses();
        let mut play = sample(1);
        play.samples = Arc::new(Pcm16::Mono(Box::new([16384; 2])));
        play.settings.mix = Some(crate::package::Mix::Dialogue);
        play.voice = true;
        play.delay_frames = 2;
        voices.start(play, &mut notes);
        voices.place(&ctl);
        voices.mix(0, &mut buses, &mut notes);
        let level = 0.125 * std::f32::consts::FRAC_1_SQRT_2;
        for ch in &buses.list[buses.index(VOICE).unwrap()].input.ch {
            assert_eq!(&ch[..5], &[0., 0., level, level, 0.]);
        }
        assert_eq!(buses.list[buses.index(EFFECTS).unwrap()].input.ch[0][2], 0.);
    }

    #[test]
    fn shared_group_limit_is_local_and_hdr_follows_the_sample_position() {
        let init = Arc::new(InitBank::default());
        let mirror = Arc::new(crate::RtpcMirror::new(&init));
        let ctl = Ctl::new(init, mirror, crate::ctl::Rng::Seeded(0));
        let (mut notes, _recv) = rtrb::RingBuffer::new(8);
        let mut voices = Voices::default();
        for (owner, emitter, keep_first) in [(0, 1, true), (0, 1, true), (0, 2, true), (1, 1, true), (0, 1, false)] {
            let mut play = sample(owner);
            play.emitter = emitter;
            play.level.limit = Some(crate::package::Limit { group: 7, count: 1, keep_first, shared: false });
            play.settings.mix = Some(crate::package::Mix::Fighter);
            play.level.points = 2;
            play.level.envelope[..2].copy_from_slice(&[[0., 12.], [10., 0.]]);
            assert_eq!(play.bus(), 3_255_596_341);
            voices.start(play, &mut notes);
        }
        assert_eq!(voices.0.iter().flatten().count(), 3);
        assert_eq!(voices.0[0].as_ref().unwrap().order, 4);
        assert_eq!(voices.peak(&ctl), Some(12.));
        for v in voices.0.iter_mut().flatten() {
            v.pos = 5.;
        }
        assert_eq!(voices.peak(&ctl), Some(6.));
    }

    #[test]
    fn opponent_bus_and_hit_strength_use_the_emitter() {
        let mut init = InitBank::default();
        init.rtpc_defaults.insert(202_583_649, 1.);
        init.rtpc_defaults.insert(4_237_805_226, 1.);
        let init = Arc::new(init);
        let mirror = Arc::new(crate::RtpcMirror::new(&init));
        let mut ctl = Ctl::new(init, mirror.clone(), crate::ctl::Rng::Seeded(0));
        let mut p = sample(8);
        p.emitter = 11;
        p.settings.send = AuxSend::Opponent;
        p.settings.responses[0] = Some(Response::Charge);
        p.settings.responses[1] = Some(Response::Opponent);
        assert_eq!(p.route_send(&ctl), [1., 0.]);
        assert!((f64::from(p.response(&ctl).0) - 1.36904266).abs() < 1e-5);
        for id in [202_583_649, 4_237_805_226] {
            ctl.syncs.set_rtpc(id, 0., crate::GameObj(11), 0., 0, &mirror, &mut |_, _, _| {});
        }
        assert_eq!(p.route_send(&ctl), [0., 1.]);
        let (gain, rate, vol) = p.response(&ctl);
        assert!((gain - 0.3981072).abs() < 1e-5);
        assert_eq!(rate, 1.);
        assert!((vol + 8.).abs() < 1e-5);
    }

    #[test]
    fn overlap_gain_buses_stop_and_retirement() {
        let (mut notes, mut recv) = rtrb::RingBuffer::new(16);
        let mut voices = Voices::default();
        let mut buses = buses();
        for _ in 0..2 {
            voices.start(sample(0), &mut notes);
        }
        voices.start(Play { voice: true, ..sample(1) }, &mut notes);
        voices.mix(0, &mut buses, &mut notes);
        let effects = &buses.list[buses.index(EFFECTS).unwrap()].input.ch;
        assert_eq!(&effects[0][..4], &[0.25, 0.25, 0.25, 0.]);
        assert_eq!(&effects[1][..4], &[-0.25, -0.25, -0.25, 0.]);
        assert_eq!(buses.list[buses.index(VOICE).unwrap()].input.ch[0][0], 0.125);
        for _ in 0..3 {
            assert!(matches!(recv.pop(), Ok(Note::Free(Garbage::LabSample(_)))))
        }
        voices.start(sample(0), &mut notes);
        voices.stop(None, &mut notes);
        voices.mix(0, &mut buses, &mut notes);
        assert_eq!(buses.list[buses.index(EFFECTS).unwrap()].input.ch[0][0], 0.25);
    }

    #[test]
    fn bounded_repeat_expires_even_without_its_stop_and_excludes_paused_time() {
        for rate in [0.5, 2.] {
            let mut voice = Voice {
                space: space::Space::default(),
                order: 0,
                rate,
                sends: [1., 0.],
                distance: [1.; 2],
                paused: true,
                play: Play { rate, repeat_frames: Some(7), ..sample(1) },
                pos: 0.,
                gains: [1.; 2],
                fade: None,
            };
            let mut out = [[0.; 10]; 2];
            assert!(!voice.render(&mut out));
            assert_eq!(voice.play.repeat_frames, Some(7));
            voice.paused = false;
            assert!(voice.render(&mut out));
            assert_eq!(&out[0][..7], &[0.5; 7]);
            assert_eq!(&out[0][7..], &[0.; 3]);
        }
    }

    #[test]
    fn stop_event_only_fades_the_target_layers_on_the_same_owner_and_emitter() {
        let (mut notes, _recv) = rtrb::RingBuffer::new(8);
        let mut voices = Voices::default();
        for (owner, emitter, event) in
            [(1, 2, Some(3)), (1, 2, Some(3)), (1, 2, None), (1, 2, Some(4)), (1, 4, Some(3)), (4, 2, Some(3))]
        {
            voices.start(Play { event, emitter, ..sample(owner) }, &mut notes);
        }
        voices.stop_event(1, 2, 3, 30);
        for (index, v) in voices.0.iter().flatten().enumerate() {
            assert_eq!(v.fade.as_ref().map(|f| f.total), (index < 2).then_some(2 * crate::FRAME as u32));
        }
    }

    #[test]
    fn eight_players_can_overlap_four_layers_each() {
        let (mut notes, mut recv) = rtrb::RingBuffer::new(33);
        let mut voices = Voices::default();
        let mut buses = buses();
        for owner in 0..33 {
            voices.start(
                Play { samples: Arc::new(Pcm16::Mono(Box::new([1024]))), gain: 1., ..sample(owner / 4) },
                &mut notes,
            );
        }
        voices.mix(0, &mut buses, &mut notes);
        assert_eq!(buses.list[buses.index(EFFECTS).unwrap()].input.ch[0][0], 1.);
        for _ in 0..33 {
            assert!(matches!(recv.pop(), Ok(Note::Free(Garbage::LabSample(_)))));
        }
    }

    #[test]
    fn keyed_stops_use_the_bank_transition_at_each_audio_frame() {
        let (mut notes, _recv) = rtrb::RingBuffer::new(4);
        let key = Key::new("loop");
        for curve in [Curve::Linear, Curve::Log3, Curve::Sine] {
            let mut ratios = Vec::new();
            assert!(crate::ctl::curves::stop_ratios(curve, 100., &mut ratios));
            let mut voices = Voices::default();
            voices.start(Play { looping: true, key: Some(key), ..sample(0) }, &mut notes);
            voices.release(key, 0.1, Some(curve));
            let fade = voices.0[0].as_mut().unwrap().fade.as_mut().unwrap();
            assert_eq!(fade.total, 5120);
            for (i, ratio) in ratios.into_iter().enumerate() {
                fade.left = fade.total - (i * crate::FRAME) as u32;
                assert_eq!(fade.gain(), ratio as f32);
            }
        }
    }

    #[test]
    fn keyed_layers_stop_independently_across_loop_boundaries() {
        let (mut notes, mut recv) = rtrb::RingBuffer::new(4);
        let mut voices = Voices::default();
        let mut buses = buses();
        for owner in 0..2 {
            let key = Some(Key::new(&format!("sample:{owner}:0")));
            voices.start(
                Play {
                    samples: Arc::new(Pcm16::Mono(Box::new([16384]))),
                    gain: 1.,
                    rate: 2.,
                    key,
                    looping: true,
                    ..sample(owner)
                },
                &mut notes,
            );
        }
        voices.release(Key::new("sample:0:0"), 0.1, None);
        let index = buses.index(EFFECTS).unwrap();
        for start in (0..=4800).step_by(crate::QUANTUM) {
            buses.clear();
            voices.mix(0, &mut buses, &mut notes);
            for (at, expected) in [(0, 1.), (2400, 0.75), (4800, 0.5)] {
                if (start..start + crate::QUANTUM).contains(&at) {
                    assert_eq!(buses.list[index].input.ch[0][at - start], expected);
                }
            }
        }
        assert!(matches!(recv.pop(), Ok(Note::Free(Garbage::LabSample(_)))));
        assert!(recv.pop().is_err());
        voices.stop_all(Some(Key::group("sample")), 0.);
        voices.mix(0, &mut buses, &mut notes);
        assert!(recv.pop().is_err());
        voices.stop(Some(1), &mut notes);
        assert!(recv.pop().is_ok());
    }

    #[test]
    fn pause_freezes_the_sample_and_a_shorter_stop_preserves_gain() {
        let (mut notes, mut recv) = rtrb::RingBuffer::new(4);
        let mut voices = Voices::default();
        let mut buses = buses();
        let init = Arc::new(InitBank::default());
        let mirror = Arc::new(crate::RtpcMirror::new(&init));
        let mut ctl = Ctl::new(init, mirror, crate::ctl::Rng::Seeded(0));
        let key = Key::new("0:5");
        voices.start(Play { looping: true, key: Some(key), ..sample(0) }, &mut notes);
        ctl.package_paused[0] = true;
        voices.place(&ctl);
        voices.mix(0, &mut buses, &mut notes);
        assert_eq!(voices.0[0].as_ref().unwrap().pos, 0.);
        assert_eq!(buses.list[buses.index(EFFECTS).unwrap()].input.ch[0][0], 0.);
        ctl.package_paused[0] = false;
        voices.place(&ctl);
        voices.release(key, 1., None);
        voices.mix(0, &mut buses, &mut notes);
        let current = voices.0[0].as_ref().unwrap().fade.as_ref().unwrap().gain();
        assert!(current < 1.);
        voices.stop_all(None, 0.001);
        buses.clear();
        voices.mix(0, &mut buses, &mut notes);
        assert_eq!(buses.list[buses.index(EFFECTS).unwrap()].input.ch[0][0], 0.125 * current);
        assert!(recv.pop().is_err());
        voices.mix(0, &mut buses, &mut notes);
        assert!(recv.pop().is_ok());
    }

    #[test]
    fn only_the_voice_volume_curves_feed_the_sample_gain() {
        use mvs_data::sound::{Pt, Rtpc, Scaling};
        let mut init = InitBank::default();
        let curve = |param| Rtpc {
            id: 1,
            param,
            scaling: Scaling::Db,
            accum: None,
            pts: vec![Pt { x: 0., y: -1., curve: Curve::Linear }, Pt { x: 1., y: 0., curve: Curve::Linear }],
        };
        init.buses.insert(EFFECTS, Bus { parent: Some(12), rtpc: vec![curve(5)], ..Default::default() });
        init.buses.insert(12, Bus { rtpc: vec![curve(7)], ..Default::default() });
        init.rtpc_defaults.insert(1, 0.);
        let init = Arc::new(init);
        let mirror = Arc::new(crate::RtpcMirror::new(&init));
        let mut ctl = Ctl::new(init, mirror.clone(), crate::ctl::Rng::Seeded(0));
        assert_eq!(sample(0).slider_gain(&ctl), 0.);
        ctl.syncs.set_rtpc(1, 0.5, crate::GameObj::GLOBAL, 0., 0, &mirror, &mut |_, _, _| {});
        assert!((sample(0).slider_gain(&ctl) - 0.5).abs() < 1e-5);
        let voice = Play { voice: true, ..sample(0) };
        assert_eq!(voice.slider_gain(&ctl), 1.);
    }

    #[test]
    fn room_send_uses_the_source_position_and_both_filters() {
        let init = Arc::new(InitBank::default());
        let mirror = Arc::new(crate::RtpcMirror::new(&init));
        let mut ctl = Ctl::new(init, mirror, crate::ctl::Rng::Seeded(0));
        ctl.reverb.push(crate::ReverbVolume { bus: VOICE, lo: [-1.; 3], hi: [1.; 3], level: 0.8, rate: 1., prio: 0. });
        let (mut notes, _recv) = rtrb::RingBuffer::new(8);
        let mut voices = Voices::default();
        let mut play = sample(0);
        play.level.reverb_db = Some(-6.);
        play.level.lpf = 25;
        play.level.hpf = 10;
        play.at = Some([0.; 3]);
        voices.start(play, &mut notes);
        voices.place(&ctl);
        let mut buses = buses();
        voices.mix(0, &mut buses, &mut notes);
        let mut expected = [0.125; 3];
        let mut filter = crate::fx::biquad::Biquad::new(2);
        filter.c = crate::fx::biquad::voice_lpf(25., RATE);
        filter.run(0, &mut expected);
        filter.c = crate::fx::biquad::voice_hpf(10., RATE);
        filter.run(1, &mut expected);
        let dry = &buses.list[buses.index(EFFECTS).unwrap()].input.ch;
        let wet = &buses.list[buses.index(VOICE).unwrap()].input.ch;
        assert_eq!(&dry[0][..3], &expected);
        assert_eq!(&wet[1][..3], &expected.map(|s| -s * (0.8 * db_lin(-6.)) as f32));
        let mut outside = sample(0);
        outside.level.reverb_db = Some(0.);
        outside.at = Some([2.; 3]);
        voices.start(outside, &mut notes);
        voices.place(&ctl);
        buses.clear();
        voices.mix(0, &mut buses, &mut notes);
        assert_eq!(buses.list[buses.index(VOICE).unwrap()].input.ch[0][0], 0.);
    }

    #[test]
    fn pitched_positioned_cue_follows_listener() {
        let mut v = Voice {
            space: space::Space::default(),
            order: 0,
            rate: 0.5,
            sends: [1., 0.],
            distance: [1.; 2],
            paused: false,
            play: Play {
                samples: Arc::new(Pcm16::Mono(Box::new([0, 16384]))),
                distance: 100,
                rate: 0.5,
                gain: 1.,
                ..sample(0)
            },
            pos: 0.,
            gains: [0.; 2],
            fade: None,
        };
        let listener = Listener { right: [1., 0., 0.], up: [0., 1., 0.], front: [0., 0., 1.], ..Default::default() };
        v.place(Some(listener), Some(Emitter { pos: [30., 0., 40.], ..Default::default() }), None);
        assert!(v.gains[1] > v.gains[0]);
        assert!((v.gains[0].hypot(v.gains[1]) - 0.5).abs() < 1e-5);
        let mut out = [[0.; 4]; 2];
        assert!(v.render(&mut out));
        assert_eq!(out[1], [0., 0.25, 0.5, 0.25]);
        v.place(Some(listener), Some(Emitter { pos: [0., 0., 120.], ..Default::default() }), None);
        assert_eq!(v.gains, [0.; 2]);
    }
}
