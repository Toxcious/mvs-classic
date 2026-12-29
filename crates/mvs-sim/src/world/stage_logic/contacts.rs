//! Hit, item and overlap sensors sampled in declaration order. A contact queues input for the
//! next world tick. Commands can never change the list being traversed.

use super::{MAX_PROJECTILES, ObjectState, StageLogic, Trigger, World, slot};
use crate::combat::boxes::{CH_HURT, WorldSphere, shape_over_box};
use crate::combat::phases;
use crate::fighter::{FighterId, anim, body, moves};
use crate::math::{max, min, narrow, to_int32};
use crate::{Real, real};
use mvs_stage::logic::{Effect, Logic, Object};

type Bounds = [Real; 4];

fn overlaps(w: &World, f: FighterId, [l, b, r, t]: Bounds) -> bool {
    let fighter = w.fighter(f);
    if fighter.life.dead > 0.0 {
        return false;
    }
    let body = &fighter.body;
    let (rad, half) = (body::cap_radius(w, f), body::cap_half(w, f));
    body.x + rad >= l && body.x - rad <= r && body.y + half >= b && body.y - half <= t
}

/// A disabled slab may move between the hit and the requested rebuild. Check its actual target,
/// including its rotated extent, even on a stage with no sensor at this location.
pub(super) fn blocked(w: &World, spec: &Object, state: &ObjectState) -> bool {
    let Some(solid) = spec.solid else { return false };
    let s = &w.data.stage.solids.as_ref().expect("a bound solid")[solid as usize];
    let x = -narrow(s.center[1]) + real(state.x);
    let y = narrow(s.center[2]) + real(state.y);
    let u = narrow(s.half_extent[1]);
    let v = narrow(s.half_extent[2]);
    let angle = real(state.centidegrees) * (std::f32::consts::PI / 18000.0);
    let (sin, cos) = (crate::math::ue::sinf(angle).abs(), crate::math::ue::cosf(angle).abs());
    let (dx, dy) = (u * cos + v * sin, u * sin + v * cos);
    w.fighters.ids().any(|f| overlaps(w, f, [x - dx, y - dy, x + dx, y + dy]))
}

fn contains([l, b, r, t]: Bounds, x: Real, y: Real) -> bool {
    x >= l && y >= b && x <= r && y <= t
}

/// Test the whole projectile step, including one that crossed a small switch in a single frame.
fn crossed([l, b, r, t]: Bounds, ax: Real, ay: Real, bx: Real, by: Real) -> bool {
    let mut enter = 0.0;
    let mut leave = 1.0;
    for (lo, hi, a, d) in [(l, r, ax, bx - ax), (b, t, ay, by - ay)] {
        if d == 0.0 {
            if a < lo || a > hi {
                return false;
            }
        } else {
            let (first, last) = ((lo - a) / d, (hi - a) / d);
            enter = max(enter, min(first, last));
            leave = min(leave, max(first, last));
        }
    }
    enter <= leave
}

fn melee(w: &mut World, f: FighterId) -> Vec<WorldSphere> {
    let fighter = w.fighter(f);
    if fighter.life.dead > 0.0 || fighter.montages.active_hits.is_empty() {
        return vec![];
    }
    let Some(pose) = phases::sample(w, f) else { return vec![] };
    let hits = phases::take_actives(w, f);
    let mut shapes = Vec::new();
    for h in hits.iter() {
        shapes.extend(phases::hit_spheres(w, f, &h.p, &pose, CH_HURT, 0.0, Real::INFINITY, None));
    }
    phases::give_actives(w, hits);
    anim::put_pose(w, pose);
    shapes
}

fn hit_zone([l, b, r, t]: Bounds) -> WorldSphere {
    let (dx, dy) = ((r - l) * 0.5, (t - b) * 0.5);
    WorldSphere {
        x: (l + r) * 0.5,
        y: (b + t) * 0.5,
        z: Some(0.0),
        bx: Some([dx, 0.0, 0.0, 0.0, dy, 0.0, 0.0, 0.0, 65535.0]),
        ..WorldSphere::default()
    }
}

fn strike(run: &mut StageLogic, i: usize, actor: i32, x: i32, y: i32, projectile: i32) {
    run.event(Trigger::Hit, i, actor, x, y, projectile);
    if run.objects[i].health != 0 {
        run.objects[i].health -= 1;
        if run.objects[i].health == 0 {
            run.event(Trigger::Broken, i, actor, x, y, projectile);
        }
    }
}

