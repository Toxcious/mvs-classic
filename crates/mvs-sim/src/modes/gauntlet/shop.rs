//! The Gauntlet's shop (`docs/gauntlet-plan.md` "The economy"): after waves [`SHOP_AFTER`], five slots bought with
//! the run's gold through `Choice::Buy`, left through `Choice::Continue`: more rerolls (two free a run, then a price
//! that rises), a heal, a relic (`relics`), a card of a rarity floor (`draft::draw_card`) and Second Wind (the one
//! extra life, once a run). The port's own: no line ports a Blueprint.

use crate::State;
use crate::world::World;

use super::catalogue::CardId;
use super::relics::RelicId;
use super::{CardView, GauntletRun};

/// The waves whose clear opens the shop.
pub const SHOP_AFTER: [i32; 3] = [5, 10, 15];

/// The slots of a shop.
pub const SLOTS: usize = 5;

/// What a shop's slot sells.
#[derive(State, Copy, PartialEq, Eq, Debug, Default)]
pub enum Stock {
    /// One more draft reroll.
    #[default]
    Reroll,
    /// One more draft banish.
    Banish,
    /// Damage off the player.
    Heal,
    /// A relic (`relics`).
    Relic(RelicId),
    /// A card, as a draft's pick of it.
    Card(CardId),
    /// The one extra life (`GauntletRun::second_wind`).
    SecondWind,
}

impl Stock {
    /// The slot's stable word key (the UI's names; a relic's or a card's own name is its key, `relics::key`,
    /// `catalogue::key`).
    pub fn key(self) -> &'static str {
        match self {
            Stock::Reroll => "reroll",
            Stock::Banish => "banish",
            Stock::Heal => "heal",
            Stock::Relic(_) => "relic",
            Stock::Card(_) => "card",
            Stock::SecondWind => "second_wind",
        }
    }
}

/// One slot: what it sells, its price in gold, and whether it was bought (a bought slot stays, shown sold).
#[derive(State, Debug, Default)]
pub struct ShopSlot {
    pub stock: Stock,
    pub price: i32,
    pub bought: bool,
}

/// An open shop: its slots, stocked at its opening.
#[derive(State, Debug, Default)]
pub struct Shop {
    pub slots: [ShopSlot; SLOTS],
    /// The tick it opened at.
    pub opened: i32,
}

/// A slot as the UI shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ShopSlotView {
    pub stock: Stock,
    /// A card slot's card as a draft shows it.
    pub card: Option<CardView>,
    pub price: u32,
    pub bought: bool,
    /// The run has the gold for it (and it is not bought).
    pub affordable: bool,
}

/// The open shop as the UI shows it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ShopView {
    pub slots: [ShopSlotView; SLOTS],
}

/// Whether the clear of wave `wave` opens the shop.
pub fn after(wave: i32) -> bool {
    SHOP_AFTER.contains(&wave)
}

/// The shop opened now (the intermission after a [`SHOP_AFTER`] wave's drafts): its slots stocked (prices, the
/// relic's and the card's draws from the World's rng) and the phase `Phase::Shop`. Owner: sim-a.
pub fn open(w: &mut World) {
    let _ = w;
}

/// `Choice::Buy(slot)`: the slot's price paid and its stock given (a card as a pick, `apply::on_take`; a relic,
/// `relics::grant`); false (nothing done) with no shop open, a slot out of range, bought, or past the run's gold.
/// Owner: sim-a.
pub fn buy(w: &mut World, slot: u8) -> bool {
    let _ = (w, slot);
    false
}

/// `Choice::Continue`: the shop left for the next wave's countdown; false with no shop open. Owner: sim-a.
pub fn leave(w: &mut World) -> bool {
    let _ = w;
    false
}

/// The open shop as the UI shows it, None with none open.
pub fn view(r: &GauntletRun) -> Option<ShopView> {
    let s = r.shop.as_ref()?;
    let gold = r.gold;
    Some(ShopView {
        slots: std::array::from_fn(|i| {
            let slot = &s.slots[i];
            ShopSlotView {
                stock: slot.stock,
                card: match slot.stock {
                    Stock::Card(id) => Some(super::card_view(r, id)),
                    _ => None,
                },
                price: super::count(slot.price),
                bought: slot.bought,
                affordable: !slot.bought && gold >= slot.price,
            }
        }),
    })
}
