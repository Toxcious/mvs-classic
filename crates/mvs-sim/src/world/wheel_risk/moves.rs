//! Showoff and Trick Shot. A hit frame or a projectile carries the attack count from when the
//! move started, so a delayed hit can still earn the right symbol after landing or starting another move.

use super::{FighterId, Rule, State, World, active, wheel, wheel_combat};
use crate::actors::ActorRef;
use crate::combat::{buffs, hit};
use crate::fighter::{anim::taunt_branch, common::strip_enum};
use crate::input::Btn;
use crate::names::Name;

const GROUND: i32 = 1;
const AIR: i32 = 2;
const SPECIAL: i32 = 4;
const SET: i32 = GROUND | AIR | SPECIAL;
const DOUBLE: i32 = 8;

#[derive(State, Debug, Default)]
pub struct Moves {
    /// Absolute ticks. Zero while not posing or before the first attempt.
    pub pose_until: i32,
    pub show_ready: i32,
    pub doubled: bool,
    /// Ground, air and special in the low three bits. A full set pays after this tick's hits.
    pub tricks: i32,
    pub trick_at: i32,
    pub pending: bool,
    /// One entry per attack count from the first move of this window. A gap is an unrelated montage.
    pub first_cast: i32,
    pub casts: Vec<i32>,
    /// Respawn starts the attack count over. Ignore projectiles left over from an older life.
    pub first_actor: i32,
}

fn moves(w: &mut World, slot: usize) -> &mut Moves {
    &mut w.wheel.as_mut().expect("a wheel window").risk.players[slot].moves
}

/// Start the timer on a played taunt, including a sticker. Short taunts have the same second at risk.
pub(crate) fn taunt(w: &mut World, f: FighterId, name: Name) {
    if !active(w) || w.flow.match_over || !wheel::window_has(w, Rule::Showoff.key()) {
        return;
    }
    let Some(slot) = w.players.iter().position(|&p| p == f) else { return };
    let me = w.fighter(f);
    if me.life.dead > 0.0 || me.montages.montage.as_ref().is_none_or(|m| m.montage.name != name) {
        return;
    }
    let now = w.flow.tick;
    let m = moves(w, slot);
    if now >= m.show_ready {
        m.pose_until = now + 60;
        m.show_ready = now + 300;
    }
}

/// A press may fail, queue, or play an item override. Record only the selected attack at its actual start.
pub(crate) fn attack(w: &mut World, f: FighterId, name: Name, button: Btn, air: bool) {
    let kind = match button {
        Btn::Special => SPECIAL,
        Btn::Attack if air => AIR,
        Btn::Attack => GROUND,
        _ => return,
    };
    remember(w, f, name, kind);
}

pub(crate) fn branch(w: &mut World, f: FighterId, name: Name, button: &str) {
    if !active(w) {
        return;
    }
    let me = w.fighter(f);
    let Some(m) = &me.montages.montage else { return };
    match strip_enum(button) {
        "AB_HeavyAttack" | "AB_BasicAttack" => attack(w, f, name, Btn::Attack, !m.walking),
        "AB_SpecialAttack" => remember(w, f, name, SPECIAL),
        "AB_None" => remember(w, f, name, 0), // an automatic continuation
        // An item override also leaves the button empty. Check the actual taunt slot.
        "" if wheel::window_has(w, Rule::Showoff.key())
            && taunt_branch(w, f, me.controls.taunt_slot.unwrap_or(0))
                .is_some_and(|b| w.names.get(&b.attack) == Some(name)) =>
        {
            taunt(w, f, name);
        }
        _ => {}
    }
}

