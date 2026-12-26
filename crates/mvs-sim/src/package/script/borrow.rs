//! Public melee rows are compiled into the recipient at match setup.
//! Selecting one never runs a donor callback or reads its private state.
use super::{Binding, FighterId, Move, State, World, fighter, instance};

#[derive(Clone, Debug)]
pub(in crate::package) struct Borrowed {
    pub donor: String,
    pub slot: i32,
    pub entry: Move,
    pub details: crate::package::debug::Move,
}

// Immutable row indices belong to this match revision. Restoring a cast
// must also restore which local move supplies its guest identity and clip.
#[derive(Debug, State, Copy)]
pub(super) struct Alias {
    pub entry: usize,
    fallback: u32,
}

fn donor(w: &World, f: FighterId, other: FighterId) -> Option<&str> {
    if other == f || !w.players.contains(&other) || w.fighter(other).life.dead != 0. {
        return None;
    }
    Some(w.names.str(w.fighter(other).ch))
}

pub(super) fn describe(w: &World, f: FighterId, other: FighterId, binding: &Binding, out: &mut [i32; 4]) {
    let Some(key) = donor(w, f, other) else { return };
    for row in &binding.borrowed {
        if row.donor == key {
            out[usize::try_from(row.slot - 1).expect("validated slot")] = if row.entry.air { 2 } else { 1 };
        }
    }
}

pub(super) fn select(w: &World, f: FighterId, binding: &Binding, order: mvs_script::BorrowOrder) -> Option<Alias> {
    let other = w.by_id(order.id)?;
    let key = donor(w, f, other)?;
    if w.fighter(other).stats.kos != order.stock {
        return None;
    }
    let air = fighter::in_air(w, f);
    let entry =
        binding.borrowed.iter().position(|row| row.donor == key && row.slot == order.slot && row.entry.air == air)?;
    Some(Alias { entry, fallback: order.fallback })
}

/// Borrowed gameplay keeps the recipient's local clip and move signals.
pub fn presented_montage<'a>(w: &'a World, f: FighterId, montage: &'a str) -> &'a str {
    if let Some(s) = instance(w, f)
        && let Some(alias) = s.borrowed_as
        && s.binding.borrowed[alias.entry].entry.row.attack_montage == montage
    {
        return &s.binding.names[alias.fallback as usize];
    }
    montage
}

/// Trials and the inspector use actual borrowed timing, not the clip length.
pub fn borrowed_details<'a>(w: &'a World, f: FighterId, montage: &str) -> Option<&'a crate::package::debug::Move> {
    let s = instance(w, f)?;
    let row = &s.binding.borrowed[s.borrowed_as?.entry];
    (row.entry.row.attack_montage == montage).then_some(&row.details)
}
