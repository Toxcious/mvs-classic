//! A trap can happen inside the current shot's movement or hit callback.
//! Cancel its guest work now and destroy the creator's actors at the next
//! frame boundary, when no movement, contact or spawn pass is in progress.
use crate::{
    World,
    actors::{ActorRef, ProjectileExt, WorldActorState},
    chars::CharState,
    fighter::FighterId,
    package::full::status,
    world::spawning,
};

pub(super) fn queue(w: &mut World, f: FighterId) {
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return };
    if let Some(decisions) = &mut v.decisions {
        decisions.clear_pending();
        v.retire_actors = true;
    }
}

pub(super) fn advance(w: &mut World, f: FighterId) {
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return };
    if !std::mem::take(&mut v.retire_actors) {
        return;
    }
    // A reflected shot can leave its creator's SpawnedActors list, and
    // its children can start in a different fighter's list. Use the fixed
    // creator on each actor and keep its ordinary EndPlay pass.
    let mut actors = Vec::new();
    for (id, shot) in w.actors.projectiles.iter() {
        if !shot.dead && matches!(&shot.ext, ProjectileExt::ScriptedShot(s) if s.entity.creator == f) {
            actors.push(ActorRef::Projectile(id));
        }
    }
    for (id, actor) in w.actors.actors.iter() {
        if !actor.dead && matches!(&actor.state, WorldActorState::ScriptedBody(s) if s.entity.creator == f) {
            actors.push(ActorRef::Actor(id));
        }
    }
    for a in actors {
        spawning::k2_destroy_actor(w, a);
    }
    // Include a grant whose carrier was lost during the faulting tick.
    // The status checks its sender even when both fighters share a class.
    for i in 0..w.players.len() {
        let ally = w.players[i];
        status::remove_follow(w, f, ally);
    }
}