fn remember(w: &mut World, f: FighterId, name: Name, kind: i32) {
    if !active(w) || w.flow.match_over {
        return;
    }
    let Some(slot) = w.players.iter().position(|&p| p == f) else { return };
    let me = w.fighter(f);
    if me.life.dead > 0.0 || me.montages.montage.as_ref().is_none_or(|m| m.montage.name != name) {
        return;
    }
    let id = me.decay.attack_count;
    let seq = w.actors.actor_seq;
    let trick = wheel::window_has(w, Rule::TrickShot.key());
    let m = moves(w, slot);
    // A miss still spends the next attack. Its launch bonus applies to every target of that attack.
    let flags = if kind == 0 {
        let Some(&previous) = m.casts.last() else { return };
        if usize::try_from(id - m.first_cast).ok() != Some(m.casts.len()) {
            return;
        }
        previous
    } else {
        let boost = if std::mem::take(&mut m.doubled) { DOUBLE } else { 0 };
        if trick { kind | boost } else { boost }
    };
    if flags == 0 {
        return;
    }
    if m.casts.is_empty() {
        m.first_cast = id;
        m.first_actor = seq;
    }
    let index = usize::try_from(id - m.first_cast).expect("a new attack in this life");
    m.casts.resize(index + 1, 0);
    m.casts[index] = flags;
}

/// Only an attack's original owner can claim it. A reflection can put another fighter's ID on an old shot.
fn original(w: &World, from: ActorRef, f: FighterId, first: i32) -> bool {
    match from {
        ActorRef::Projectile(id) => {
            w.actors.projectiles.get(id).is_some_and(|p| p.seq >= first && p.owner_id == w.fighter(f).id)
        }
        ActorRef::Item(id) => w.actors.items.get(id).is_some_and(|it| it.seq >= first && it.spawner == Some(f)),
        ActorRef::Actor(id) => w.actors.actors.get(id).is_some_and(|a| a.seq >= first && a.owner == f),
        ActorRef::Mortar(id) => w.actors.mortars.get(id).is_some_and(|a| a.seq >= first && a.owner == f),
        _ => false,
    }
}

/// A damaging contact on an enemy. Return whether this attack has Showoff's double launch.
pub(crate) fn struck(w: &mut World, attacker: FighterId, victim: FighterId, id: i32, from: Option<ActorRef>) -> bool {
    if !active(w) || w.flow.match_over {
        return false;
    }
    let Some((slot, _)) = wheel_combat::opponents(w, attacker, victim) else { return false };
    let first = moves(w, slot).first_actor;
    if from.is_some_and(|by| !original(w, by, attacker, first)) {
        return false;
    }
    let m = moves(w, slot);
    let Some(index) = id.checked_sub(m.first_cast).and_then(|i| usize::try_from(i).ok()) else { return false };
    let Some(flags) = m.casts.get_mut(index) else { return false };
    // A multi-hit cannot start the next set with the same move.
    m.tricks |= *flags & SET;
    *flags &= DOUBLE;
    if m.tricks == SET {
        m.pending = true;
        m.tricks = 0;
    }
    *flags != 0
}

pub(super) fn hurt(w: &mut World, slot: usize, attacker: usize) {
    let now = w.flow.tick;
    let m = moves(w, slot);
    if now >= m.pose_until {
        return;
    }
    m.pose_until = 0;
    // Credit the penalty without feeding it back into the wheel as another attack.
    let (victim, by) = (w.players[slot], w.players[attacker]);
    let taken = hit::apply_direct_damage(w, victim, 25.0, None);
    w.fighter_mut(by).stats.damage_dealt += taken;
}

/// Complete a successful pose before the next input can spend the boost.
pub(in crate::world) fn poses(w: &mut World) {
    if !active(w) || w.flow.match_over || !wheel::window_has(w, Rule::Showoff.key()) {
        return;
    }
    let now = w.flow.tick;
    for slot in 0..w.players.len() {
        let f = w.players[slot];
        let m = moves(w, slot);
        if m.pose_until != 0 && now >= m.pose_until {
            m.pose_until = 0;
            m.doubled = true;
            if w.fighter(f).life.dead <= 0.0 {
                buffs::apply_healing(w, f, 35.0);
            }
        }
    }
}

pub(super) fn tick(w: &mut World) {
    let now = w.flow.tick;
    for slot in 0..w.players.len() {
        let f = w.players[slot];
        if w.fighter(f).life.dead > 0.0 {
            continue;
        }
        let m = moves(w, slot);
        let complete = std::mem::take(&mut m.pending);
        if complete {
            m.trick_at = now;
        }
        if complete {
            buffs::apply_healing(w, f, 30.0);
            wheel_combat::trick_blast(w, slot);
        }
    }
}
