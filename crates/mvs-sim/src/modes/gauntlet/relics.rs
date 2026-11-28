//! The Gauntlet's relics and the run's item pool (`docs/gauntlet-plan.md` "The economy"): a relic is the run's
//! unlock, from a card (the catalogue's relic rows) or the shop; each adds items to the run's pool, which starts
//! empty, and the run's spawner drops from it through the item area (`world::items::spawn_area_item`) every
//! [`EVERY`] seconds (faster with Supply Drop). An event that drives the spawner (`events::items`) takes its place
//! while it is on. The port's own: no line ports a Blueprint.

use crate::modes::crowd;
use crate::world::World;
use crate::world::items::{actor_of_class, area_item_src, find_random_spawn_point, spawn_area_item};
use crate::{Real, State};

use super::catalogue::CardId;
use super::{GauntletRun, events, run, run_mut};

/// A relic: the row of its card in the catalogue (`catalogue::CardId`), stable as a card's id is.
#[derive(State, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct RelicId(pub u16);

/// One relic.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Relic {
    pub id: RelicId,
    /// The stable word key (its card's, `catalogue::key`).
    pub key: &'static str,
    /// The item classes it adds to the run's pool.
    pub items: &'static [&'static str],
    /// Its factor on the spawner's period (Supply Drop's under 1).
    pub every: Real,
}

/// The spawner's period with no relic that changes it (seconds).
// Unverified: the plan's first set, not yet tuned by play.
pub const EVERY: Real = 15.0;

/// Every relic, by id: Demolition's Dynamite and Proximity Mines, Supply Drop's Heal Large and its spawner twice as
/// often, Snowfall's Snowballs and Bounce Pad.
// Unverified: Supply Drop's factor is set by eye.
pub const RELICS: &[Relic] = &[
    Relic { id: RelicId(59), key: "demolition", items: &["Item_Dynamite_C", "Item_ProximityMine_C"], every: 1.0 },
    Relic { id: RelicId(60), key: "supply_drop", items: &["Item_LargeHeal_C"], every: 0.5 },
    Relic { id: RelicId(61), key: "snowfall", items: &["Item_Snowball_C", "Item_BouncePad_C"], every: 1.0 },
];

/// The relic of `id`, or None for an id no row has.
pub fn relic_of(id: RelicId) -> Option<&'static Relic> {
    RELICS.iter().find(|r| r.id == id)
}

/// The relic's stable word key; panics for an id no row has (an id the sim made is always a row's).
pub fn key(id: RelicId) -> &'static str {
    relic_of(id).unwrap_or_else(|| panic!("gauntlet: no relic {}", id.0)).key
}

/// The relic card `id` is, None for a card that is no relic.
pub fn of_card(id: CardId) -> Option<RelicId> {
    relic_of(RelicId(id.0)).map(|r| r.id)
}

/// Relic `id` given to the run (a card's take, a shop's buy): in `GauntletRun::relics` once, its items in the pool
/// from now. Owner: sim-b (what else a relic does at its grant).
pub fn grant(w: &mut World, id: RelicId) {
    let Some(r) = w.gauntlet.as_deref_mut() else { return };
    if !r.relics.contains(&id) {
        r.relics.push(id);
    }
}

/// A relic the run does not hold, for a shop's slot, drawn from the World's rng; None when it holds them all.
pub fn draw(w: &mut World) -> Option<RelicId> {
    let r = run(w);
    let free: Vec<RelicId> = RELICS.iter().map(|rl| rl.id).filter(|id| !r.relics.contains(id)).collect();
    if free.is_empty() {
        return None;
    }
    Some(free[crowd::pick(w, free.len())])
}

/// The run's item pool: the items of its relics, in their grant order, each once.
pub fn pool(r: &GauntletRun) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = Vec::new();
    for item in r.relics.iter().filter_map(|&id| relic_of(id)).flat_map(|rl| rl.items.iter().copied()) {
        if !v.contains(&item) {
            v.push(item);
        }
    }
    v
}

/// The spawner's period now (seconds): [`EVERY`] times the relics' factors.
pub fn every(r: &GauntletRun) -> Real {
    r.relics.iter().filter_map(|&id| relic_of(id)).fold(EVERY, |e, rl| e * rl.every)
}

/// The latent pass's spawner: an item of the pool and of an event's list (`events::items`, merged) dropped at a
/// random point of the stage's item area (`world::items::find_random_spawn_point`, the World's rng) through
/// `spawn_area_item` once its period has passed (`GauntletRun::items_next`; the shorter of the relics' and the
/// event's); nothing while both lists are empty. The first drop comes a period after the list first has an item.
// Unverified: the merge and the shorter period are the port's reading of "the pool merges the event's items".
pub fn spawn_pass(w: &mut World) {
    let tick = w.flow.tick;
    let ev = events::items(w);
    let r = run(w);
    if r.items_next != 0 && tick < r.items_next {
        return;
    }
    let mut list = pool(r);
    for &it in ev.map_or(&[][..], |(items, _)| items) {
        if !list.contains(&it) {
            list.push(it);
        }
    }
    if list.is_empty() {
        return;
    }
    let period = ev.map_or(every(r), |(_, s)| crate::math::min(s, every(r)));
    let wait = crate::math::to_int32(crate::fighter::common::latent_frames(period)).max(1);
    if r.items_next == 0 {
        run_mut(w).items_next = tick + wait;
        return;
    }
    if tick < r.items_next {
        return;
    }
    run_mut(w).items_next = tick + wait;
    let it = list[crowd::pick(w, list.len())];
    let Some(cls) = w.names.get(it) else { return };
    let Some(src) = area_item_src(w, cls) else {
        crate::fighter::common::warn_text(w, &format!("Gauntlet relics: item class {it} not ported (skipped)"));
        return;
    };
    let Some(area) = actor_of_class(w) else { return };
    let at = find_random_spawn_point(w, &area);
    spawn_area_item(w, cls, src, 0.0 - at[1], at[2]);
}
