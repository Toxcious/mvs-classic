//! Resolve a projectile's radial hit in overlap order. Keep the projectile
//! as the dealer so charge, team, projectile blocks and rewards follow it.
use crate::{
    Real, World,
    actors::{
        ActorRef, ProjectileId,
        projectile::{ProjectileExt, class_p},
    },
    combat::{
        DataVec, HitPacket,
        elem::charge_pct,
        hits::{DamageCall, actor_hit_enemy, apply_projectile_hit, dealer, do_damage, projectile_blocks},
        phases::{can_be_hit_by, no_hit_by_team},
        spawned_hits::is_vulnerable_to,
    },
    fighter::{
        control::{attack_dodged, dodge_over},
        invulnerable,
        moves::V2,
        traces::{
            OBJ_DAMAGE_DESTRUCTIBLE, OBJ_ITEM_DESTRUCTIBLE, OBJ_PAWN, OBJ_PROJECTILE_DESTRUCTIBLE,
            sphere_overlap_actors,
        },
    },
    registry::props::{arr, num, obj},
};

fn direction(vx: Real, forward: Real, up: Real) -> V2 {
    // The packet stores UE Y. Its sign is opposite to the world-space X.
    let kx = if vx > 0. && forward != 0. { -forward } else { forward };
    V2 { x: -kx, y: up }
}

/// Also callable during EndPlay while the dead shot still has its data.
/// Commit the guard before any damage callback can request another blast.
pub(crate) fn blast(w: &mut World, id: ProjectileId, index: u8, ignore: Option<ActorRef>) -> bool {
    let Some(p) = w.actors.projectiles.get(id) else { return false };
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return false };
    if w.scratch.reset_pass || s.blasted {
        return false;
    }
    let Some(owner) = p.owner else { return false };
    let Some(row) = arr(class_p(w, p), super::BLASTS).get(usize::from(index)).and_then(mvs_data::Value::as_obj) else {
        return false;
    };
    let at = V2 { x: p.x, y: p.y };
    let attack = p.attack_id;
    let radius = num(row, "radius").expect("checked blast radius");
    let dir = direction(p.vx, num(row, "forward").expect("horizontal"), num(row, "up").expect("vertical"));
    let mut hit = HitPacket::from_props(&w.names, obj(row, "hit").expect("checked blast packet"), None);
    hit.knock_back_direction_vector = Some(DataVec { x: Some(-dir.x), y: Some(dir.y), z: None });
    let ProjectileExt::ScriptedShot(s) = &mut w.actors.projectiles.get_mut(id).expect("live shot").ext else {
        return false;
    };
    s.blasted = true;
    let me = ActorRef::Projectile(id);
    let team = w.fighter(owner).team.team;
    let types = [
        crate::real(OBJ_DAMAGE_DESTRUCTIBLE),
        crate::real(OBJ_PAWN),
        crate::real(OBJ_ITEM_DESTRUCTIBLE),
        crate::real(OBJ_PROJECTILE_DESTRUCTIBLE),
    ];
    for target in sphere_overlap_actors(w, at.x, at.y, radius, &types, &[ignore], -1.) {
        let ActorRef::Fighter(vic) = target else {
            if is_vulnerable_to(w, target, team, Some(owner)) {
                let ctx = DamageCall { hit_box: false, comp: None, clank: false, rows: Some(&[]) };
                do_damage(w, me, target, &hit, &ctx);
            }
            continue;
        };
        if !can_be_hit_by(w, team, Some(owner), vic) || w.fighter(vic).life.dead > 0. || no_hit_by_team(w, team, vic) {
            continue;
        }
        if projectile_blocks(w, &dealer(w, me), vic) {
            continue;
        }
        if invulnerable(w, vic) {
            let tick = w.flow.tick;
            attack_dodged(w, me, vic, attack, hit.base_knock_back.unwrap_or(0.), tick, None, false);
            continue;
        }
        dodge_over(w, me, vic);
        let source = dealer(w, me);
        if apply_projectile_hit(w, &source, vic, &hit, &[], at, Some(dir), &[], charge_pct(w, me)) {
            actor_hit_enemy(w, &source, vic);
        }
    }
    true
}

#[test]
fn kick_tracks_the_current_velocity() {
    for (vx, expected) in [(1., 0.7), (0., -0.7), (-1., -0.7)] {
        let kick = direction(vx, 0.7, 0.3);
        assert_eq!([kick.x, kick.y], [expected, 0.3]);
        let up = direction(vx, 0., 1.);
        assert_eq!([up.x, up.y], [0., 1.]);
    }
}
