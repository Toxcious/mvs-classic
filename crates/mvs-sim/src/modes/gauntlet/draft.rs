//! The Gauntlet's draft (`docs/gauntlet-plan.md` "The draft"): three cards drawn from the World's rng, each place
//! by its rarity first (Common 60, Rare 28, Epic 10, Legendary 2 in 100), then a card of that rarity among the
//! eligible ones, a card sharing a tag with the build weighing x1.5. A rarity with no eligible card falls down a
//! rarity (to Common), then up; a place stays empty when no card is eligible at all. The port's own.

use crate::modes::crowd;
use crate::world::World;

use super::apply;
use super::catalogue::{self, CardId, Rarity};
use super::{GauntletRun, run};

/// The rarities a draft draws, with their weight in 100, Common first.
pub const RARITIES: [(Rarity, i32); 4] =
    [(Rarity::Common, 60), (Rarity::Rare, 28), (Rarity::Epic, 10), (Rarity::Legendary, 2)];

/// A card's weight among its rarity's (2), and a card sharing a tag with the build's (3: x1.5).
const WEIGHT: usize = 2;
const SYNERGY_WEIGHT: usize = 3;

/// The level of card `id` in the build (0: not taken).
pub fn level_of(r: &GauntletRun, id: CardId) -> u8 {
    r.build.iter().find(|(b, _)| *b == id).map_or(0, |&(_, l)| l)
}

/// Whether card `id` may be drawn: in the run's pool (`apply::POOL`), not banished, below its max level.
pub fn eligible(r: &GauntletRun, id: CardId) -> bool {
    let Some(c) = catalogue::card_of(id) else { return false };
    apply::in_pool(id) && !r.banished.contains(&id) && level_of(r, id) < c.max_level
}

/// Whether card `id` shares a synergy tag with another card of the build (its own levels count for nothing).
pub fn synergy(r: &GauntletRun, id: CardId) -> bool {
    let tags = catalogue::tags(id);
    r.build.iter().any(|&(b, _)| b != id && catalogue::tags(b).iter().any(|t| tags.contains(t)))
}

/// The eligible cards of `rarity` not among `taken`, in id order.
fn candidates(r: &GauntletRun, rarity: Rarity, taken: &[Option<CardId>]) -> Vec<CardId> {
    catalogue::CARDS
        .iter()
        .filter(|c| c.rarity == rarity && eligible(r, c.id) && !taken.contains(&Some(c.id)))
        .map(|c| c.id)
        .collect()
}

/// The rarity of a draw `n` in 0..100.
pub fn rarity_of(n: i32) -> usize {
    let mut acc = 0;
    for (i, &(_, wgt)) in RARITIES.iter().enumerate() {
        acc += wgt;
        if n < acc {
            return i;
        }
    }
    RARITIES.len() - 1
}

/// One place's card: its rarity drawn, the fall back, then a weighted draw among the candidates.
fn draw_one(w: &mut World, taken: &[Option<CardId>]) -> Option<CardId> {
    let k = rarity_of(i32::try_from(crowd::pick(w, 100)).expect("under 100"));
    let order = (0..=k).rev().chain(k + 1..RARITIES.len());
    let mut list = Vec::new();
    for i in order {
        list = candidates(run(w), RARITIES[i].0, taken);
        if !list.is_empty() {
            break;
        }
    }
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

/// A draft's three cards (the module's doc), no card twice.
pub fn draw(w: &mut World) -> [Option<CardId>; 3] {
    let mut cards = [None; 3];
    for i in 0..cards.len() {
        cards[i] = draw_one(w, &cards);
    }
    cards
}

// ---- G2 seams (`docs/gauntlet-plan.md` "G2 shapes"); owner: sim-b

/// A draft's three cards of rarity `floor` or above (a chest's, a shop's; None: [`draw`]'s rarities). Today the floor
/// is not read: [`draw`].
pub fn draw_floor(w: &mut World, floor: Option<Rarity>) -> [Option<CardId>; 3] {
    let _ = floor;
    draw(w)
}

/// One card of rarity `floor` or above, for a shop's slot: a draw as a draft's place (no card twice in the shop is
/// the caller's `taken`); None where no card is eligible. Today the floor is not read.
pub fn draw_card(w: &mut World, floor: Option<Rarity>, taken: &[Option<CardId>]) -> Option<CardId> {
    let _ = floor;
    draw_one(w, taken)
}
