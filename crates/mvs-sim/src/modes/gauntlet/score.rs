//! The Gauntlet's score and the run's end stats (`docs/gauntlet-plan.md` "The score"): a ring-out's points by its
//! enemy's tier and the wave, a wave clear's and a no-hit wave's, a combo's, a victory's and its time bonus, the
//! whole times 1.1 per cursed card; and what the end page shows (`RunStats`). The port's own: no line ports a
//! Blueprint.
//!
//! The plan's sums, in whole points: a ring-out 10 x its tier (1 plain, 3 elite, 10 boss) x (1 + wave / 10), plus 5
//! a hit of its juggle; a clear 50 x the wave, 100 more with no hit taken; a victory 2000, and 2 a second under 30
//! minutes of run time.
// Unverified: the plan's sums, set by eye.

use crate::Real;
use crate::fighter::FighterId;
use crate::world::World;

use super::catalogue::{self, Rarity};
use super::{EnemyTier, GauntletRun};

pub const RING_OUT: i32 = 10;
pub const COMBO: i32 = 5;
pub const CLEAR: i32 = 50;
pub const NO_HIT: i32 = 100;
pub const VICTORY: i32 = 2000;
/// The time bonus's ticks (30 minutes) and its points a second under them.
pub const PAR_TICKS: i32 = 30 * 60 * 60;
pub const PER_SECOND: i32 = 2;

/// The multiplier of an enemy's tier: XP, gold and points (1 plain, 3 an elite, 10 a boss).
pub fn tier_mult(tier: EnemyTier) -> i32 {
    match tier {
        EnemyTier::Plain => 1,
        EnemyTier::Elite(_) => 3,
        EnemyTier::Boss => 10,
    }
}

/// A ring-out's points on wave `wave` (the module's doc), its juggle's apart.
pub fn ring_out_points(tier: EnemyTier, wave: i32) -> i32 {
    // (10 x t x (1 + wave / 10) = t x (10 + wave))
    RING_OUT * tier_mult(tier) * (10 + wave) / 10
}

/// An enemy of `tier` rung out after a juggle of `juggle` hits: its points in `r.score` and the end stats
/// (`RunStats::ring_outs`, `best_combo`, `elites`, `bosses`).
pub fn ring_out(r: &mut GauntletRun, tier: EnemyTier, juggle: i32) {
    let juggle = juggle.max(0);
    r.score += ring_out_points(tier, r.wave) + COMBO * juggle;
    let s = &mut r.stats;
    s.ring_outs += 1;
    s.best_combo = s.best_combo.max(juggle);
    match tier {
        EnemyTier::Elite(_) => s.elites += 1,
        EnemyTier::Boss => s.bosses += 1,
        EnemyTier::Plain => {}
    }
}

/// The wave's clear: its points, a no-hit wave's more (`GauntletRun::hit`, counted in `RunStats::no_hit_waves`).
pub fn wave_clear(r: &mut GauntletRun) {
    r.score += CLEAR * r.wave;
    if !r.hit {
        r.score += NO_HIT;
        r.stats.no_hit_waves += 1;
    }
}

/// The run won at tick `tick`: the victory's points and its time bonus.
pub fn victory(r: &mut GauntletRun, tick: i32) {
    r.score += VICTORY + (PAR_TICKS - tick).max(0) / 60 * PER_SECOND;
}

/// The cursed cards of the build.
pub fn cursed(r: &GauntletRun) -> u32 {
    let n = r.build.iter().filter(|(id, _)| catalogue::card_of(*id).is_some_and(|c| c.rarity == Rarity::Cursed));
    u32::try_from(n.count()).unwrap_or(u32::MAX)
}

/// The run's score as shown and recorded: `r.score` times 1.1 per cursed card of the build, rounded down at each.
pub fn total(r: &GauntletRun) -> i32 {
    let s = (0..cursed(r)).fold(i64::from(r.score), |s, _| (s * 11 / 10).min(i64::from(i32::MAX)));
    i32::try_from(s).unwrap_or(i32::MAX)
}

/// Behind a damage record (`own_rules::damage_dealt`): `damage` dealt to `f` by `dealer`; the player's hit marks the
/// wave (`GauntletRun::hit`), the player's damage dealt to another counts in the end stats
/// (`RunStats::damage_dealt`). Nothing outside a run, nor for no damage.
pub fn on_damage(w: &mut World, f: FighterId, damage: Real, dealer: Option<FighterId>) {
    let Some(r) = w.gauntlet.as_deref_mut() else { return };
    if damage <= 0.0 || r.player.is_none() {
        return;
    }
    if r.player == Some(f) {
        r.hit = true;
    } else if dealer.is_some() && dealer == r.player {
        r.stats.damage_dealt += damage;
    }
}
