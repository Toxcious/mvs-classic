//! The projectile parent owns movement, activation, clanks, damage and expiry.
//! Deliver the package responses at its ordinary hook boundaries.

mod homing;

use super::{ACTIVATE, BEGIN, BLOCKED, BOUNCE, HIT, REFLECT, STEP, ScriptedShot, damaged, emit, end, live, state_mut};
use crate::{
    Real, World,
    actors::{
        ActorRef, Projectile, ProjectileExt, ProjectileId, classes::scripted_class, projectile, world_actor::actor_p,
    },
    package::full::{pilot, relay, supply, volley},
    registry::{
        entries::{ProjectileHooks, ReflectHooks},
        props::{flag, num, text},
    },
    world::spawning,
};

fn construct(w: &World, p: &mut Projectile) {
    let (_, role, _) = scripted_class(w.names.str(p.cls)).expect("a bound shot role");
    let mut shot = ScriptedShot::new(projectile::data_fighter(p), role);
    shot.contact_probe = super::super::probes::enabled(projectile::class_p(w, p));
    p.ext = ProjectileExt::ScriptedShot(Box::new(shot));
}

fn bind_owner(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let Some(owner) = p.owner else { return };
    if flag(projectile::class_p(w, p), "EndOnOwnerKnockback") {
        let count = spawning::owner_at_spawn(w, owner).knocked_back_count;
        w.actors.projectiles.get_mut(id).expect("live shot").kb_seq = count;
    }
}

fn cue(w: &mut World, id: ProjectileId, key: &str) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let Some(ev) = text(projectile::class_p(w, p), key).map(str::to_owned) else { return };
    pilot::sound(w, id, &ev);
}

fn bounce(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let props = projectile::class_p(w, p);
    if !props.contains_key("BounceSound") {
        return;
    }
    let ticks = crate::math::to_int32(num(props, "BounceDelay").unwrap_or(0.));
    if ticks == 0 {
        cue(w, id, "BounceSound");
        cue(w, id, "BounceLayer");
    } else if let ProjectileExt::ScriptedShot(s) = &mut w.actors.projectiles.get_mut(id).expect("live shot").ext {
        // Movement precedes the actor tick. Count from the following tick
        // and restart the one timer if the shot bounces again.
        s.bounce_cue = ticks + 1;
    }
}

fn begin(w: &mut World, id: ProjectileId) {
    bind_owner(w, id);
    cue(w, id, "SpawnSound");
    homing::begin(w, id);
    pilot::begin(w, id);
    super::super::flight::begin(w, id);
    emit(w, ActorRef::Projectile(id), BEGIN, None);
    relay::begin(w, id);
}

fn step(w: &mut World, id: ProjectileId) -> bool {
    let a = ActorRef::Projectile(id);
    if let Some(p) = w.actors.projectiles.get_mut(id)
        && let ProjectileExt::ScriptedShot(s) = &mut p.ext
        && s.bounce_cue > 0
    {
        s.bounce_cue -= 1;
        if s.bounce_cue == 0 {
            cue(w, id, "BounceSound");
            cue(w, id, "BounceLayer");
        }
    }
    // End in the ordinary actor tick, after movement. A child joins
    // this same projectile pass, ahead of the next timer tick.
    if let Some(p) = w.actors.projectiles.get(id)
        && p.age == 1
        && flag(projectile::class_p(w, p), "@first_step")
    {
        return true;
    }
    // Compare the captured counter after movement even for an attached
    // shot. Returning true uses the ordinary destruction and launch path.
    if let Some(p) = w.actors.projectiles.get(id)
        && let Some(f) = p.owner.and_then(|owner| w.fighters.get(owner))
        && f.attackers.knocked_back_count != p.kb_seq
        && flag(projectile::class_p(w, p), "EndOnOwnerKnockback")
    {
        return true;
    }
    if let Some(s) = state_mut(w, a) {
        s.age = s.age.saturating_add(1);
        homing::search(w, id);
        if pilot::step(w, id) || relay::step(w, id) {
            return true;
        }
        volley::step(w, id);
        if !relay::paused(w, id) {
            emit(w, a, STEP, None);
        }
    }
    false
}

fn reflected(w: &mut World, a: ActorRef) {
    let ActorRef::Projectile(id) = a else { return };
    bind_owner(w, id);
    pilot::reflected(w, a);
    relay::reflected(w, id);
    volley::reflected(w, a);
    let owner = w.actors.projectiles.get(id).and_then(|p| p.owner);
    emit(w, a, REFLECT, owner.map(ActorRef::Fighter));
}

fn blocked(w: &mut World, id: ProjectileId, by: ActorRef) {
    let a = ActorRef::Projectile(id);
    pilot::blocked(w, id, by);
    emit(w, a, BLOCKED, Some(by));
    if live(w, a) && flag(actor_p(w, a), "DestroyOnBlocked") {
        spawning::destroy_on_blocked(w, id);
    }
}

