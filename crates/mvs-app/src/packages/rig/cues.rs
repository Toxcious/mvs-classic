//! Model-local visual cues follow the displayed pose. Sounds use only the live
//! match clock, with a separate trigger bit for each layer of an activation.
use super::{Clip, Color, Mat, Plan, Point, Pose, transform};
use mvs_audio::tape::post::{Call, Line};
use mvs_sim::{
    World,
    events::{Event, MoveFxKind},
};
use mvs_ui::{canvas::Canvas, element::MeshVertex};
use serde::Deserialize;
use sha2::Sha256;
use std::borrow::Cow;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

const CUES: usize = u16::BITS as usize;
const SAMPLES: u16 = 255;
use mvs_audio::package::{AuxSend, Event as AudioEvent, Level, Limit, Mix, Pcm, Pcm16, Response, Settings, Spatial};
pub(crate) type Bank = Arc<mvs_audio::package::Bank>;
mod events;
pub(crate) use events::{load_audio, resolve_samples};

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Trigger {
    #[default]
    Frame,
    Held,
    Exit,
    Jump,
    Land,
    ObjectEnd,
    ObjectHit,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Trim {
    sample: u16,
    gain_db: f64,
    limit: Option<Limit>,
    #[serde(default)]
    lpf: u8,
    #[serde(default)]
    hpf: u8,
    reverb_db: Option<f32>,
    #[serde(default)]
    envelope: Vec<[f32; 2]>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sound {
    at: u16,
    sample: u16,
    #[serde(default = "full")]
    gain_percent: u8,
    #[serde(default)]
    levels: Vec<Trim>,
    #[serde(default)]
    gain_variation_db: f64,
    #[serde(default)]
    delay_ms: u16,
    mix: Option<Mix>,
    #[serde(default)]
    spatial: Spatial,
    #[serde(default)]
    responses: Vec<Response>,
    #[serde(default)]
    send: AuxSend,
    #[serde(default)]
    voice: bool,
    #[serde(default)]
    variants: Vec<u16>,
    #[serde(default)]
    surfaces: BTreeMap<String, Vec<u16>>,
    #[serde(default = "yes")]
    avoid_repeat: bool,
    #[serde(default = "full")]
    chance_percent: u8,
    #[serde(default)]
    pitch_cents: i16,
    #[serde(default)]
    pitch_variation: u16,
    #[serde(default)]
    distance: u16,
    #[serde(default)]
    looping: bool,
    #[serde(default)]
    on: Trigger,
    object: Option<String>,
    until: Option<u16>,
}

fn full() -> u8 {
    100
}

fn yes() -> bool {
    true
}

impl Sound {
    fn mixing(&self) -> bool {
        let settings = Settings::default();
        if self.responses.len() > settings.responses.len()
            || self.responses.iter().enumerate().any(|(i, r)| self.responses[..i].contains(r))
            || self.mix.is_some_and(|m| m.voice() != self.voice)
            || self.spatial != Spatial::None && self.distance != 0
            || self.send != AuxSend::None && !matches!(self.mix, Some(Mix::Fighter | Mix::Impact | Mix::Effort))
            || self.delay_ms > 5000
            || !(0.0..=12.0).contains(&self.gain_variation_db)
            || self.levels.len() > 1 + 7 * usize::from(SAMPLES)
        {
            return false;
        }
        if self.levels.is_empty() {
            return true;
        }
        let mut available: BTreeSet<_> = std::iter::once(self.sample)
            .chain(self.variants.iter().copied())
            .chain(self.surfaces.values().flatten().copied())
            .collect();
        self.levels.iter().all(|l| {
            available.remove(&l.sample)
                && l.lpf <= 100
                && l.hpf <= 100
                && l.reverb_db.is_none_or(|v| (-96.0..=0.).contains(&v))
                && l.limit.is_none_or(|v| (1..=32).contains(&v.count))
                && (-96.0..=12.0).contains(&l.gain_db)
                && l.gain_db + self.gain_variation_db <= 12.
                && (l.envelope.is_empty()
                    || (!self.voice
                        && matches!(self.mix, Some(Mix::Fighter | Mix::Impact))
                        && l.envelope.len() <= 6
                        && l.envelope.windows(2).all(|pair| pair[0][0] < pair[1][0])
                        && l.envelope.iter().all(|[x, y]| {
                            (0.0..=720_000.).contains(x) && x.fract() == 0. && (-96.0..=12.0).contains(y)
                        })))
        })
    }

    fn checked(&self) -> bool {
        self.checked_with(SAMPLES)
    }

    fn checked_with(&self, limit: u16) -> bool {
        let valid = |slots: &[u16]| {
            (1..=SAMPLES as usize).contains(&slots.len())
                && slots.iter().all(|&s| s < limit)
                && slots.iter().collect::<BTreeSet<_>>().len() == slots.len()
        };
        self.sample < limit
            && self.gain_percent <= 100
            && self.chance_percent <= 100
            && u32::from(self.pitch_cents.unsigned_abs()) + u32::from(self.pitch_variation) <= 1200
            && (self.variants.is_empty() || (valid(&self.variants) && !self.variants.contains(&self.sample)))
            && self.surfaces.iter().all(|(name, ids)| {
                matches!(name.as_str(), "flesh" | "rock" | "wood_thin" | "wood_thick" | "metal_solid" | "metal_grate")
                    && valid(ids)
            })
            && self.mixing()
    }

    fn event(&self) -> AudioEvent {
        let mut settings = Settings { mix: self.mix, spatial: self.spatial, send: self.send, ..Default::default() };
        for (out, &response) in settings.responses.iter_mut().zip(&self.responses) {
            *out = Some(response);
        }
        AudioEvent {
            variants: std::iter::once(self.sample).chain(self.variants.iter().copied()).collect(),
            surfaces: self.surfaces.clone(),
            avoid_repeat: self.avoid_repeat,
            chance_percent: self.chance_percent,
            gain_percent: self.gain_percent,
            levels: self
                .levels
                .iter()
                .map(|l| {
                    let mut level = Level {
                        gain_db: l.gain_db,
                        limit: l.limit,
                        lpf: l.lpf,
                        hpf: l.hpf,
                        reverb_db: l.reverb_db,
                        ..Default::default()
                    };
                    for (out, &xy) in level.envelope.iter_mut().zip(&l.envelope) {
                        *out = xy;
                        level.points += 1;
                    }
                    (l.sample, level)
                })
                .collect(),
            settings,
            gain_variation_db: self.gain_variation_db,
            delay_ms: self.delay_ms,
            pitch_cents: self.pitch_cents,
            pitch_variation: self.pitch_variation,
            distance: self.distance,
            voice: self.voice,
            looping: self.looping || self.until.is_some(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Style {
    #[default]
    Spark,
    Ring,
    Flash,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Burst {
    at: u16,
    ticks: u16,
    pub(super) bone: u16,
    pub(super) point: Point,
    radius: u16,
    color: Color,
    #[serde(default)]
    style: Style,
}

// Legacy single cues occupy the first slot when present.
fn sounds(c: &Clip) -> impl Iterator<Item = Cow<'_, Sound>> {
    c.sound
        .into_iter()
        .map(|at| Cow::Owned(Sound { at, gain_percent: full(), chance_percent: full(), ..Default::default() }))
        .chain(c.sounds.iter().map(Cow::Borrowed))
}

fn bursts(c: &Clip) -> impl Iterator<Item = &Burst> {
    c.burst.iter().chain(&c.bursts)
}

pub(super) fn valid(c: &Clip, frames: usize, bones: usize, idle: bool) -> bool {
    c.sounds.len() + usize::from(c.sound.is_some()) <= CUES
        && (c.audio_events.is_empty() || (idle && events::valid(&c.audio_events)))
        && c.bursts.len() + usize::from(c.burst.is_some()) <= CUES
        && sounds(c).all(|s| {
            let at = match s.on {
                Trigger::Frame => usize::from(s.at) < frames,
                Trigger::Held => true,
                Trigger::Exit => s.at == 0,
                _ => idle && s.at == 0,
            };
            let model = match s.on {
                Trigger::ObjectEnd | Trigger::ObjectHit => {
                    s.object.as_ref().is_some_and(|name| (1..=96).contains(&name.len()))
                }
                _ => s.object.is_none(),
            };
            let span = s.until.is_none_or(|end| s.on == Trigger::Frame && end > s.at && usize::from(end) <= frames);
            at && model && span && !s.looping && s.checked()
        })
        && bursts(c).all(|b| {
            usize::from(b.bone) < bones
                && b.point.iter().all(|v| v.abs() <= 10000.)
                && usize::from(b.at) < frames
                && b.ticks > 0
                && (1..=1000).contains(&b.radius)
        })
}

#[cfg(test)]
pub(super) fn load(
    path: &Path,
    clips: &BTreeMap<String, Clip>,
    hash: &mut Sha256,
    budget: &mut usize,
) -> Result<Bank, String> {
    named(path, clips, hash, budget, &BTreeMap::new(), super::SOUND_BYTES)
}

pub(super) fn named(
    path: &Path,
    clips: &BTreeMap<String, Clip>,
    hash: &mut Sha256,
    budget: &mut usize,
    names: &BTreeMap<u16, String>,
    decoded: usize,
) -> Result<Bank, String> {
    let mut bank = mvs_audio::package::Bank::default();
    for clip in clips.values() {
        for (i, s) in sounds(clip).enumerate() {
            bank.clips.insert((clip.index, i), s.event());
        }
        bank.events.extend(clip.audio_events.iter().map(|(name, s)| (name.clone(), vec![s.event()])));
    }
    events::finish(path, bank, hash, budget, names, 5, decoded)
}

pub(super) fn wav(bytes: &[u8], seconds: usize) -> Option<Pcm> {
    if bytes.get(..4)? != b"RIFF"
        || bytes.get(8..12)? != b"WAVE"
        || u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize != bytes.len() - 8
    {
        return None;
    }
    let mut rest = &bytes[12..];
    let mut stride = None;
    while !rest.is_empty() {
        let len = u32::from_le_bytes(rest.get(4..8)?.try_into().ok()?) as usize;
        let end = 8usize.checked_add(len)?;
        let block = rest.get(8..end)?;
        match &rest[..4] {
            b"fmt " => {
                if block.get(..2)? != [1, 0]
                    || block.get(4..8)? != 48000u32.to_le_bytes()
                    || block.get(14..16)? != [16, 0]
                {
                    return None;
                }
                stride = Some(match block.get(2..4)? {
                    [1, 0] => 2,
                    [2, 0] => 4,
                    _ => return None,
                });
            }
            b"data" => {
                let n = stride?;
                if len == 0 || !len.is_multiple_of(n) || len / n > seconds * 48000 {
                    return None;
                }
                let value = |a, b| i16::from_le_bytes([a, b]);
                return Some(Arc::new(if n == 2 {
                    Pcm16::Mono(block.as_chunks::<2>().0.iter().map(|s| value(s[0], s[1])).collect())
                } else {
                    Pcm16::Stereo(
                        block.as_chunks::<4>().0.iter().map(|s| [value(s[0], s[1]), value(s[2], s[3])]).collect(),
                    )
                }));
            }
            _ => {}
        }
        rest = rest.get(end.checked_add(len % 2)?..)?;
    }
    None
}

pub(super) fn draw(
    clip: &Clip,
    frame: usize,
    pose: &[Mat],
    at: &impl Fn(Point) -> Option<[f64; 2]>,
    quads: &mut Vec<[MeshVertex; 4]>,
) {
    for b in bursts(clip) {
        let Some(age) = frame.checked_sub(usize::from(b.at)).filter(|&n| n < usize::from(b.ticks)) else {
            continue;
        };
        let point = transform(&pose[usize::from(b.bone)], b.point);
        let t = age as f64 / f64::from(b.ticks);
        let color = Canvas::color(b.color, 1. - t);
        let ray = |i: f64, r: f64| {
            let (s, k) = (i * std::f64::consts::TAU / 12.).sin_cos();
            let size = r * f64::from(b.radius);
            at([point[0] + size * k, point[1] + size * s, point[2]])
        };
        for i in 0..12 {
            let i = f64::from(i);
            let corners = match b.style {
                Style::Spark => {
                    let tip = ray(i, t + 0.85);
                    [ray(i - 0.3, t + 0.25), ray(i + 0.3, t + 0.25), tip, tip]
                }
                Style::Ring => {
                    let outer = 0.25 + 0.75 * t;
                    let inner = outer - 0.16 * (1. - t);
                    [ray(i, inner), ray(i, outer), ray(i + 1., outer), ray(i + 1., inner)]
                }
                Style::Flash => {
                    let r = 1. - t * 0.6;
                    let center = at(point);
                    [ray(i, r), ray(i + 1., r), center, center]
                }
            };
            if let [Some(a), Some(b0), Some(c), Some(d)] = corners {
                let mut vertices = [a, b0, c, d].map(|pos| MeshVertex { pos, color, ..Default::default() });
                if matches!(b.style, Style::Flash) {
                    vertices[0].color[3] = 0.;
                    vertices[1].color[3] = 0.;
                }
                quads.push(vertices);
            }
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Samples {
    played: BTreeMap<usize, Activation>,
    high: Option<i32>,
    paused: bool,
    recording: bool,
    // Online: the ticks a rollback can take a move back for, and the moves replaced within them.
    redo: Option<i32>,
    replaced: Vec<(usize, Activation)>,
}

#[derive(Clone)]
struct Activation {
    clip: usize,
    uid: Option<u32>,
    high: i32,
    start: i32,
    mask: u16,
    loops: u16,
}

fn stop(audio: &mut mvs_audio::Audio, recording: bool, tick: u32, i: usize, j: usize) {
    if recording {
        crate::audio::tape(&[Line {
            tick,
            call: Call::StopKey { key: format!("sample:{i}:{j}"), fade: 0.1, curve: Some("Linear".into()) },
        }]);
    }
    audio.send(
        tick,
        mvs_audio::Cmd::StopKey { key: mvs_audio::Key::new(&format!("sample:{i}:{j}")), fade: 0.1, curve: None },
    );
}

impl Samples {
    /// `redo`: the most ticks an online match's rollback runs again (None: a match that never goes back).
    pub(crate) fn new(recording: bool, redo: Option<i32>) -> Self {
        Self { recording, redo, ..Self::default() }
    }

    // The move a correction took back and now brings again: its cues were heard. A montage's id counts the fighter's
    // montages and goes back with the World, so the same move has the same one.
    // A wrongly predicted other move before it gives it another id: its cues then play again.
    fn corrected(&mut self, slot: usize, tick: i32, p: &Pose<'_>) -> Option<Activation> {
        let redo = self.redo?;
        let recent = |a: &Activation| tick.saturating_sub(a.high) <= redo;
        self.replaced.retain(|(_, a)| recent(a));
        // A prediction can replace the clip without changing the montage serial.
        // take() already ruled out an unchanged (serial, clip) pair.
        if let Some(old) = self.played.get(&slot).filter(|a| a.uid.is_some() && recent(a))
            && !self.replaced.iter().any(|(i, a)| *i == slot && a.uid == old.uid && a.clip == old.clip)
        {
            self.replaced.push((slot, old.clone()));
        }
        let at = self.replaced.iter().position(|(i, a)| *i == slot && a.uid == p.uid && a.clip == p.clip.index)?;
        // (its held loops were stopped with it: they start again)
        let mut a = self.replaced.swap_remove(at).1;
        a.mask &= !a.loops;
        Some(a)
    }

    pub(crate) fn pause(&mut self, audio: &mut mvs_audio::Audio, tick: u32) {
        // A seek or review may hold the match without a pause-menu post.
        if !self.paused {
            audio.send(tick, mvs_audio::Cmd::HoldLabSamples(true));
            self.paused = true;
        }
    }

    /// Only a user seek discards heard cues. Rollback and highlights still
    /// use the live match clock. Leave paused audio held until live resumes.
    pub(crate) fn seek(&mut self, audio: &mut mvs_audio::Audio, tick: u32) {
        let recording = self.recording;
        self.clear_for_seek(|slot, layer| stop(audio, recording, tick, slot, layer));
    }

    fn clear_for_seek(&mut self, mut stop_loop: impl FnMut(usize, usize)) {
        for (&slot, active) in &self.played {
            for layer in 0..CUES {
                if active.loops & (1 << layer) != 0 {
                    stop_loop(slot, layer);
                }
            }
        }
        self.played.clear();
        self.replaced.clear();
        self.high = None;
    }

    // Movement poses use the world clock for rendering. Their entry cues have
    // their own clock, so entering crouch mid-cycle won't play every earlier cue.
    pub(super) fn take(&mut self, slot: usize, tick: i32, p: &Pose<'_>) -> u16 {
        let last = self.played.get(&slot);
        if last.is_some_and(|a| tick <= a.high) {
            return 0;
        }
        let same = |a: &&Activation| a.uid == p.uid && a.clip == p.clip.index;
        let last = last.filter(same).cloned();
        let previous = last.or_else(|| self.corrected(slot, tick, p));
        let previous = previous.as_ref();
        let start = previous.map_or(tick, |a| a.start);
        let held = usize::try_from(tick.saturating_sub(start)).unwrap_or_default();
        let phase = if p.uid.is_some() { p.frame } else { held % p.clip.frames.max(1) };
        let cycle = p.uid.is_none() && phase == 0;
        let mut sent = previous.map_or(0, |a| a.mask);
        let mut due = 0;
        let mut loops = 0;
        for (i, s) in sounds(p.clip).enumerate() {
            let bit = 1u16 << i;
            let position = match s.on {
                Trigger::Frame => {
                    if cycle {
                        sent &= !bit;
                    }
                    phase
                }
                Trigger::Held => held,
                _ => continue,
            };
            if position >= usize::from(s.at) {
                if let Some(end) = s.until {
                    if position >= usize::from(end) {
                        continue;
                    }
                    loops |= bit;
                }
                due |= bit;
            }
        }
        self.played
            .insert(slot, Activation { clip: p.clip.index, uid: p.uid, high: tick, start, mask: sent | due, loops });
        due & !sent
    }

    pub(crate) fn live(
        &mut self,
        plan: &Plan,
        w: &World,
        audio: &mut mvs_audio::Audio,
        _volume: &mvs_settings::AudioSettings,
    ) {
        if self.paused {
            audio.send(w.flow.tick.unsigned_abs(), mvs_audio::Cmd::HoldLabSamples(false));
            self.paused = false;
        }
        // A defeat clears the activation, not the clock that guards against
        // playing it again on a rewind. A fresh match gets fresh Samples.
        if self.high.is_some_and(|t| w.flow.tick <= t) {
            return;
        }
        self.high = Some(w.flow.tick);
        let tick = w.flow.tick.unsigned_abs();
        for (i, &id) in w.players.iter().enumerate() {
            let Some(r) = plan.rig_for(w.names.str(w.fighter(id).ch), i).filter(|r| !r.bank.is_empty()) else {
                continue;
            };
            let f = w.fighter(id);
            let old = self.played.get(&i).cloned();
            let pose = r.pose(w, id);
            let dead = f.life.dead > 0.;
            let due = if dead {
                self.played.remove(&i);
                0
            } else {
                self.take(i, w.flow.tick, &pose)
            };
            if let Some(last) = &old {
                let remaining = self.played.get(&i).filter(|v| v.start == last.start).map_or(0, |v| v.loops);
                for j in 0..CUES {
                    if last.loops & (!remaining | due) & (1 << j) != 0 {
                        stop(audio, self.recording, tick, i, j);
                    }
                }
            }
            if dead {
                continue;
            }
            let mut play = |clip: &Clip, s: &Sound, j: usize| {
                let key = s.until.map(|_| format!("sample:{i}:{j}"));
                let Some(slot) = audio.package_cue(tick, f.id, clip.index, j, key.as_deref().map(mvs_audio::Key::new))
                else {
                    return;
                };
                if self.recording {
                    let (_, name) = &r.bank.samples[&slot];
                    crate::audio::tape(&[Line {
                        tick,
                        call: Call::Post {
                            ev: format!("sample:{}", name),
                            owner: Some(f.id),
                            key,
                            stop_key: None,
                            at: None,
                        },
                    }]);
                }
            };
            if let Some(last) = old.filter(|v| v.clip != pose.clip.index || v.uid != pose.uid)
                && let Some(previous) = r.clips.values().find(|c| c.index == last.clip)
            {
                for (j, s) in sounds(previous).enumerate() {
                    if s.on == Trigger::Exit {
                        play(previous, &s, j);
                    }
                }
            }
            if due != 0 {
                for (j, s) in sounds(pose.clip).enumerate() {
                    if due & (1 << j) != 0 {
                        play(pose.clip, &s, j);
                    }
                }
            }
            // Event hooks on idle apply even while another clip is active.
            for event in &w.events {
                let trigger = match event {
                    Event::MoveFx { fighter, kind: MoveFxKind::Jump | MoveFxKind::DoubleJump, .. }
                        if *fighter == f.id =>
                    {
                        Trigger::Jump
                    }
                    Event::MoveFx { fighter, kind: MoveFxKind::Land, .. } if *fighter == f.id => Trigger::Land,
                    Event::AuthoredEnd { fighter, cls, hit } if *fighter == f.id => {
                        let Some(model) = w
                            .char_data(id)
                            .fighter
                            .actors
                            .as_ref()
                            .and_then(|a| a.get(w.names.str(*cls)))
                            .and_then(|a| a.p.get("@model"))
                            .and_then(mvs_data::Value::as_str)
                        else {
                            continue;
                        };
                        for (j, s) in sounds(&r.clips["idle"]).enumerate() {
                            if (s.on == Trigger::ObjectEnd || (s.on == Trigger::ObjectHit && *hit))
                                && s.object.as_deref() == Some(model)
                            {
                                play(&r.clips["idle"], &s, j);
                            }
                        }
                        continue;
                    }
                    _ => continue,
                };
                for (j, s) in sounds(&r.clips["idle"]).enumerate() {
                    if s.on == trigger {
                        play(&r.clips["idle"], &s, j);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::Digest;
    use std::fs;

    fn clip() -> Clip {
        serde_json::from_value(json!({})).unwrap()
    }

    #[test]
    fn a_move_a_rollback_brings_again_keeps_its_heard_cues() {
        let mut clip = clip();
        clip.sound = Some(2);
        clip.sounds = serde_json::from_value(json!([{"at":4,"sample":1}])).unwrap();
        let idle = Clip { index: clip.index + 1, sound: None, sounds: Vec::new(), ..clip.clone() };
        let run = |redo: Option<i32>| {
            let mut played = Samples::new(false, redo);
            let mut take = |tick, frame, uid: Option<u32>| {
                let clip = if uid.is_some() { &clip } else { &idle };
                played.take(0, tick, &Pose { clip, frame, uid, form: 0 })
            };
            assert_eq!(take(10, 2, Some(3)), 0b01);
            assert_eq!(take(11, 0, None), 0);
            assert_eq!(take(12, 0, None), 0);
            let again = take(13, 3, Some(3));
            // the rest of the move, then a real second use
            assert_eq!(take(14, 4, Some(3)), 0b10);
            assert_eq!(take(15, 0, Some(4)), 0);
            assert_eq!(take(17, 2, Some(4)), 0b01);
            // past a rollback's depth nothing is kept
            assert_eq!(take(18, 0, None), 0);
            assert_eq!(take(60, 4, Some(4)), 0b11);
            assert!(played.replaced.is_empty());
            again
        };
        assert_eq!(run(Some(24)), 0);
        assert_eq!(run(None), 0b01, "offline as it was");
    }

    #[test]
    fn correcting_a_clip_under_the_same_serial_restarts_only_its_loop() {
        let mut original = clip();
        original.sound = Some(0);
        original.sounds = serde_json::from_value(json!([{"at":1,"sample":1,"until":5}])).unwrap();
        let other = Clip { index: original.index + 1, ..original.clone() };
        let mut samples = Samples::new(false, Some(4));
        let mut take = |tick, clip: &Clip| samples.take(0, tick, &Pose { clip, frame: 2, uid: Some(1), form: 0 });
        assert_eq!(take(1, &original), 0b11);
        assert_eq!(take(2, &other), 0b11);
        assert_eq!(take(3, &original), 0b10);
        assert_eq!(take(4, &original), 0);
        assert_eq!(take(10, &other), 0b11);
        assert!(samples.replaced.is_empty());
    }

    #[test]
    fn layered_cues_remember_each_activation_and_skip_rewinds() {
        let mut clip = clip();
        clip.sound = Some(2);
        clip.sounds =
            serde_json::from_value(json!([{"at":4,"sample":1},{"at":2,"sample":2},{"at":3,"sample":3}])).unwrap();
        let mut played = Samples::default();
        let mut take = |slot, tick, frame, uid| played.take(slot, tick, &Pose { clip: &clip, frame, uid, form: 0 });
        assert_eq!(take(0, 0, 1, Some(3)), 0);
        assert_eq!(take(0, 1, 2, Some(3)), 0b0101);
        assert_eq!(take(0, 2, 2, Some(3)), 0);
        assert_eq!(take(0, 3, 4, Some(3)), 0b1010);
        assert_eq!(take(0, 4, 2, Some(3)), 0);
        assert_eq!(take(1, 1, 5, Some(3)), 0b1111);
        assert_eq!(take(0, 5, 5, None), 0);
        assert_eq!(take(0, 7, 5, Some(4)), 0b1111);
        assert_eq!(take(0, 3, 4, Some(3)), 0);
        assert_eq!(take(0, 8, 4, Some(4)), 0);
        // A deliberate replay seek starts listening again at the new tick.
        played.high = Some(8);
        played.paused = true;
        played.clear_for_seek(|_, _| panic!("the clip has no loops"));
        assert!(played.high.is_none() && played.paused);
        assert_eq!(played.take(0, 3, &Pose { clip: &clip, frame: 4, uid: Some(3), form: 0 }), 0b1111);
    }

    #[test]
    fn locomotion_entry_and_held_cues_use_distinct_clocks() {
        let mut c = clip();
        c.frames = 3;
        c.sounds = serde_json::from_value(
            json!([{"at":0,"sample":1},{"at":1,"sample":2,"until":2},{"on":"held","at":4,"sample":3}]),
        )
        .unwrap();
        assert!(valid(&c, 3, 1, false));
        let mut samples = Samples::default();
        for (tick, expected) in [1, 2, 0, 1, 6, 0, 1, 2].into_iter().enumerate() {
            let pose = Pose { clip: &c, frame: 2, uid: None, form: 0 };
            assert_eq!(samples.take(0, i32::try_from(tick).unwrap(), &pose), expected);
            assert_eq!(samples.played[&0].loops, expected & 2);
        }
        let mut stopped = Vec::new();
        samples.clear_for_seek(|slot, layer| stopped.push((slot, layer)));
        assert_eq!(stopped, [(0, 1)]);
        c.sounds[1].until = Some(1);
        assert!(!valid(&c, 3, 1, false));
    }

    #[test]
    fn burst_layers_follow_the_displayed_bone_and_time() {
        let mut c = clip();
        c.burst = None;
        c.bursts = ["ring", "flash", "spark"]
            .map(|style| {
                serde_json::from_value(json!({
                    "style":style, "at":3, "ticks":2, "bone":0, "point":[0,0,0], "radius":10, "color":[0,255,255]
                }))
                .unwrap()
            })
            .to_vec();
        let pose = [[1., 0., 0., 25., 0., 1., 0., 15., 0., 0., 1., 0.]];
        let mut q = Vec::new();
        for (frame, n) in [(2, 0), (3, 36), (5, 0), (4, 36)] {
            q.clear();
            draw(&c, frame, &pose, &|[x, y, _]| Some([x, y]), &mut q);
            assert_eq!(q.len(), n);
        }
        assert_eq!(q[12][2].pos, [25., 15.]);
        assert_eq!(q[12][2].color[3], 0.5);
        assert_eq!(q[12][0].color[3], 0.);
        assert_ne!(q[0][2].pos, q[0][3].pos);
        assert_eq!(q[24][2].pos, q[24][3].pos);
        assert!(valid(&c, 5, 1, false));
        assert!(!valid(&c, 5, 0, false));
        c.bursts[2].radius = 0;
        assert!(!valid(&c, 5, 1, false));
    }

    #[test]
    fn invalid_cues_are_rejected_before_loading() {
        let mut c = clip();
        c.burst = None;
        c.sound = Some(0);
        let s = Sound { at: 1, sample: SAMPLES - 1, gain_percent: 100, ..Default::default() };
        c.sounds = vec![s.clone(); CUES - 1];
        assert!(valid(&c, 2, 1, false));
        assert!(valid(&c, 2, 1, true));
        assert!(!valid(&c, 1, 1, false));
        c.sounds.push(s.clone());
        assert!(!valid(&c, 2, 1, false));
        c.sounds = vec![Sound { sample: SAMPLES, ..s.clone() }];
        assert!(!valid(&c, 2, 1, false));
        c.sounds = vec![Sound { gain_percent: 101, ..s }];
        assert!(!valid(&c, 2, 1, false));
    }

    #[test]
    fn only_referenced_waves_are_read_hashed_and_charged_once() {
        let mut c = clip();
        c.sound = Some(0);
        c.sounds = vec![Sound { at: 1, sample: 63, gain_percent: 50, ..Default::default() }; 2];
        let clips = BTreeMap::from([("Piston".into(), c)]);
        let root = std::env::temp_dir().join(format!("mvs-cues-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("a.glb");
        let primary = path.with_extension("wav");
        let secondary = path.with_extension("63.wav");
        let mut data = include_bytes!("../../../../../examples/lab-fighters/rivet/fighter.wav").to_vec();
        fs::write(&primary, &data).unwrap();
        let mut hash = Sha256::new();
        let mut budget = data.len() * 2;
        assert!(load(&path, &clips, &mut hash, &mut budget).is_err());
        fs::write(&secondary, &data).unwrap();
        let mut hash = Sha256::new();
        let mut budget = data.len() * 2;
        let bank = load(&path, &clips, &mut hash, &mut budget).unwrap();
        assert_eq!(budget, 0);
        assert_eq!(bank.len(), 2);
        assert_eq!(bank.samples[&0].0, bank.samples[&63].0);
        data[100] ^= 1;
        fs::write(&secondary, &data).unwrap();
        let mut revision = Sha256::new();
        budget = data.len() * 2;
        let changed = load(&path, &clips, &mut revision, &mut budget).unwrap();
        assert_ne!(hash.finalize(), revision.finalize());
        assert_ne!(changed.samples[&0], changed.samples[&63]);
        fs::remove_file(primary).unwrap();
        fs::remove_file(secondary).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
