//! The Gauntlet's draft (`docs/gauntlet-plan.md` "The draft"): three cards drawn from the World's rng, each place
//! by its rarity first (Common 60, Rare 28, Epic 10, Legendary 2 in 100, Lucky moving weight up: [`weights`]), then
//! a card of that rarity among the eligible ones (in the pool, the player of its kind, not banished, below its max
//! level, a relic not held), a card sharing a tag with the build weighing x1.5. A rarity with no eligible card falls
//! down a rarity (to the floor), then up; a place stays empty when no card is eligible at all. A chest's or a shop's
//! draw has a rarity floor. From wave [`CURSED_FROM`], a draft may hold one cursed card ([`CURSED_CHANCE`]) in its
//! last place. The port's own.

use crate::modes::crowd;
use crate::world::World;

use super::catalogue::{self, CardId, Rarity};
use super::{GauntletRun, apply, kinds, relics, run};

/// The rarities a draft draws, with their weight in 100, Common first.
pub const RARITIES: [(Rarity, i32); 4] =
    [(Rarity::Common, 60), (Rarity::Rare, 28), (Rarity::Epic, 10), (Rarity::Legendary, 2)];

/// The weight a Lucky level moves from Common to each rarity above it.
pub const LUCK_STEP: i32 = 2;

/// The first wave whose drafts may hold a cursed card, and the chance in 100 that one does.
pub const CURSED_FROM: i32 = 5;
// Unverified: set by eye.
pub const CURSED_CHANCE: usize = 25;

/// A card's weight among its rarity's (2), and a card sharing a tag with the build's (3: x1.5).
const WEIGHT: usize = 2;
const SYNERGY_WEIGHT: usize = 3;

/// The level of card `id` in the build (0: not taken).
pub fn level_of(r: &GauntletRun, id: CardId) -> u8 {
    r.build.iter().find(|(b, _)| *b == id).map_or(0, |&(_, l)| l)
}

/// Whether card `id` may be drawn as far as the run tells: in the run's pool (`apply::POOL`), not banished, below
/// its max level, not a relic the run holds.
pub fn eligible(r: &GauntletRun, id: CardId) -> bool {
    let Some(c) = catalogue::card_of(id) else { return false };
    apply::in_pool(id)
        && !r.banished.contains(&id)
        && level_of(r, id) < c.max_level
        && relics::of_card(id).is_none_or(|rl| !r.relics.contains(&rl))
}

/// Whether card `id` may be drawn in World `w` now: [`eligible`], the player of the card's kind (`kinds::has`), and
/// a cursed card only from wave [`CURSED_FROM`].
pub fn eligible_for(w: &World, id: CardId) -> bool {
    let r = run(w);
    let Some(c) = catalogue::card_of(id) else { return false };
    let kind = match r.player {
        Some(p) => kinds::has(w, p, c.fighters),
        None => c.fighters == catalogue::Fighters::All,
    };
    eligible(r, id) && kind && (c.rarity != Rarity::Cursed || r.wave >= CURSED_FROM)
}

/// Whether card `id` shares a synergy tag with another card of the build (its own levels count for nothing).
pub fn synergy(r: &GauntletRun, id: CardId) -> bool {
    let tags = catalogue::tags(id);
    r.build.iter().any(|&(b, _)| b != id && catalogue::tags(b).iter().any(|t| tags.contains(t)))
}

/// The cards of `rarity` eligible now and not among `taken`, in id order.
fn candidates(w: &World, rarity: Rarity, taken: &[Option<CardId>]) -> Vec<CardId> {
    catalogue::CARDS
        .iter()
        .filter(|c| c.rarity == rarity && !taken.contains(&Some(c.id)) && eligible_for(w, c.id))
        .map(|c| c.id)
        .collect()
}

