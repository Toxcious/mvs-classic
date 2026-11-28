//! The Gauntlet's chests (`docs/gauntlet-plan.md` "The economy"): an elite's or a boss's ring-out always drops a
//! gold box, a plain enemy's by chance ([`PLAIN_CHANCE`], Lucky's [`LUCK_CHANCE`] a level more), at its drop point:
//! where it left the blast box, brought back over the stage (the box of the enemies' starts). The player's touch in
//! a Fight takes it, and each chest taken opens a draft of a rarity floor ([`FLOOR`], `draft::draw_floor`) in the
//! next intermission, after the levels' drafts; a wave's clear banks every chest still on the stage.
//! The port's own: no line ports a Blueprint.

use crate::world::World;
use crate::{Real, State};

use super::catalogue::Rarity;
use super::{EnemyTier, GauntletRun, apply, director, run, run_mut};

/// The rarity floor of a chest's draft.
pub const FLOOR: Rarity = Rarity::Rare;

// Unverified: the chances and the touch's reach are set by eye.
/// A plain enemy's chance in 100 of a chest, and the more of each Lucky level.
pub const PLAIN_CHANCE: i32 = 2;
pub const LUCK_CHANCE: i32 = 3;
/// How near the player's body a chest is touched (sim units, along x and y).
pub const TOUCH_X: Real = 150.0;
pub const TOUCH_Y: Real = 200.0;

/// A chest on the stage: where it lies (sim plane) and the tick it dropped at.
#[derive(State, Debug, Default)]
pub struct Chest {
    pub at: (Real, Real),
    pub dropped: i32,
}

/// Whether a ring-out of `tier` drops a chest on a draw `n` of `0..100` with Lucky at `luck`.
pub fn drops(tier: EnemyTier, luck: u8, n: i32) -> bool {
    tier != EnemyTier::Plain || n < PLAIN_CHANCE + LUCK_CHANCE * i32::from(luck)
}

/// An enemy of `tier` rung out at `at` (sim plane): a chest dropped at its drop point by the tier's chance, from the
/// World's rng (an elite's and a boss's draw nothing).
pub fn on_ring_out(w: &mut World, tier: EnemyTier, at: (Real, Real)) {
    let n = if tier == EnemyTier::Plain { director::pct(w) } else { 0 };
    if !drops(tier, apply::luck(run(w)), n) {
        return;
    }
    use crate::math::{max, min};
    let p = &run(w).points;
    let lo = p.iter().fold((Real::MAX, Real::MAX), |a, b| (min(a.0, b.0), min(a.1, b.1)));
    let hi = p.iter().fold((Real::MIN, Real::MIN), |a, b| (max(a.0, b.0), max(a.1, b.1)));
    let at = (min(max(at.0, lo.0), hi.0), min(max(at.1, lo.1), hi.1));
    let dropped = w.flow.tick;
    run_mut(w).drops.push(Chest { at, dropped });
}

/// A wave's clear: every chest still on the stage banked, its draft in this intermission.
pub fn bank_all(r: &mut GauntletRun) {
    r.chests += i32::try_from(r.drops.len()).expect("a few chests");
    r.drops.clear();
}

/// The latent pass's touch: each chest the player touches leaves the stage and banks a chest's draft
/// (`GauntletRun::chests`).
pub fn touch_pass(w: &mut World) {
    let r = run(w);
    let Some(p) = r.player.filter(|_| !r.drops.is_empty()) else { return };
    let b = &w.fighter(p).body;
    let (x, y) = (b.x, b.y);
    let r = run_mut(w);
    let before = r.drops.len();
    r.drops.retain(|c| (c.at.0 - x).abs() > TOUCH_X || (c.at.1 - y).abs() > TOUCH_Y);
    r.chests += i32::try_from(before - r.drops.len()).expect("a few chests");
}
