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

// Unverified: the prices are set by eye (against the gold of a run: 2 a plain ring-out, 6 an elite's, 20 a boss's,
// 10 a clear, about 100 by wave 5).
/// A bought reroll's price, and its rise with each bought before.
pub const REROLL_PRICE: i32 = 15;
pub const REROLL_RISE: i32 = 10;
pub const BANISH_PRICE: i32 = 20;
pub const HEAL_PRICE: i32 = 25;
pub const RELIC_PRICE: i32 = 60;
pub const CARD_PRICE: i32 = 40;
pub const SECOND_WIND_PRICE: i32 = 150;
/// The damage the heal takes off (before `apply::heal_mult`).
pub const HEAL: crate::Real = 40.0;
/// The rarity floor of the shop's card.
pub const CARD_FLOOR: super::Rarity = super::Rarity::Rare;

/// The price of `stock` now.
pub fn price(r: &GauntletRun, stock: Stock) -> i32 {
    match stock {
        Stock::Reroll => REROLL_PRICE + REROLL_RISE * r.rerolls_bought,
        Stock::Banish => BANISH_PRICE,
        Stock::Heal => HEAL_PRICE,
        Stock::Relic(_) => RELIC_PRICE,
        Stock::Card(_) => CARD_PRICE,
        Stock::SecondWind => SECOND_WIND_PRICE,
    }
}

/// The shop opened now (the intermission after a [`SHOP_AFTER`] wave's drafts): its slots stocked (a reroll, a heal,
/// a relic and a card drawn from the World's rng, Second Wind) and the phase `Phase::Shop`. A relic or a card the
/// draws cannot give, and Second Wind held or spent, is a banish instead.
pub fn open(w: &mut World) {
    let tick = w.flow.tick;
    let relic = super::relics::draw(w).map_or(Stock::Banish, Stock::Relic);
    let mut card = super::draft::draw_card(w, Some(CARD_FLOOR), &[]);
    if let Stock::Relic(rl) = relic
        && card.and_then(super::relics::of_card) == Some(rl)
    {
        card = super::draft::draw_card(w, Some(CARD_FLOOR), &[card]);
    }
    let card = card.map_or(Stock::Banish, Stock::Card);
    let r = super::run_mut(w);
    let wind = if r.second_wind || r.second_wind_used { Stock::Banish } else { Stock::SecondWind };
    let stocks = [Stock::Reroll, Stock::Heal, relic, card, wind];
    let slots = stocks.map(|stock| ShopSlot { stock, price: price(r, stock), bought: false });
    r.shop = Some(Shop { slots, opened: tick });
    r.draft = None;
    r.phase = super::Phase::Shop;
    r.phase_at = tick;
}

/// `Choice::Buy(slot)`: the slot's price paid and its stock given (a card as a pick, `apply::on_take`; a relic,
/// `relics::grant`); false (nothing done) with no shop open, a slot out of range, bought, or past the run's gold.
pub fn buy(w: &mut World, slot: u8) -> bool {
    let r = super::run(w);
    let Some(s) = r.shop.as_ref().filter(|_| r.phase == super::Phase::Shop) else { return false };
    let Some(sl) = s.slots.get(usize::from(slot)) else { return false };
    if sl.bought || r.gold < sl.price {
        return false;
    }
    let (stock, price) = (sl.stock, sl.price);
    let r = super::run_mut(w);
    r.gold -= price;
    if let Some(s) = r.shop.as_mut() {
        s.slots[usize::from(slot)].bought = true;
    }
    match stock {
        Stock::Reroll => {
            r.rerolls += 1;
            r.rerolls_bought += 1;
        }
        Stock::Banish => r.banishes += 1,
        Stock::SecondWind => r.second_wind = true,
        Stock::Heal => {
            let heal = HEAL * super::apply::heal_mult(r);
            if let Some(p) = r.player {
                crate::combat::buffs::apply_healing(w, p, heal);
            }
        }
        Stock::Relic(id) => super::relics::grant(w, id),
        Stock::Card(id) => super::take(w, id),
    }
    true
}

/// `Choice::Continue`: the shop left for the next wave's countdown; false with no shop open.
pub fn leave(w: &mut World) -> bool {
    let r = super::run(w);
    if r.shop.is_none() || r.phase != super::Phase::Shop {
        return false;
    }
    super::run_mut(w).shop = None;
    super::countdown(w);
    true
}

/// A bot seat's shop after `DRAFT_WAIT`: the slots it can pay for bought one at a time, each a draw from the World's
/// rng among those it still can, then the shop left.
pub fn bot_shop(w: &mut World) {
    loop {
        let r = super::run(w);
        let Some(s) = r.shop.as_ref() else { break };
        let can: Vec<u8> = (0u8..5)
            .filter(|&i| {
                let sl = &s.slots[usize::from(i)];
                !sl.bought && r.gold >= sl.price
            })
            .collect();
        if can.is_empty() {
            break;
        }
        let i = can[crate::modes::crowd::pick(w, can.len())];
        buy(w, i);
    }
    leave(w);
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
