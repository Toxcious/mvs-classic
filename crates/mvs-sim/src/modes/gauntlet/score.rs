//! The Gauntlet's score and the run's end stats (`docs/gauntlet-plan.md` "The score"): a ring-out's points by its
//! enemy's tier and the wave, a wave clear's and a no-hit wave's, a combo's, a victory's and its time bonus, the
//! whole times 1.1 per cursed card; and what the end page shows (`RunStats`). The port's own: no line ports a
//! Blueprint.

use crate::Real;
use crate::fighter::FighterId;
use crate::world::World;

use super::{EnemyTier, GauntletRun};

/// An enemy of `tier` rung out after a juggle of `juggle` hits: its points in `r.score` and the end stats
/// (`RunStats::ring_outs`, `best_combo`). Owner: sim-a.
pub fn ring_out(r: &mut GauntletRun, tier: EnemyTier, juggle: i32) {
    let _ = (r, tier, juggle);
}

/// The wave's clear: its points, a no-hit wave's more (`GauntletRun::hit`). Owner: sim-a.
pub fn wave_clear(r: &mut GauntletRun) {
    let _ = r;
}

/// The run won at tick `tick`: the victory's points and its time bonus. Owner: sim-a.
pub fn victory(r: &mut GauntletRun, tick: i32) {
    let _ = (r, tick);
}

/// The run's score as shown and recorded: `r.score` times 1.1 per cursed card of the build. Owner: sim-a.
pub fn total(r: &GauntletRun) -> i32 {
    r.score
}

/// Behind a damage record (`own_rules::damage_dealt`): `damage` dealt to `f` by `dealer`; the player's hit marks the
/// wave (`GauntletRun::hit`), the player's damage dealt counts in the end stats (`RunStats::damage_dealt`). Nothing
/// outside a run. Owner: sim-a.
pub fn on_damage(w: &mut World, f: FighterId, damage: Real, dealer: Option<FighterId>) {
    let _ = (w, f, damage, dealer);
}
