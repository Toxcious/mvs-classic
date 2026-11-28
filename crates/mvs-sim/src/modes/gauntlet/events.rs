//! The Gauntlet's wave events (`docs/gauntlet-plan.md` "The run": from wave 4, one per wave by chance): the run's
//! event is the third source of the port's own rules (`world::own_rules::on` and its clock, beside the set-up's
//! mutators and the wheel's window), on from its wave's start ([`begin`]) until a close after the wave's clear
//! ([`end`]). An event that is no rule of `own_rules` (Item Rain, Low Gravity) is the run's own to play (the item
//! spawner reads [`items`]; Low Gravity's world value is the flow's). The port's own: no line ports a Blueprint.

use crate::Real;
use crate::world::World;
use crate::world::own_rules::Rule;

use super::{Event, run_mut};

/// The window's length while its wave is on: longer than any wave, so a rule's rise (Rising Lava's, Flood's) and its
/// gusts (Wind's) play as in a window of their own, and its close waits for [`end`].
pub const OPEN_TICKS: i32 = 1 << 24;
/// The ticks the event stays on after its wave's clear: the longest close of the rules (Rising Lava's sink, Flood's
/// drain).
pub const CLOSE_TICKS: i32 = 180;
/// The least window an event has from its start: twice the longest rise, so that a window cut short by an early
/// clear keeps the rise and the close the rules give a longer one.
// Unverified: set by the rules' own lengths, not by play.
pub const MIN_TICKS: i32 = 1200;

/// The port's own rule an event turns on, None for an event the run plays itself (Item Rain, Low Gravity).
pub fn rule(e: Event) -> Option<Rule> {
    Some(match e {
        Event::BombRain => Rule::BombRain,
        Event::ProjectileParty => Rule::ProjectileParty,
        Event::BlackHole => Rule::BlackHole,
        Event::IceRink => Rule::IceRink,
        Event::Wind => Rule::Wind,
        Event::RisingLava => Rule::LavaFloor,
        Event::Featherweight => Rule::Featherweight,
        Event::Ghosts => Rule::Ghosts,
        Event::Flood => Rule::Flood,
        Event::ItemRain | Event::LowGravity => return None,
    })
}

/// The run's event as `own_rules` reads it: its rule, the tick it came on and its window's length (open while its
/// wave is on, [`OPEN_TICKS`]; set at [`end`]). None outside a run, with no event or one that is no rule.
pub fn window(w: &World) -> Option<(Rule, i32, i32)> {
    let r = w.gauntlet.as_deref()?;
    let rule = rule(r.event?)?;
    let len = r.event_end.map_or(OPEN_TICKS, |end| end - r.event_at);
    Some((rule, r.event_at, len))
}

/// Event `e` on from now (a wave's start): the rules' clocks start at this tick.
pub fn begin(w: &mut World, e: Event) {
    let tick = w.flow.tick;
    let r = run_mut(w);
    r.event = Some(e);
    r.event_at = tick;
    r.event_end = None;
}

/// The wave's clear: its event's window closes [`CLOSE_TICKS`] from now, and no sooner than [`MIN_TICKS`] from its
/// start. Nothing with no event or one already closing.
pub fn end(w: &mut World) {
    let tick = w.flow.tick;
    let r = run_mut(w);
    if r.event.is_some() && r.event_end.is_none() {
        r.event_end = Some(r.event_at + (tick - r.event_at + CLOSE_TICKS).max(MIN_TICKS));
    }
}

/// The event of wave `run(w).wave` drawn at its countdown's start, or None (no event this wave). Owner: sim-a (the
/// plan's chance by the curve's row, the World's rng).
pub fn draw(w: &mut World) -> Option<Event> {
    let _ = w;
    None
}

/// The run's item spawner's list and period while an event drives it (Item Rain, Bomb Rain, Projectile Party: the
/// item classes and the seconds between two drops), read by the spawner (`relics::spawn_pass`) over the relics'
/// pool; None while no such event is on. Owner: sim-a.
pub fn items(w: &World) -> Option<(&'static [&'static str], Real)> {
    let _ = w;
    None
}
