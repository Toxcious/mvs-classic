//! A projectile pulse resolves vulnerable bodies once, in query order.
use super::{decisions, state};
use crate::{
    Real, World,
    actors::{ActorRef, ProjectileId, projectile::ProjectileExt, world_actor::actor_place},
    combat::{
        DataVec, HitPacket,
        elem::charge_pct,
        hits::{actor_hit_enemy, apply_projectile_hit, dealer, projectile_blocks, truthy},
        phases::{can_be_hit_by, no_hit_by, no_hit_by_team},
        spawned_hits::{
            can_be_hit_by_d, comp, damage_actor, damage_spawned_actor, projectile_hits_projectile, world_hooks,
        },
    },
    fighter::{
        actor_y,
        common::owner_team,
        invulnerable,
        moves::V2,
        traces::{OBJ_HURT_BOX, OBJ_PAWN, OBJ_PHYSICS_BODY, sphere_overlap_actors, sphere_trace_multi_for_objects},
    },
    math::ue::normal,
    package::full::flight,
    world::stage_actors,
};

pub(super) fn direction(vx: Real, vy: Real, minimum: Real) -> (DataVec, V2) {
    let [_, x, y] = normal([0., if vx == 0. { 0. } else { -vx }, vy], 1e-4);
    // The negative arm has reversed clamp bounds. Keep its threshold at
    // exactly -minimum, including the jump at equality.
    let y = if y >= 0. {
        crate::math::max(minimum, crate::math::min(y, 1.))
    } else if y < -minimum {
        -minimum
    } else {
        -1.
    };
    (DataVec { x: Some(x), y: Some(y), z: None }, V2 { x: if x == 0. { 0. } else { -x }, y })
}

pub(crate) fn pulse(w: &mut World, a: ActorRef) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(c) = decisions::relay(w, a) else { return };
    let Some(p) = w.actors.projectiles.get(id) else { return };
    // A Begin action may destroy its own shot. Its End pulse runs before
    // relay::begin can read the home target or register the first contact.
    // There is then no direct victim to ignore and no charged hit override.
    let relay = state(p);
    let charged = relay.and_then(|s| s.charged.as_ref());
    let mut feedback = c.feedback.clone();
    let mut radius = c.radius;
    let ignore = [relay.and_then(|s| s.hit), flight::blocker(w, a)];
    let (packet, dir) = if let Some(impact) = &c.impact {
        let mut h = HitPacket::from_props(&w.names, &impact.hit, None);
        let (vector, dir) = direction(p.vx, p.vy, impact.minimum_vertical);
        h.knock_back_direction_vector = Some(vector);
        (h, Some(dir))
    } else {
        if let Some(contact) = &c.contact
            && charged.is_some()
        {
            radius = contact.radius;
            if let Some((_, scale)) = &mut feedback.explosion {
                *scale = contact.effect_scale;
            }
        }
        (charged.unwrap_or(&p.hit).clone(), None)
    };
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    if std::mem::replace(&mut s.blasted, true) {
        return;
    }
    feedback.end(w, id);
    if dir.is_some() {
        area(w, id, &ignore[1..], radius, &packet, dir, false);
    } else {
        area(w, id, &ignore, radius, &packet, dir, false);
    }
}

/// A pulse from the origin uses the projectile's own collision rules.
pub(crate) fn explode(
    w: &mut World,
    id: ProjectileId,
    ignore: &[Option<ActorRef>],
    radius: Real,
    packet: &HitPacket,
    dir: Option<V2>,
) {
    area(w, id, ignore, radius, packet, dir, true);
}

fn area(
    w: &mut World,
    id: ProjectileId,
    ignore: &[Option<ActorRef>],
    radius: Real,
    packet: &HitPacket,
    dir: Option<V2>,
    from_origin: bool,
) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let Some(owner) = p.owner else { return };
    if w.scratch.reset_pass {
        return;
    }
    let team = w.fighter(owner).team.team;
    let me = ActorRef::Projectile(id);
    let (x, y) = (p.x, p.y);
    let types = [OBJ_PHYSICS_BODY, OBJ_PAWN, OBJ_HURT_BOX].map(crate::real);
    let found = if from_origin || dir.is_some() {
        sphere_overlap_actors(w, x, y, radius, &types, ignore, -1.)
    } else {
        let mut hits = vec![];
        sphere_trace_multi_for_objects(w, x, y, x, y, radius, &types, ignore, Some(me), &mut hits);
        hits.into_iter().filter_map(|h| h.actor).collect()
    };
    let mut done = Vec::new();
    for other in found {
        if other == me || done.contains(&other) {
            continue;
        }
        done.push(other);
        match other {
            ActorRef::Fighter(v) => {
                let f = w.fighter(v);
                let off = if from_origin { no_hit_by(w, owner, v) } else { no_hit_by_team(w, team, v) };
                if invulnerable(w, v)
                    || f.invuln.damage_disabled
                    || !can_be_hit_by(w, team, Some(owner), v)
                    || f.life.dead > 0.
                    || off
                {
                    continue;
                }
                let source = dealer(w, me);
                if projectile_blocks(w, &source, v) {
                    continue;
                }
                let at = if from_origin { V2 { x, y } } else { V2 { x: w.fighter(v).body.x, y: actor_y(w, v) } };
                let d = if from_origin { dealer(w, me) } else { source };
                if apply_projectile_hit(w, &d, v, packet, &[], at, dir, &[], charge_pct(w, me)) {
                    actor_hit_enemy(w, &d, v);
                }
            }
            ActorRef::Projectile(other_id) => {
                let Some(other_p) = w.actors.projectiles.get(other_id) else { continue };
                let Some(c) = comp(w, other, "Comp_Actor_Destructible") else { continue };
                if from_origin {
                    if other_p.dead
                        || !stage_actors::can_be_hit_by(team, owner_team(w, other), can_be_hit_by_d(Some(c)))
                    {
                        continue;
                    }
                    if truthy(c, "IsProjectile") {
                        projectile_hits_projectile(w, id, other_id, false);
                    } else {
                        damage_spawned_actor(w, me, other_id, packet);
                    }
                } else if !other_p.damage_disabled.unwrap_or_else(|| truthy(c, "DamageDisabled"))
                    && owner_team(w, other) != team
                {
                    damage_spawned_actor(w, me, other_id, packet);
                }
            }
            ActorRef::Actor(body) => {
                let Some(wa) = w.actors.actors.get(body) else { continue };
                let linked = world_hooks(w, wa.cls).and_then(|k| k.destructible).and_then(|f| f(w, body));
                let Some(c) = linked.or_else(|| comp(w, other, "Comp_Actor_Destructible")) else { continue };
                if from_origin {
                    if !wa.dead
                        && !truthy(c, "IsProjectile")
                        && stage_actors::can_be_hit_by(team, w.fighter(wa.owner).team.team, can_be_hit_by_d(Some(c)))
                    {
                        damage_actor(w, me, body, packet, None);
                    }
                } else if !truthy(c, "DamageDisabled") && w.fighter(wa.owner).team.team != team {
                    let at = actor_place(w, other).map_or(V2 { x, y }, |(x, y, _)| V2 { x, y });
                    damage_actor(w, me, body, packet, Some(at));
                }
            }
            _ => {}
        }
    }
}