fn effect(w: &mut World, f: FighterId, effect: Effect, entering: bool) {
    if !crate::world::own_rules::can_apply_effect(w, f) {
        return;
    }
    match effect {
        Effect::Damage { damage, knockback, direction: [dx, dy] } if entering => {
            let (x, y) = (real(dx), real(dy));
            let len = (x * x + y * y).sqrt();
            crate::world::own_rules::rule_hit(
                w,
                f,
                w.names.get(&w.data.stage.name).expect("a bound stage"),
                [real(damage), real(knockback), 2.0],
                moves::V2 { x: x / len, y: y / len },
                crate::name!("sfx_shared_combat_charge_hit_large"),
            );
        }
        Effect::Launch { velocity: [x, y] } if entering => {
            moves::net_impulse(w, f, real(x), real(y), true, true, 0.0, false, 0.0);
        }
        Effect::Push { velocity: [x, y] } => {
            let dt = crate::consts::DT;
            moves::sweep_move(w, f, w.fighter(f).body.x + real(x) * dt, body::actor_y(w, f) + real(y) * dt);
        }
        Effect::Portal { to: [x, y] } if entering => {
            moves::teleport_move(w, f, real(x), real(y));
        }
        _ => {}
    }
}

pub(super) fn collect(w: &mut World, logic: &Logic, run: &mut StageLogic) {
    if run.fault.is_some() || !logic.objects.iter().any(|o| o.zone.is_some()) {
        return;
    }
    let attacks: Vec<_> = (0..w.players.len()).map(|i| melee(w, w.players[i])).collect();
    let mut effects = Vec::new();
    for (i, spec) in logic.objects.iter().enumerate() {
        if spec.hazard && !w.setup.allow_hazards {
            continue;
        }
        let Some(zone) = run.objects[i].zone(spec) else { continue };
        let zone = zone.map(real);
        let hit_box = hit_zone(zone);
        let active = run.objects[i].active;
        let mut occupants = 0;
        let mut striking = 0;
        for (k, (&f, hits)) in w.players.iter().zip(&attacks).take(32).enumerate() {
            let bit = 1u32 << k;
            let body = &w.fighter(f).body;
            let (x, y) = (to_int32(body.x), to_int32(body.y));
            let inside = overlaps(w, f, zone)
                || run.objects[i].flight.as_ref().is_some_and(|flight| {
                    if w.fighter(f).life.dead > 0.0 {
                        return false;
                    }
                    let [l, b, r, t] = spec.zone.expect("a projectile has a hit volume").map(real);
                    let (rad, half) = (body::cap_radius(w, f), body::cap_half(w, f));
                    let [px, py] = flight.previous.map(real);
                    crossed(
                        [body.x - r - rad, body.y - t - half, body.x - l + rad, body.y - b + half],
                        px,
                        py,
                        real(run.objects[i].x),
                        real(run.objects[i].y),
                    )
                });
            if inside {
                occupants |= bit;
            }
            if !active {
                continue;
            }
            let was_inside = run.objects[i].occupants & bit != 0;
            if inside != was_inside {
                let kind = if inside { Trigger::Enter } else { Trigger::Exit };
                run.event(kind, i, slot(k), x, y, 0);
            }
            if inside && let Some(e) = spec.effect {
                effects.push((f, e, !was_inside));
                if let Some(flight) = &mut run.objects[i].flight {
                    flight.spent = true;
                }
            }
            if hits.iter().any(|s| shape_over_box(s, &hit_box)) {
                striking |= bit;
                if run.objects[i].melee & bit == 0 {
                    strike(run, i, slot(k), x, y, -1);
                }
            }
        }
        run.objects[i].occupants = occupants;
        run.objects[i].melee = striking;
        if !active {
            continue;
        }
        let mut projectiles = Vec::new();
        for (_, p) in w.actors.projectiles.iter().take(MAX_PROJECTILES) {
            if !p.dead && crossed(zone, p.prev_x, p.prev_y, p.x, p.y) {
                if !run.objects[i].projectiles.contains(&p.seq) {
                    let owner = w.players.iter().position(|&id| Some(id) == p.owner).map_or(-1, slot);
                    strike(run, i, owner, to_int32(p.x), to_int32(p.y), p.seq);
                }
                projectiles.push(p.seq);
            }
        }
        run.objects[i].projectiles = projectiles;
        let mut items = Vec::new();
        for (_, item) in w.actors.items.iter().take(MAX_PROJECTILES) {
            if !item.dead && !item.held && !item.pooled && contains(zone, item.x, item.y) {
                if !run.objects[i].items.contains(&item.seq) {
                    run.event(Trigger::Item, i, -1, to_int32(item.x), to_int32(item.y), item.seq);
                }
                items.push(item.seq);
            }
        }
        run.objects[i].items = items;
    }
    for (f, e, entering) in effects {
        effect(w, f, e, entering);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projectile_crosses_a_switch_without_finishing_inside() {
        let switch = [-560.0, 5.0, -440.0, 135.0];
        assert!(crossed(switch, -700.0, 50.0, -300.0, 50.0));
        assert!(crossed(switch, -300.0, 50.0, -700.0, 50.0));
        assert!(!crossed(switch, -700.0, 150.0, -300.0, 150.0));
        assert!(!crossed(switch, -300.0, 50.0, -10.0, 50.0));
    }
}
