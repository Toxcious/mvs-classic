//! The fighters' kinds a card may ask for (`catalogue::Fighters`, `docs/gauntlet-plan.md` "The catalogue", the G0
//! answers): Ammo from the data (an ability row with MaxCount over 1 that spends a count, Superman's chill meter
//! and Iron Giant's Bolt row out), Rage Shaggy's Comp_Pawn_Rage, Projectile, Grab and Summon a hand table per
//! character, tested against the fighters' data where the data allows (`tests_cards.rs`). The port's own: no line
//! ports a Blueprint.

use crate::fighter::FighterId;
use crate::world::World;

use super::catalogue::Fighters;

// Unverified: the hand tables are read off the fighters' moves by eye (every fighter has a projectile actor of some
// move in the data, so the actors alone do not narrow the kind).
/// The characters with a move that throws or fires a projectile of their own.
pub const PROJECTILE: &[&str] = &[
    "arya",
    "batman",
    "blackadam",
    "bugs",
    "creature",
    "garnet",
    "gizmo",
    "harley",
    "irongiant",
    "lebron",
    "marvin",
    "morty",
    "rick",
    "shaggy",
    "steven",
    "stripe",
    "tomandjerry",
    "velma",
];

/// The characters with a throw or a hold of an enemy (a grab listener or a held buff of their own in the data).
pub const GRAB: &[&str] = &["blackadam", "finn", "garnet", "irongiant", "jake", "stripe", "superman"];

/// The characters with a minion of their own (`world::pawns::spawn_minion`'s callers).
pub const SUMMON: &[&str] = &["steven", "velma"];

/// The characters with Comp_Pawn_Rage.
pub const RAGE: &[&str] = &["shaggy"];

/// The ability row icon of Superman's chill meter: a count of the enemy's, not an ammo of his.
const CHILL_ICON: &str = "UI_Debuff_Chill";

/// Whether an ability row is an ammo row: more than one count, spent by its trigger, not the chill meter (Iron
/// Giant's Bolt spends none).
pub fn ammo_row(a: &mvs_data::def::AbilityDef) -> bool {
    a.max_count > 1.0 && a.count_spent_per_trigger > 0.0 && a.icon.as_deref() != Some(CHILL_ICON)
}

/// Whether the character data `c` has an ammo row.
pub fn has_ammo(c: &mvs_data::CharData) -> bool {
    c.def.abilities.iter().any(ammo_row)
}

/// Whether the character `ch` (a character key) has kind `kind`, the data `c` its own.
pub fn of_character(ch: &str, c: &mvs_data::CharData, kind: Fighters) -> bool {
    match kind {
        Fighters::All => true,
        Fighters::Ammo => has_ammo(c),
        Fighters::Projectile => PROJECTILE.contains(&ch),
        Fighters::Grab => GRAB.contains(&ch),
        Fighters::Summon => SUMMON.contains(&ch),
        Fighters::Rage => RAGE.contains(&ch),
    }
}

/// Whether fighter `f` has kind `kind` (every fighter has `All`).
pub fn has(w: &World, f: FighterId, kind: Fighters) -> bool {
    if kind == Fighters::All {
        return true;
    }
    of_character(w.names.str(w.fighter(f).ch), w.char_data(f), kind)
}
