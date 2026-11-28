//! The Gauntlet's chests (`docs/gauntlet-plan.md` "The economy"): an elite's or a boss's ring-out may drop a gold box
//! at its drop point; the player's touch takes it, and each chest taken opens a draft of a rarity floor
//! ([`FLOOR`], `draft::draw_floor`) in the next intermission. The port's own: no line ports a Blueprint.

use crate::world::World;
use crate::{Real, State};

use super::EnemyTier;
use super::catalogue::Rarity;

/// The rarity floor of a chest's draft.
pub const FLOOR: Rarity = Rarity::Rare;

/// A chest on the stage: where it lies (sim plane) and the tick it dropped at.
#[derive(State, Debug, Default)]
pub struct Chest {
    pub at: (Real, Real),
    pub dropped: i32,
}

/// An enemy of `tier` rung out at `at` (sim plane): a chest dropped there by the tier's chance (an elite's, a boss's;
/// Lucky's more, `apply::luck`), from the World's rng. Owner: sim-a.
pub fn on_ring_out(w: &mut World, tier: EnemyTier, at: (Real, Real)) {
    let _ = (w, tier, at);
}

/// The latent pass's touch: a chest the player touches leaves the stage and banks a chest's draft
/// (`GauntletRun::chests`). Owner: sim-a.
pub fn touch_pass(w: &mut World) {
    let _ = w;
}
