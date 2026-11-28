//! The Gauntlet's wave events (`docs/gauntlet-plan.md` "The run": from wave 4, one per wave by chance): the run's
//! event is the third source of the port's own rules (`world::own_rules::on` and its clock, beside the set-up's
//! mutators and the wheel's window), on from its wave's start ([`begin`]) until a close after the wave's clear
//! ([`end`]). An event that is no rule of `own_rules` is the run's own to play: Item Rain through the run's item
//! spawner ([`items`], which Bomb Rain and Projectile Party drive too), Low Gravity as the build's mutator buff on
//! every fighter of the match while it is on ([`LOW_GRAVITY`]). The port's own: no line ports a Blueprint.

use crate::Real;
use crate::world::World;
use crate::world::own_rules::{self, Rule};

use super::{Event, director, run, run_mut};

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

/// The events a wave draws from, each as likely.
pub const ALL: [Event; 11] = [
    Event::ItemRain,
    Event::BombRain,
    Event::ProjectileParty,
    Event::BlackHole,
    Event::IceRink,
    Event::Wind,
    Event::RisingLava,
    Event::LowGravity,
    Event::Featherweight,
    Event::Ghosts,
    Event::Flood,
];

/// Low Gravity's buff: the build's mutator class, on every fighter while the event is on.
pub const LOW_GRAVITY: &str = "Mutator_LowGravity_C";

// Unverified: the item events' periods are set by eye (Projectile Party's is the wheel's own rule's).
/// Item Rain's seconds between two drops (the thrown items, faster than Projectile Party).
pub const ITEM_RAIN_EVERY: Real = 1.0;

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

/// Whether the run's event is on now: its window open, or closing and not yet closed.
pub fn on_now(w: &World) -> bool {
    w.gauntlet.as_deref().is_some_and(|r| r.event.is_some() && r.event_end.is_none_or(|end| w.flow.tick < end))
}

/// Whether Low Gravity is on now.
pub fn low_gravity(w: &World) -> bool {
    on_now(w) && run(w).event == Some(Event::LowGravity)
}

/// Event `e` on from now (a wave's start): the rules' clocks start at this tick; Low Gravity's buff on every fighter.
pub fn begin(w: &mut World, e: Event) {
    let tick = w.flow.tick;
    let r = run_mut(w);
    r.event = Some(e);
    r.event_at = tick;
    r.event_end = None;
    if e == Event::LowGravity {
        for f in crate::world::pawns::match_fighters(w) {
            director::mutator(w, f, LOW_GRAVITY);
        }
    }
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

/// The latent pass: a closing event's window over leaves the run (Low Gravity's buff off every fighter, its gravity
/// back).
pub fn pass(w: &mut World) {
    let r = run(w);
    let Some(e) = r.event else { return };
    if r.event_end.is_none_or(|end| w.flow.tick < end) {
        return;
    }
    let r = run_mut(w);
    r.event = None;
    r.event_end = None;
    if e == Event::LowGravity {
        let cls = w.lit(LOW_GRAVITY);
        for f in crate::world::pawns::match_fighters(w) {
            crate::combat::buffs::remove_buff(w, f, Some(cls), None);
            crate::fighter::moves::clear_gravity_override(w, f);
        }
    }
}

/// The event of the wave on drawn at its start, or None (no event this wave): the row's chance
/// (`director::Row::event`), then one of [`ALL`], from the World's rng. None while the last wave's event still closes.
pub fn draw(w: &mut World) -> Option<Event> {
    let chance = director::curve(run(w).wave).event;
    if chance <= 0 || run(w).event.is_some() {
        return None;
    }
    if director::pct(w) >= chance {
        return None;
    }
    Some(ALL[crate::modes::crowd::pick(w, ALL.len())])
}

/// The run's item spawner's list and period while an event drives it (Item Rain, Bomb Rain, Projectile Party: the
/// item classes and the seconds between two drops), read by the spawner (`relics::spawn_pass`) over the relics'
/// pool; None while no such event is on.
pub fn items(w: &World) -> Option<(&'static [&'static str], Real)> {
    if !on_now(w) {
        return None;
    }
    match run(w).event? {
        Event::ItemRain => Some((&own_rules::THROWN, ITEM_RAIN_EVERY)),
        e @ (Event::BombRain | Event::ProjectileParty) => {
            rule(e).and_then(Rule::items).map(|list| (list, own_rules::ITEMS_EVERY))
        }
        _ => None,
    }
}