fn tethered(w: &World, id: ProjectileId) -> bool {
    w.actors.projectiles.get(id).is_some_and(|p| matches!(&p.ext, ProjectileExt::ScriptedShot(s) if s.tether.is_some()))
}

/// Keep the causer's attack type for the parent's damage gates.
pub(crate) fn damage(w: &mut World, id: ProjectileId, amount: Real, attack: i32, by: ActorRef) -> bool {
    if amount == 0. {
        return false;
    }
    let a = ActorRef::Projectile(id);
    // Tethers use their own remaining health and delayed retrieval.
    let dead = !tethered(w, id) && projectile::receive_damage(w, id, amount, attack);
    damaged(w, a, amount, by);
    dead && live(w, a)
}

fn receives_hit_enemy(w: &World, id: ProjectileId) -> bool {
    tethered(w, id) || volley::active(w, id)
}

// A reflection transfers damage credit, never the creator's ability slot.
fn end_cooldown(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let props = projectile::class_p(w, p);
    let Some(alt) = num(props, "EndCooldown") else { return };
    let Some(slot) = num(props, "TriggerAbilityIndex") else { return };
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return };
    let creator = s.entity.creator;
    if w.fighters.get(creator).is_some() {
        let slot = crate::math::to_int32(slot);
        crate::fighter::control::begin_alternate_cooldown(w, creator, slot, crate::math::to_int32(alt), true);
    }
}

fn finish(w: &mut World, id: ProjectileId, immediate: bool) {
    if !immediate {
        homing::stop(w, id, false);
        cue(w, id, "EndSound");
        // The final list sweep runs after this frame's ability tick.
        if !w.scratch.reset_pass {
            end_cooldown(w, id);
        }
    }
    relay::stop(w, id);
    // Tether pickup runs at EndPlay in the list pass. Immediate
    // destruction may still be inside a movement or hit callback.
    if immediate && tethered(w, id) {
        super::super::tether::destroyed(w, id);
    }
    if !immediate || !tethered(w, id) {
        end(w, ActorRef::Projectile(id));
    }
}

/// HitAlly itself opts the shot into tracking teammate overlaps. Select
/// this handler only for roles with an ally-cancellable homing search.
pub(crate) fn contact_hooks(props: &mvs_data::Props) -> Option<&'static ProjectileHooks> {
    static HOMING: std::sync::LazyLock<ProjectileHooks> =
        std::sync::LazyLock::new(|| ProjectileHooks { hit_ally: Some(homing::ally), ..hooks() });
    props.contains_key("LocalMinDistance").then(|| &*HOMING)
}

pub(super) fn hooks() -> ProjectileHooks {
    ProjectileHooks {
        construct: Some(construct),
        begin: Some(begin),
        activate: Some(|w, id| emit(w, ActorRef::Projectile(id), ACTIVATE, None)),
        step: Some(step),
        moved: Some(|w, id| {
            relay::moved(w, id);
            volley::moved(w, id);
        }),
        reflect: ReflectHooks {
            reflected: Some(reflected),
            hit_box_damage: Some(|w, a| {
                let ActorRef::Projectile(id) = a else { unreachable!("projectile reflect hook") };
                pilot::packet_mut(w.actors.projectiles.get_mut(id).expect("a reflected projectile"))
            }),
            multicast_pause: Some(|w, a, by, pause| supply::pause(w, a, by, volley::pause(w, a, by, pause))),
            multicast: Some(|w, a, by, pause| {
                pilot::multicast(w, a, by, pause);
                relay::multicast(w, a, by, pause);
                volley::multicast(w, a, by, pause);
                supply::reflected(w, a, by, pause);
            }),
            ..Default::default()
        },
        blocked: Some(blocked),
        // Tethers and volleys react to HitEnemyPlayer. The later HitAnything broadcast
        // would otherwise deliver that contact twice.
        hit_enemy: Some(|w, id, f| {
            homing::enemy(w, id, f);
            supply::enemy(w, id);
            pilot::hit_enemy(w, id, f);
            relay::hit_enemy(w, id, f);
            if receives_hit_enemy(w, id) {
                emit(w, ActorRef::Projectile(id), HIT, Some(ActorRef::Fighter(f)));
            }
        }),
        hit_anything: Some(|w, id, by| {
            supply::anything(w, id);
            if !receives_hit_enemy(w, id) {
                emit(w, ActorRef::Projectile(id), HIT, Some(by));
            }
        }),
        bounce_impact: Some(|w, id, _, _, ivx, ivy| {
            bounce(w, id);
            emit(w, ActorRef::Projectile(id), BOUNCE, None);
            super::super::tether::bounce_audio(w, id, ivx, ivy);
            false
        }),
        destroyed: Some(|w, id| finish(w, id, true)),
        end: Some(|w, id| finish(w, id, false)),
        ..Default::default()
    }
}
