//! Package actor lifecycle in the ordinary world and projectile passes.
//! Instance state lives with the arena slot, including after a change of owner.

use super::decisions;
pub(crate) use crate::actors::scripted::{Entity, ScriptedBody, ScriptedShot};
use crate::{
    Real, World,
    actors::{
        ActorClass, ActorId, ActorRef, ProjectileClass, ProjectileExt, WorldActor, WorldActorClass, WorldActorState,
        actor_montage::scripted_hooks, world_actor::actor_dead,
    },
    registry::{ActorEntry, ActorHooks, Registry, RegistryError},
};

mod bodies;
mod shots;
#[cfg(test)]
mod tests;
pub(crate) use bodies::spawn as body_spawn;
pub(crate) use shots::{contact_hooks, damage};

pub(crate) const BEGIN: i32 = 1;
pub(crate) const STEP: i32 = 2;
pub(crate) const ACTIVATE: i32 = 3;
pub(crate) const REFLECT: i32 = 4;
pub(crate) const BLOCKED: i32 = 5;
pub(crate) const HIT: i32 = 6;
pub(crate) const DAMAGED: i32 = 7;
pub(crate) const BOUNCE: i32 = 8;
pub(crate) const END: i32 = 9;

pub(crate) fn body(w: &World, id: ActorId) -> Option<&ScriptedBody> {
    match &w.actors.actors.get(id)?.state {
        WorldActorState::ScriptedBody(s) => Some(s),
        _ => None,
    }
}

pub(crate) fn body_mut(w: &mut World, id: ActorId) -> Option<&mut ScriptedBody> {
    match &mut w.actors.actors.get_mut(id)?.state {
        WorldActorState::ScriptedBody(s) => Some(s),
        _ => None,
    }
}

/// A reflected shot can leave a body on the other team. Its local sounds
/// and effects still resolve through the creator's package.
pub(super) fn body_event_fighter(w: &World, actor: &WorldActor, event: &str) -> Option<i32> {
    if event.starts_with("pkg_") || event.starts_with('$') {
        let WorldActorState::ScriptedBody(body) = &actor.state else { return None };
        return w.fighters.get(body.entity.creator).map(|fighter| fighter.id);
    }
    Some(actor.owner_id)
}

/// Also readable during EndPlay. Arena lookups check the generation first.
pub(crate) fn state(w: &World, a: ActorRef) -> Option<&Entity> {
    match a {
        ActorRef::Actor(id) => Some(&body(w, id)?.entity),
        ActorRef::Projectile(id) => match &w.actors.projectiles.get(id)?.ext {
            ProjectileExt::ScriptedShot(s) => Some(&s.entity),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn state_mut(w: &mut World, a: ActorRef) -> Option<&mut Entity> {
    match a {
        ActorRef::Actor(id) => Some(&mut body_mut(w, id)?.entity),
        ActorRef::Projectile(id) => match &mut w.actors.projectiles.get_mut(id)?.ext {
            ProjectileExt::ScriptedShot(s) => Some(&mut s.entity),
            _ => None,
        },
        _ => None,
    }
}

/// A stored reference can outlive a fighter's stock or a projectile's slot.
pub(crate) fn live(w: &World, a: ActorRef) -> bool {
    match a {
        ActorRef::Fighter(id) => w.fighters.get(id).is_some_and(|f| f.life.dead <= 0.),
        ActorRef::Stage(_) | ActorRef::Buff(_) => false,
        _ => !actor_dead(w, a),
    }
}

pub(crate) fn set_condition(w: &mut World, a: ActorRef, n: i32, value: bool) {
    if let Ok(index) = usize::try_from(n)
        && let Some(s) = state_mut(w, a)
        && let Some(slot) = s.conditions.get_mut(index)
    {
        *slot = value;
    }
}

fn emit(w: &mut World, a: ActorRef, kind: i32, target: Option<ActorRef>) {
    if live(w, a) && state(w, a).is_some_and(|s| !s.ended) {
        decisions::emit(w, a, kind, target);
    }
}

pub(crate) fn damaged(w: &mut World, a: ActorRef, amount: Real, by: ActorRef) {
    if let Some(s) = state_mut(w, a) {
        s.damage = amount;
        emit(w, a, DAMAGED, Some(by));
    }
}

/// A projectile's explicit destroy and the list's EndPlay can both run.
/// Mark it first so a consequence cannot run its end a second time.
fn end(w: &mut World, a: ActorRef) {
    let Some(s) = state_mut(w, a) else { return };
    if std::mem::replace(&mut s.ended, true) {
        return;
    }
    if let ActorRef::Actor(id) = a {
        super::hazard::end(w, id);
    }
    if let ActorRef::Projectile(id) = a {
        super::pilot::end(w, id);
        super::flight::end(w, id);
        if w.scratch.reset_pass {
            super::flight::stop(w, id);
        }
    }
    if w.scratch.reset_pass {
        return;
    }
    if matches!(a, ActorRef::Actor(_)) {
        super::follow::end(w, a);
    }
    decisions::emit(w, a, END, None);
    if let ActorRef::Projectile(id) = a {
        super::pilot::blast(w, id);
        super::flight::stop(w, id);
    }
}

pub(crate) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    super::hazard::register(r)?;
    let body = WorldActorClass::ScriptedBody;
    let shot = ProjectileClass::ScriptedShot;
    for (name, class, hooks) in [
        (body.name(), ActorClass::World(body), ActorHooks::World(bodies::hooks())),
        (shot.name(), ActorClass::Projectile(shot), ActorHooks::Projectile(shots::hooks())),
    ] {
        let mut entry = ActorEntry::new(class, hooks);
        entry.calls_parent_hit_anything = true;
        entry.spawned_meet_bodies = matches!(class, ActorClass::World(_));
        entry.mesh = Some(scripted_hooks());
        r.actors.enter(name, entry)?;
    }
    Ok(())
}