/// The rarities' weights at Lucky level `luck`: [`LUCK_STEP`] a level moved from Common to each rarity above it.
// Unverified: the plan's "+2 per Luck level moved upward", read as +2 to each higher rarity.
pub fn weights(luck: u8) -> [i32; 4] {
    let step = LUCK_STEP * i32::from(luck);
    let mut v = RARITIES.map(|(_, w)| w);
    v[0] -= 3 * step;
    for x in &mut v[1..] {
        *x += step;
    }
    v
}

/// The place of rarity `floor` in [`RARITIES`] (0 for none, or a rarity no draw has).
fn floor_at(floor: Option<Rarity>) -> usize {
    floor.and_then(|f| RARITIES.iter().position(|&(r, _)| r == f)).unwrap_or(0)
}

/// The rarity of a draw `n` under `weights` (their sum's range).
pub fn rarity_in(weights: &[i32; 4], n: i32) -> usize {
    let mut acc = 0;
    for (i, &wgt) in weights.iter().enumerate() {
        acc += wgt;
        if n < acc {
            return i;
        }
    }
    weights.len() - 1
}

/// The rarity of a draw `n` in 0..100 under the base weights.
pub fn rarity_of(n: i32) -> usize {
    rarity_in(&RARITIES.map(|(_, w)| w), n)
}

/// A weighted draw among `list` (a synergy weighs more); None for an empty list.
fn pick_card(w: &mut World, list: &[CardId]) -> Option<CardId> {
    if list.is_empty() {
        return None;
    }
    let r = run(w);
    let weights: Vec<usize> = list.iter().map(|&id| if synergy(r, id) { SYNERGY_WEIGHT } else { WEIGHT }).collect();
    let mut n = crowd::pick(w, weights.iter().sum());
    for (id, wgt) in list.iter().zip(weights) {
        if n < wgt {
            return Some(*id);
        }
        n -= wgt;
    }
    unreachable!("a draw under the weights' sum")
}

/// One place's card of rarity `floor` or above: its rarity drawn, the fall back, then a weighted draw among the
/// candidates.
fn draw_one(w: &mut World, floor: Option<Rarity>, taken: &[Option<CardId>]) -> Option<CardId> {
    let lo = floor_at(floor);
    let mut wts = weights(apply::luck(run(w)));
    for x in &mut wts[..lo] {
        *x = 0;
    }
    let total = usize::try_from(wts.iter().sum::<i32>()).expect("positive weights");
    let k = rarity_in(&wts, i32::try_from(crowd::pick(w, total)).expect("under 100"));
    let order = (lo..=k).rev().chain(k + 1..RARITIES.len());
    let mut list = Vec::new();
    for i in order {
        list = candidates(w, RARITIES[i].0, taken);
        if !list.is_empty() {
            break;
        }
    }
    pick_card(w, &list)
}

/// A draft's three cards (the module's doc), no card twice.
pub fn draw(w: &mut World) -> [Option<CardId>; 3] {
    draw_floor(w, None)
}

/// A draft's three cards of rarity `floor` or above (a chest's, a shop's; None: [`RARITIES`] as they are), then the
/// cursed rule's draw from wave [`CURSED_FROM`]: one cursed card in the last place by [`CURSED_CHANCE`].
pub fn draw_floor(w: &mut World, floor: Option<Rarity>) -> [Option<CardId>; 3] {
    let mut cards = [None; 3];
    for i in 0..cards.len() {
        cards[i] = draw_one(w, floor, &cards);
    }
    if run(w).wave >= CURSED_FROM {
        let cursed = candidates(w, Rarity::Cursed, &cards);
        if !cursed.is_empty() && crowd::pick(w, 100) < CURSED_CHANCE {
            cards[2] = pick_card(w, &cursed);
        }
    }
    cards
}

/// One card of rarity `floor` or above, for a shop's slot: a draw as a draft's place (no card twice in the shop is
/// the caller's `taken`; never a cursed card); None where no card is eligible.
pub fn draw_card(w: &mut World, floor: Option<Rarity>, taken: &[Option<CardId>]) -> Option<CardId> {
    draw_one(w, floor, taken)
}
