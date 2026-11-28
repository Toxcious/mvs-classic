//! The fighters' kinds a card may ask for (`catalogue::Fighters`, `docs/gauntlet-plan.md` "The catalogue", the G0
//! answers): Ammo from the data (an ability row with MaxCount over 1, Superman's chill meter and Iron Giant's Bolt
//! row out), Rage Shaggy's Comp_Pawn_Rage, Projectile, Grab and Summon a hand table per character, tested against
//! the montages' actor classes where the data allows. The port's own: no line ports a Blueprint.

use crate::fighter::FighterId;
use crate::world::World;

use super::catalogue::Fighters;

/// Whether fighter `f` has kind `kind` (every fighter has `All`). Owner: sim-b (today only `All` is true, and the
/// pool holds no card of another kind).
pub fn has(w: &World, f: FighterId, kind: Fighters) -> bool {
    let _ = (w, f);
    kind == Fighters::All
}
