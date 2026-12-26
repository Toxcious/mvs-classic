//! One stock-owned world-time track per script. Sample once before local
//! ticks. Never carry a sampled stop into the next step after a KO.
use super::{FighterId, Refusal, State, World, fighter, instance, links, state};
use serde::Deserialize;

const ONE: u32 = 1 << 16;
/// A track slower than this holds the match up: a stop. Slow motion from here up still plays out.
const STOP_BELOW: u32 = ONE / 4;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::package) struct Track {
    ticks: u16,
    rate_q16: u32,
    exchange: Option<Exchange>,
    #[serde(default)]
    zoom_percent: u8,
    #[serde(default)]
    dim_percent: u8,
    pulse: Option<u16>,
    #[serde(default)]
    sound: bool,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Exchange {
    reach: u16,
    pull_cm: u16,
    swap_at: u16,
}

pub(in crate::package) fn validate(tracks: &[Track]) -> Result<(), String> {
    if tracks.len() > 32 {
        return Err("at most 32 timelines".into());
    }
    for (i, t) in tracks.iter().enumerate() {
        if !(1..=600).contains(&t.ticks)
            || t.rate_q16 > ONE
            || t.zoom_percent > 60
            || t.dim_percent > 90
            || t.pulse.is_some_and(|p| p >= t.ticks)
            || (t.sound && t.pulse.is_none())
            || t.exchange.is_some_and(|e| e.reach == 0 || e.swap_at >= t.ticks || e.pull_cm > 100)
        {
            return Err(format!("timelines[{i}] invalid duration, rate, cue or exchange"));
        }
    }
    Ok(())
}

#[derive(Debug, State, Copy)]
pub(super) struct Active {
    index: u32,
    start: i32,
    target: Option<FighterId>,
    fraction: u32,
}

/// The last stop its script started. Kept past the track, so that no script starts the next one until play has run
/// for as long as this one held it.
#[derive(Debug, State, Copy)]
pub(super) struct Stop {
    start: i32,
    until: i32,
}

/// Stops that start on one tick overlap and are allowed: none makes another longer than its own rest.
fn rested(w: &World, start: i32) -> bool {
    !w.players.iter().filter_map(|&a| instance(w, a)?.stop).any(|s| s.start != start && s.until.wrapping_sub(start) > 0)
}

pub(super) fn schedule(w: &mut World, f: FighterId, index: u32) -> Result<(), Refusal> {
    let s = instance(w, f).expect("script");
    let Some(t) = s.binding.timelines.get(index as usize) else { return Err(Refusal::Busy("unknown timeline")) };
    if s.timeline.is_some()
        || !links::available(w, f)
        || links::claimed(w, f)
        || links::kind(w, f) != 0
        || fighter::mode(w, f) != fighter::tick::FrameMode::Normal
        || fighter::has_attack_inst(w, f)
    {
        return Err(Refusal::Busy("timeline unavailable"));
    }
    let start = w.flow.tick.wrapping_add(1);
    let stop = (t.rate_q16 < STOP_BELOW).then(|| Stop { start, until: start.wrapping_add(2 * i32::from(t.ticks)) });
    if stop.is_some() && !rested(w, start) {
        return Err(Refusal::Busy("too soon after a time stop"));
    }
    let target = if let Some(e) = t.exchange {
        let id = links::nearest(w, f, f32::from(e.reach))?;
        if !free(w, id)
            || w.players
                .iter()
                .any(|&a| active(w, a).is_some_and(|(l, _)| l.target.is_some_and(|b| b == id || b == f || a == id)))
        {
            return Err(Refusal::Busy("timeline target busy"));
        }
        Some(id)
    } else {
        None
    };
    let s = state(w, f);
    s.timeline = Some(Active { index, start, target, fraction: 0 });
    if stop.is_some() {
        s.stop = stop;
    }
    Ok(())
}

fn free(w: &World, id: FighterId) -> bool {
    links::available(w, id) && !links::claimed(w, id) && links::kind(w, id) == 0
}

fn active(w: &World, f: FighterId) -> Option<(Active, &Track)> {
    let s = instance(w, f)?;
    let l = s.timeline?;
    Some((l, &s.binding.timelines[l.index as usize]))
}

pub(in crate::package) fn clear(w: &mut World, id: FighterId) {
    for i in 0..w.players.len() {
        let f = w.players[i];
        if f == id && instance(w, f).is_some() {
            let next = w.flow.tick.wrapping_add(1);
            let s = state(w, f);
            // A stop cut short needs only as much rest as it held.
            if let (Some(l), Some(stop)) = (s.timeline, &mut s.stop)
                && l.start == stop.start
            {
                stop.until = next.wrapping_add(next.wrapping_sub(l.start).max(0));
            }
            s.timeline = None;
            s.generation = s.generation.wrapping_add(1);
        } else if active(w, f).is_some_and(|(l, _)| l.target == Some(id)) {
            state(w, f).timeline.as_mut().expect("active").target = None;
        }
    }
}

fn exchange(w: &mut World, f: FighterId, id: FighterId, age: u16, e: Exchange) {
    if free(w, id) && free(w, f) {
        if age < e.swap_at {
            let [x, y] = links::position(w, id);
            let d = w.fighter(f).body.x - x;
            let step = f32::from(e.pull_cm);
            if links::place(w, id, [x + crate::math::max(-step, crate::math::min(d, step)), y]) {
                return;
            }
        } else {
            // The checked swap owns both endpoints or moves neither.
            let _ = links::swap(w, f, id);
        }
    }
    state(w, f).timeline.as_mut().expect("active").target = None;
}

pub(crate) fn boundary(w: &mut World) -> bool {
    let mut rate = ONE;
    let mut writer = None;
    for i in 0..w.players.len() {
        let f = w.players[i];
        let Some((l, t)) = active(w, f) else { continue };
        let age = w.flow.tick.wrapping_sub(l.start);
        if age < 0 {
            continue;
        }
        if age >= i32::from(t.ticks) {
            state(w, f).timeline = None;
            continue;
        }
        // Slowest writer wins. Player order breaks ties. Suppressed
        // layers retain their fraction but their world deadlines advance.
        if t.rate_q16 < rate {
            rate = t.rate_q16;
            writer = Some(f);
        }
        if let (Some(id), Some(e)) = (l.target, t.exchange) {
            exchange(w, f, id, u16::try_from(age).expect("bounded age"), e);
        }
    }
    let Some(f) = writer else { return true };
    let l = state(w, f).timeline.as_mut().expect("writer");
    l.fraction += rate;
    let run = l.fraction >= ONE;
    l.fraction %= ONE;
    run
}

/// Remember the device level for the next local tick. A press made
/// entirely inside a skipped tick is discarded, including a held button.
pub(crate) fn hold(w: &mut World, f: FighterId) {
    super::helpers::hold_rider(w, f);
    let input = fighter::tick::device_input(w, f);
    let fi = w.fighter_mut(f);
    fi.controls.held_closed = input;
    fi.body.prev_x = fi.body.x;
    fi.body.prev_y = fi.body.y;
    fi.frame.hit_this_frame = false;
    fi.frame.moved = false;
}

/// Identity within a match revision. Each track has at most one pulse.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Key {
    pub owner: usize,
    pub generation: u32,
    pub start: i32,
    pub tick: i32,
    pub ordinal: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub key: Key,
    pub age: u16,
    pub ticks: u16,
    pub zoom_percent: u8,
    pub dim_percent: u8,
    pub pulse: bool,
    /// The age `pulse` is true at. A remote move can first show after it: a view that must not miss the pulse reads this.
    pub pulse_at: Option<u16>,
    pub sound: bool,
}

/// Rebuild the visible set from the displayed snapshot. There is no
/// mutable presentation queue in prediction or in a search copy.
pub fn cues(w: &World) -> impl Iterator<Item = Cue> + '_ {
    w.players.iter().enumerate().filter_map(|(owner, &f)| {
        let (l, t) = active(w, f)?;
        let age = u16::try_from(w.flow.tick.wrapping_sub(l.start)).ok()?;
        if age >= t.ticks {
            return None;
        }
        let generation = instance(w, f)?.generation;
        Some(Cue {
            key: Key { owner, generation, start: l.start, tick: w.flow.tick, ordinal: l.index },
            age,
            ticks: t.ticks,
            zoom_percent: t.zoom_percent,
            dim_percent: t.dim_percent,
            pulse: t.pulse == Some(age),
            pulse_at: t.pulse,
            sound: t.sound,
        })
    })
}
