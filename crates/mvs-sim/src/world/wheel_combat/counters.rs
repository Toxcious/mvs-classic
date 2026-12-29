//! The wheel's rewards for a return hit, the seventh direct hit and dodging an attack.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::actors::ActorRef;
use crate::combat::phases;

const REVENGE_TICKS: i32 = 180;
pub const STEAL_TICKS: i32 = 120;

/// Give the player credit without passing the bonus back through the dealer's on-damage rules.
fn reward(w: &mut World, slot: usize, victim: FighterId, kind: i32, damage: Real, heal: Real) {
    let owner = w.players[slot];
    let b = &w.fighter(victim).body;
    let (x, y) = (b.x, b.y);
    let taken = hit::apply_direct_damage(w, victim, damage, None);
    w.fighter_mut(owner).stats.damage_dealt += taken;
    if heal > 0.0 {
        buffs::apply_healing(w, owner, heal);
    }
    cue(w, slot, kind, x, y);
}

/// Mark the last attacker. A trade on the same tick gives neither fighter an instant return hit.
fn revenge(w: &mut World, attacker: usize, victim: usize) -> bool {
    let now = w.flow.tick;
    let players = &mut state_mut(w).players;
    players[victim].target = Some(i32::try_from(attacker).expect("a player slot"));
    players[victim].marked_at = now;
    let me = &mut players[attacker];
    if me.target != Some(i32::try_from(victim).expect("a player slot"))
        || !(1..REVENGE_TICKS).contains(&(now - me.marked_at))
        || now < me.revenge_ready
    {
        return false;
    }
    me.target = None;
    me.revenge_ready = now + REVENGE_TICKS;
    true
}

/// A damaging hit box, after armor and grey health. Only a fighter's own box can earn the triple launch.
pub(crate) fn struck(w: &mut World, attacker: FighterId, victim: FighterId, direct: bool) -> bool {
    let Some((a, v)) = pair(w, attacker, victim) else { return false };
    let payback = wheel::window_has(w, Rule::Revenge.key()) && revenge(w, a, v);
    let seventh = direct && wheel::window_has(w, Rule::SeventhHeaven.key()) && {
        let now = w.flow.tick;
        let combat = state_mut(w);
        combat.seventh = (combat.seventh + 1) % 7;
        combat.seventh_at = now;
        combat.seventh == 0
    };
    if payback {
        reward(w, a, victim, REVENGE, 25.0, 15.0);
    }
    if seventh {
        reward(w, a, victim, SEVENTH, 40.0, 0.0);
    }
    seventh
}

/// The same overlap also counts during spawn protection. Pickpocket needs the dodge's own invulnerability.
pub(crate) fn dodged(w: &mut World, dodger: FighterId, by: ActorRef) {
    if !wheel::window_has(w, Rule::Pickpocket.key()) {
        return;
    }
    let evade = &w.fighter(dodger).evade;
    if !evade.evading || evade.evade_invuln <= 0.0 {
        return;
    }
    // Even an item dropped by the stage has a thrower once a fighter picks it up.
    let attacker = match by {
        ActorRef::Item(id) => w.actors.items.get(id).and_then(|i| i.owner.or(i.spawner)),
        _ => phases::dealing_fighter(w, by),
    };
    let Some(attacker) = attacker else { return };
    let Some((_, slot)) = pair(w, attacker, dodger) else { return };
    let now = w.flow.tick;
    let me = &mut state_mut(w).players[slot];
    if now < me.steal_ready {
        return;
    }
    me.steal_ready = now + STEAL_TICKS;
    reward(w, slot, attacker, PICKPOCKET, 20.0, 20.0);
}
