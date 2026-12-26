//! Ground sweeps and one-shot sphere contacts shared by timed attacks.
use crate::{
    Real, World,
    actors::ActorRef,
    combat::{
        HitPacket, OnHitBuffRow,
        boxes::WorldSphere,
        elem::charge_buff,
        hit::hurt_hit,
        hits::{
            actor_hit_enemy, ally_hit, apply_projectile_hit, dealer, hit_buffs_ally, hit_buffs_call, projectile_blocks,
        },
    },
    fighter::{
        FighterId,
        anim::sample_boxes,
        control::{attack_dodged, dodge_over},
        moves::V2,
    },
    registry::props::{all_fighters, num},
    world::stage_query::Shapes,
};
use mvs_collision::Ground;
use mvs_data::Props;

/// A SphereTraceSingle's hit: the hit sphere's Location Z, the ImpactPoint Z, and whether it started inside.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Trace {
    pub loc: Real,
    pub impact: Real,
    pub initial: bool,
}

/// SphereTraceSingle (radius 0.5, ProjectileGroundTrace, fighters ignored) straight down from z0 to z1 at x
/// against the floor block. The stage's pass-through platforms block the trace as the floor does (profile
/// Platform), and so do the pieces of a C019_Ship and the polygon solids: the first shape from the top is the hit.
pub(crate) fn trace(ground: &Ground, s: Shapes, x: Real, z0: Real, z1: Real) -> Option<Trace> {
    let mut best = trace_box(ground, x, z0, z1);
    for p in s.boxes {
        if best.is_some_and(|b| b.initial) {
            break;
        }
        let t = trace_box(p, x, z0, z1);
        if let Some(t) = t
            && (t.initial || best.is_none_or(|b| t.impact > b.impact))
        {
            best = Some(t);
        }
    }
    // a polygon solid: the shape traces' sphere swept down
    for q in s.polys {
        if best.is_some_and(|b| b.initial) {
            break;
        }
        if let Some((loc, impact, initial)) = q.down(x, z0, z1, 0.5)
            && (initial || best.is_none_or(|b| impact > b.impact))
        {
            best = Some(Trace { loc, impact, initial });
        }
    }
    best
}

fn trace_box(g: &Ground, x: Real, z0: Real, z1: Real) -> Option<Trace> {
    let r = 0.5;
    if x < crate::math::narrow(g.left - r) || x > crate::math::narrow(g.right + r) {
        return None;
    }
    if z0 - crate::math::narrow(r) < crate::math::narrow(g.top)
        && z0 + crate::math::narrow(r) > crate::math::narrow(g.bottom)
    {
        return Some(Trace { loc: z0, impact: z0, initial: true });
    }
    if z0 - crate::math::narrow(r) < crate::math::narrow(g.top)
        || z1 - crate::math::narrow(r) > crate::math::narrow(g.top)
    {
        return None;
    }
    Some(Trace { loc: crate::math::narrow(g.top + r), impact: crate::math::narrow(g.top), initial: false })
}

/// A single timed contact. Each sphere queries the currently sampled fighter bodies once.
pub(crate) fn strike(
    w: &mut World,
    me: ActorRef,
    f: FighterId,
    attack_id: i32,
    sphere: WorldSphere,
    hit_props: &Props,
    rows: &[OnHitBuffRow],
) -> bool {
    // the packet and its rows as the hit calls take them
    let hp = HitPacket::from_props(&w.names, hit_props, None);

    let mut hit = false;
    // a minion too (GetOverlappingActors(null))
    for vic in all_fighters(w) {
        let v = w.fighter(vic);
        if vic == f || v.life.dead != 0.0 || crate::combat::phases::no_hit_by(w, f, vic) {
            continue;
        }
        let mut vp = Vec::new();
        if !sample_boxes(w, vic, &mut vp) {
            continue;
        }

        if hurt_hit(w, vic, std::slice::from_ref(&sphere), &vp).is_none() {
            continue;
        }
        if projectile_blocks(w, &dealer(w, me), vic) {
            hit_buffs_call(w, f, rows); // the entry rows run ahead of the pop (@0-1265)
            continue;
        }
        // (no team test of the class's ahead of shockwave_hit's pfgDoDamage @1235: DamageAndLaunch's CanBeHitBy,
        // folded here, the Friendly Fire rule's)
        if !crate::combat::phases::can_be_hit_by_fighter(w, f, vic) {
            hit_buffs_call(w, f, rows);
            // read after the entry rows, as the getter is: a row may change the count
            if crate::fighter::invulnerable(w, vic) {
                continue;
            }
            let mult = charge_buff(w, me);
            hit_buffs_ally(w, f, vic, rows, mult);
            ally_hit(w, &dealer(w, me), vic, &hp);
            continue;
        }
        if crate::fighter::invulnerable(w, vic) {
            hit_buffs_call(w, f, rows);
            let kb = num(hit_props, "BaseKnockBack").unwrap_or(0.0);
            let tick = w.flow.tick;
            attack_dodged(w, me, vic, attack_id, kb, tick, None, false);
            continue;
        }
        dodge_over(w, me, vic);
        let v = w.fighter(vic);
        let at = V2 { x: v.body.x, y: v.body.y };
        if apply_projectile_hit(w, &dealer(w, me), vic, &hp, rows, at, None, &[], 0.0) {
            hit = true; // a failed hit is no hit
            actor_hit_enemy(w, &dealer(w, me), vic);
        }
    }
    hit
}
