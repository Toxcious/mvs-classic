//! Spawn placement and ordered component passes for a package body.

use super::{ACTIVATE, BEGIN, BLOCKED, HIT, STEP, ScriptedBody, body_mut, damaged, emit, end, live, set_condition};
use crate::{
    Real, World,
    actors::{ActorId, ActorRef, WorldActorState, classes::scripted_class, world_actor::actor_p},
    combat::hit::knockback::timer_count,
    fighter::{
        FighterId,
        common::{actor_class_def, latent_frames},
        facing,
        match_side::SpawnRequest,
    },
    package::full::{body_motion, follow, hazard, life, strike, supply},
    registry::{
        entries::{SizeHooks, WorldActorHooks},
        props::{flag, num},
    },
    world::{
        blast::{blast_box_loop, blast_timer_exit, spawn_box},
        spawn_spot::spawn_place,
        spawning,
    },
};

pub(crate) fn spawn(w: &mut World, f: FighterId, r: &SpawnRequest) -> (WorldActorState, bool) {
    let (_, role, _) = scripted_class(w.names.str(r.cls)).expect("a bound body role");
    let mut s = ScriptedBody::new(f, role);
    let at = r.origin.unwrap_or_else(|| {
        let np = spawning::request_props(w, f, r);
        spawn_place(w, f, &np)
    });
    s.x = at.x;
    s.y = at.y;
    s.facing = facing(w, f);
    s.attack_id = r.attack_id;
    let Some(def) = actor_class_def(w, f, r.cls) else {
        return (WorldActorState::ScriptedBody(Box::new(s)), true);
    };
    s.lifetime = num(&def.p, "MaxLifetime").map_or(0, timer_count);
    s.destroy_on_exit = flag(&def.p, "DestroyOnExitedArena?");
    let force = flag(&def.p, "ForceSpawnPositionInsideBlastBox");
    if def.components.contains_key("ProjectileCollision") {
        hazard::place(w, r, &mut s);
    }
    let dead = blast_box_loop(&spawn_box(w), &mut s.x, &mut s.y, None, force, &mut s.blast_bounds, s.destroy_on_exit);
    (WorldActorState::ScriptedBody(Box::new(s)), dead)
}

fn begin(w: &mut World, id: ActorId) {
    let a = ActorRef::Actor(id);
    strike::begin(w, id);
    life::begin(w, id);
    follow::begin(w, a);
    supply::begin(w, a);
    emit(w, a, BEGIN, None);
}

fn step(w: &mut World, id: ActorId) {
    let a = ActorRef::Actor(id);
    let Some(s) = body_mut(w, id) else { return };
    s.entity.age = s.entity.age.saturating_add(1);
    strike::before(w, id);
    body_motion::tick(w, a);
    if !live(w, a) {
        return;
    }
    strike::after(w, id);
    if !live(w, a) {
        return;
    }
    follow::tick(w, a);
    if !live(w, a) {
        return;
    }
    strike::latent(w, id);
    life::tick(w, id);
    hazard::tick(w, a);
    if !live(w, a) {
        return;
    }
    emit(w, a, STEP, None);
    let rounded = flag(actor_p(w, a), "RoundExitClock");
    let Some(s) = body_mut(w, id) else { return };
    // A timer created ahead of this pass first counts the next tick.
    let elapsed = s.entity.age - 1;
    if s.lifetime > 0 && s.hazard.as_ref().is_some_and(|h| h.lifetime_paused) {
        s.lifetime = s.lifetime.saturating_add(1);
    }
    let outside = s.hazard.is_none()
        && blast_timer_exit(s.destroy_on_exit, &mut s.blast_at, &s.blast_bounds, crate::real(elapsed), s.x, s.y);
    // Some actor graphs round each expiry back to a float property.
    if rounded {
        s.blast_at = f64::from(crate::math::narrow(s.blast_at));
    }
    if (s.lifetime > 0 && elapsed >= s.lifetime) || outside {
        spawning::k2_destroy_actor(w, a);
    }
}

fn blocked(w: &mut World, id: ActorId, by: ActorRef) {
    let a = ActorRef::Actor(id);
    emit(w, a, BLOCKED, Some(by));
    if live(w, a) && flag(actor_p(w, a), "DestroyOnBlocked") {
        spawning::destroy_spawned_actor(w, a, latent_frames(0.));
    }
}

fn any_damage(w: &mut World, id: ActorId, amount: Real, by: ActorRef) {
    if super::body(w, id).is_some_and(|s| s.carrier.is_none())
        && !hazard::damaged(w, id)
        && !life::damage(w, id, amount, by, false)
    {
        damaged(w, ActorRef::Actor(id), amount, by);
    }
}

pub(super) fn hooks() -> WorldActorHooks {
    WorldActorHooks {
        spawn: Some(spawn),
        spawned: Some(hazard::spawned),
        begin_play: Some(begin),
        set_condition: Some(|w, id, n, value| set_condition(w, ActorRef::Actor(id), n, value)),
        activate: Some(|w, id| emit(w, ActorRef::Actor(id), ACTIVATE, None)),
        step: Some(step),
        can_clank: Some(strike::can_clank),
        pawn_body: Some(life::pawn_body),
        hurt_capsules: life::HURT_CAPSULES,
        size: Some(SizeHooks::default()),
        hurt_box: Some(hazard::hurt_box),
        destructible: Some(life::destructible),
        bodies: Some(life::bodies),
        hits: Some(|w, id| {
            hazard::hits(w, id);
            strike::hits(w, id);
        }),
        fighter_signal: Some(follow::signal),
        on_hit_anything: Some(|w, id, by| emit(w, ActorRef::Actor(id), HIT, Some(by))),
        blocked: Some(blocked),
        any_damage: Some(any_damage),
        end: Some(|w, id| end(w, ActorRef::Actor(id))),
        ..Default::default()
    }
}
