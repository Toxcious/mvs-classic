//! Offline Lab fighter powers. A toggle supplies a resource again after use. A one-shot runs only on command.
//! The roster comes from the bound pawn state, so a minion cannot inherit its summoner's powers.
mod actions;
#[cfg(test)]
mod tests;

use super::{Command, Target};
use crate::chars::CharState;
use crate::fighter::FighterId;
use crate::world::World;
use indexmap::IndexMap;

#[derive(Clone, Debug, Default)]
pub struct State {
    active: IndexMap<FighterId, Vec<&'static str>>,
}

/// Stable order within each fighter for menu rows and saved commands.
pub fn names(w: &World, f: FighterId) -> &'static [&'static str] {
    let Some(me) = w.fighters.get(f) else { return &[] };
    match &me.cs {
        CharState::Shaggy(_) => &["rage", "sandwich"],
        CharState::Finn(_) => &["wallet", "shop", "coins", "spend"],
        CharState::Batman(_) => &["batarang", "bomb"],
        CharState::Bugs(_) => &["bugs"],
        CharState::IronGiant(_) => &["giant_rage", "bolts", "bolt_gate"],
        CharState::Lebron(_) => &["ball", "return_ball"],
        CharState::Morty(_) => &["grenades", "volley"],
        CharState::TomAndJerry(_) => &["jerry", "tom_ammo"],
        CharState::Creature(_) => &["reindog"],
        CharState::Arya(_) => &["dagger"],
        CharState::BlackAdam(_) => &["field"],
        CharState::Garnet(_) => &["song", "verse"],
        CharState::Gizmo(_) => &["arrows", "popcorn"],
        CharState::Harley(_) => &["harley"],
        CharState::Jake(_) => &["stretch"],
        CharState::Marvin(_) => &["ufo"],
        CharState::Rick(_) => &["meeseeks"],
        CharState::Steven(_) => &["shields"],
        CharState::Stripe(_) => &["gun"],
        CharState::Superman(_) => &["ice"],
        CharState::Taz(_) => &["tasty"],
        CharState::Velma(_) => &["evidence"],
        CharState::WonderWoman(_) => &["bracer", "bracer_step"],
        CharState::Package(_) if !me.abilities.abilities.is_empty() => &["resources"],
        _ => &[],
    }
}

pub fn instant(key: &str) -> bool {
    matches!(
        key,
        "ball"
            | "jerry"
            | "dagger"
            | "field"
            | "ufo"
            | "meeseeks"
            | "ice"
            | "tasty"
            | "evidence"
            | "coins"
            | "spend"
            | "verse"
            | "bracer_step"
    )
}

fn has(w: &World, f: FighterId, key: &str) -> bool {
    w.sandbox.as_ref().and_then(|s| s.powers.active.get(&f)).is_some_and(|v| v.contains(&key))
}

pub fn enabled(w: &World, f: FighterId, index: usize) -> bool {
    names(w, f).get(index).is_some_and(|key| has(w, f, key))
}

/// Powers that change how a move behaves use the toggle as their readout.
pub fn readout(w: &World, f: FighterId, index: usize) -> Option<i32> {
    actions::value(w, f, names(w, f).get(index)?)
}

pub fn saved(w: &World, f: FighterId, target: Target) -> Vec<Command> {
    names(w, f)
        .iter()
        .enumerate()
        .filter(|(_, key)| has(w, f, key))
        .map(|(i, _)| Command::Power(target, i, true))
        .collect()
}

pub fn set(w: &mut World, f: FighterId, index: usize, on: bool) -> Result<(), String> {
    let key = *names(w, f).get(index).ok_or("Power unavailable for this fighter")?;
    if w.sandbox.is_none() {
        return Err("Lab Tools are off".into());
    }
    if on {
        actions::apply(w, f, key)?;
    }
    if instant(key) {
        return Ok(());
    }
    if !on && has(w, f, key) {
        actions::clear(w, f, key);
    }
    if let Some(s) = &mut w.sandbox {
        let v = s.powers.active.entry(f).or_default();
        v.retain(|&k| k != key);
        if on {
            v.push(key);
        }
        if v.is_empty() {
            s.powers.active.shift_remove(&f);
        }
    }
    Ok(())
}

pub fn forget(w: &mut World, f: FighterId) {
    if let Some(s) = &mut w.sandbox
        && let Some(v) = s.powers.active.shift_remove(&f)
        && w.fighters.get(f).is_some()
    {
        for key in v {
            actions::clear(w, f, key);
        }
    }
}

pub(crate) fn bolt_gate(w: &World, f: FighterId) -> bool {
    has(w, f, "bolt_gate")
}

pub(crate) fn hold_stretch(w: &World, f: FighterId) -> bool {
    has(w, f, "stretch")
}

pub(crate) fn extra_objects(w: &World, f: FighterId) -> bool {
    w.sandbox.as_ref().and_then(|s| s.powers.active.get(&f)).is_some_and(|v| {
        v.iter().any(|&k| matches!(k, "bugs" | "reindog" | "batarang" | "volley" | "popcorn" | "harley"))
    })
}

pub(crate) fn volley(w: &World, f: FighterId) -> bool {
    has(w, f, "volley")
}

pub(super) fn before(_w: &mut World) {}

pub(super) fn after(w: &mut World) {
    if w.sandbox.as_ref().is_none_or(|s| s.powers.active.is_empty()) {
        return;
    }
    // A departed bot's arena slot can outlive it while its projectiles wind down.
    for f in super::fighters(w) {
        if w.fighter(f).life.dead > 0.0 {
            continue;
        }
        for &key in names(w, f) {
            if has(w, f, key) {
                let _ = actions::apply(w, f, key);
            }
        }
    }
}
