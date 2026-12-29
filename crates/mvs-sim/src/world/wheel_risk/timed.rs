//! Pressure Cooker's personal fuse, High Roller's shared beat and Buy Now, Pay Later's bill.
//! Only damage a fighter deals to an opponent can reset the fuse or pay down the bill.

use crate::combat::{buffs, defense, hit};
use crate::fighter::{FighterId, moves::V2};
use crate::rng::Rng;
use crate::world::own_rules::{self, Rule};
use crate::world::wheel;
use crate::{Real, State, World, math};

const PERIOD: i32 = 300;

#[derive(State, Debug, Default)]
pub struct Timed {
    /// Absolute ticks. Zero means the rule is off.
    pub fuse_at: i32,
    pub roll_at: i32,
    /// Last die face, zero before the first roll this life.
    pub face: i32,
    pub borrowed: Real,
    pub debt: Real,
    /// The tick the last of a nonzero bill was paid off.
    pub paid_at: i32,
}

fn timed(w: &mut World, slot: usize) -> &mut Timed {
    &mut w.wheel.as_mut().expect("a wheel window").risk.players[slot].timed
}

pub(super) fn begin(w: &mut World) {
    let due = w.flow.tick + PERIOD;
    let fuse = wheel::window_has(w, Rule::PressureCooker.key());
    let dice = wheel::window_has(w, Rule::HighRoller.key());
    let loan = wheel::window_has(w, Rule::BuyNowPayLater.key());
    if !fuse && !dice && !loan {
        return;
    }
    for slot in 0..w.players.len() {
        let f = w.players[slot];
        let alive = w.fighter(f).life.dead <= 0.0;
        let mut borrowed = 0.0;
        if loan && alive {
            borrowed = math::min(w.fighter(f).stats.damage, 60.0);
            buffs::apply_healing(w, f, borrowed);
        }
        *timed(w, slot) = Timed {
            fuse_at: if fuse && alive { due } else { 0 },
            roll_at: if dice { due } else { 0 },
            borrowed,
            debt: borrowed,
            ..Timed::default()
        };
    }
}

/// A fresh life gets its own full fuse and no bill. The die still lands for everyone on the same tick.
pub(super) fn spawned(w: &mut World, slot: usize) {
    let due = w.flow.tick + PERIOD;
    let fuse_at = if wheel::window_has(w, Rule::PressureCooker.key()) { due } else { 0 };
    let roll_at = if wheel::window_has(w, Rule::HighRoller.key()) {
        let risk = &w.wheel.as_ref().expect("a wheel window").risk;
        risk.players.iter().map(|p| p.timed.roll_at).find(|&at| at > 0).unwrap_or(due)
    } else {
        0
    };
    *timed(w, slot) = Timed { fuse_at, roll_at, ..Timed::default() };
}

pub(super) fn damage(w: &mut World, slot: usize, amount: Real) {
    let tick = w.flow.tick;
    let t = timed(w, slot);
    if t.fuse_at > 0 {
        t.fuse_at = tick + PERIOD;
    }
    if t.debt > 0.0 {
        t.debt = math::max(0.0, t.debt - amount);
        if t.debt == 0.0 {
            t.paid_at = tick;
            super::result(w, slot, 36).paid = true;
        }
    }
}

/// The die for one fighter at an absolute roll tick. Skipping a dead fighter changes neither the
/// other dice nor the wheel's next draw.
fn roll(seed: i32, tick: i32, slot: usize) -> i32 {
    let slot = i32::try_from(slot).expect("a player slot");
    let key = seed.wrapping_mul(65_537).wrapping_add(tick.wrapping_mul(257)).wrapping_add(slot);
    math::to_int32(Rng::new(key).int(6.0)) + 1
}

fn payout(w: &mut World, f: FighterId, face: i32) {
    match face {
        1..=3 => {
            let damage = match face {
                1 => 40.0,
                2 => 20.0,
                _ => 10.0,
            };
            hit::apply_direct_damage(w, f, damage, None);
        }
        4 => buffs::apply_healing(w, f, 20.0),
        5 => buffs::apply_healing(w, f, 40.0),
        6 => {
            buffs::apply_healing(w, f, 50.0);
            defense::add_temp_health_pack(w, f, w.lit(Rule::HighRoller.key()), 30.0, false, 0.0);
        }
        _ => unreachable!("a six-sided die"),
    }
}

pub(super) fn tick(w: &mut World) {
    let tick = w.flow.tick;
    let risk = &w.wheel.as_ref().expect("a wheel window").risk;
    let seed = risk.seed;
    for slot in 0..risk.players.len() {
        let f = w.players[slot];
        let dead = w.fighter(f).life.dead > 0.0;
        let t = timed(w, slot);
        let due = t.roll_at > 0 && tick >= t.roll_at;
        if due {
            t.roll_at += PERIOD;
        }
        if dead {
            *t = Timed { roll_at: t.roll_at, ..Timed::default() };
            continue;
        }
        // Hits for this tick have already landed. A hit right at the deadline saves the fighter.
        if t.fuse_at > 0 && tick >= t.fuse_at {
            t.fuse_at = tick + PERIOD;
            super::result(w, slot, 22).burst = true;
            own_rules::rule_hit(
                w,
                f,
                w.lit(Rule::PressureCooker.key()),
                [40.0, 2600.0, 12.0],
                V2 { x: 0.0, y: 1.0 },
                crate::name!("sfx_shared_combat_charge_hit_large"),
            );
        }
        if due {
            let face = roll(seed, tick, slot);
            timed(w, slot).face = face;
            super::result(w, slot, 54).face = face;
            payout(w, f, face);
        }
    }
}

/// Only a real window change collects the bill. A Lab reset or the end of the match discards it.
pub(super) fn end(w: &mut World) {
    if !wheel::window_has(w, Rule::BuyNowPayLater.key()) {
        return;
    }
    for slot in 0..w.players.len() {
        let f = w.players[slot];
        let debt = std::mem::take(&mut timed(w, slot).debt);
        if debt > 0.0 && w.fighter(f).life.dead <= 0.0 {
            super::result(w, slot, 30).owed = true;
            hit::apply_direct_damage(w, f, debt * 2.0, None);
        }
    }
}
