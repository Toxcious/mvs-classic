//! A projectile applying a timed heal on first contact with each allied fighter.
use super::ProjectileId;
use crate::combat::{boxes::WorldSphere, buffs::spawn_buff, hit::hurt_hit};
use crate::fighter::{FighterId, anim::sample_boxes};
use crate::registry::props::buff_mut;
use crate::{Real, World, name};

pub(crate) fn heal_ally(w: &mut World, pr: ProjectileId, vic: FighterId, seconds: Real, amount: Real) {
    let Some(p) = w.actors.projectiles.get(pr) else { return };
    let Some(owner) = p.owner else { return };
    let hit_collision = p.hit_on && !p.dead && !p.no_collision;
    let sphere =
        WorldSphere { x: p.x, y: p.y, z: p.sphere_3d.then_some(0.0), r: p.hit_radius, ..WorldSphere::default() };
    let vf = w.fighter(vic);
    if !hit_collision
        || vic == owner
        || vf.team.team != w.fighter(owner).team.team
        || vf.life.dead != 0.0
        || crate::fighter::no_hit(w, vic)
        || p.healed_allies.contains(&vf.id)
    {
        return;
    }
    let vid = vf.id;
    let mut vp = Vec::new();
    if !sample_boxes(w, vic, &mut vp) {
        return;
    }
    if hurt_hit(w, vic, &[sphere], &vp).is_none() {
        return;
    }
    if let Some(p) = w.actors.projectiles.get_mut(pr) {
        p.healed_allies.insert(vid);
    }
    let cls = name!("Buff_HealOverTime_C");
    if let Some(b) = spawn_buff(w, vic, cls, seconds, Some(1), Some(owner), true, None)
        && let Some(e) = buff_mut(w, b)
    {
        e.heal_amt = Some(amount);
    }
}
