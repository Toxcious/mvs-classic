//! Item drops use the match's ordinary ownerless item path. A stage projectile is a finite
//! ballistic sensor. Its slot, visible pose and swept collision share the same lifetime.

use super::{Logic, StageLogic, Trigger, World};
use crate::math::{min, to_int32};
use crate::world::items;
use crate::world::spawned_platform::BlockKind;
use crate::{State, real};
use mvs_stage::logic::Projectile;
use serde::{Deserialize, Serialize};

#[derive(State, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Flight {
    pub(super) origin: [i32; 2],
    pub(super) previous: [i32; 2],
    age: u16,
    pub(super) spent: bool,
}

impl Flight {
    pub(super) fn valid(&self) -> bool {
        self.age <= 3600 && self.previous.iter().chain(&self.origin).all(|n| n.unsigned_abs() <= 65535)
    }

    /// Integer ballistic motion relative to the launch. Reversing the velocity horizontally
    /// reflects the path exactly. The same number of ticks gives the same pose after a restore.
    fn target(&self, projectile: Projectile) -> [i32; 2] {
        let t = i64::from(self.age);
        let [vx, vy] = projectile.velocity.map(i64::from);
        let dx = vx * t / 60;
        let dy = (120 * vy * t - i64::from(projectile.gravity) * t * t) / 7200;
        let offset = |o: i32, d: i64| i32::try_from((i64::from(o) + d).clamp(-65535, 65535)).expect("bounded pose");
        [offset(self.origin[0], dx), offset(self.origin[1], dy)]
    }
}

pub(super) fn advance(w: &mut World, logic: &Logic, run: &mut StageLogic) {
    let mut shapes = None;
    for (i, spec) in logic.objects.iter().enumerate() {
        let o = &mut run.objects[i];
        if !o.active || !w.setup.allow_hazards {
            continue;
        }
        if let Some(drop) = &spec.item
            && crate::setup::items_on(&w.setup)
            && run.tick >= o.next_item
        {
            o.next_item = run.tick.saturating_add(u32::from(drop.period));
            let x = o.x + drop.at[0];
            let y = o.y + drop.at[1];
            let spawned = w.actors.items.len() < 32
                && w.names.get(&drop.class).is_some_and(|class| {
                    items::area_item_src(w, class)
                        .and_then(|src| items::spawn_area_item(w, class, src, real(x), real(y)))
                        .is_some()
                });
            if !spawned {
                run.event(Trigger::Blocked, i, -1, x, y, 0);
            }
            continue;
        }
        let Some(p) = spec.projectile else { continue };
        let [l, b, r, t] = spec.zone.expect("a projectile has a hit volume");
        let (cx, cy) = (real(l + r) * 0.5, real(b + t) * 0.5);
        let flight = o.flight.get_or_insert_with(|| Flight { origin: [o.x, o.y], ..Flight::default() });
        flight.previous = [o.x, o.y];
        flight.age += 1;
        let [x, y] = flight.target(p);
        let (ax, ay) = (real(o.x) + cx, real(o.y) + cy);
        let (bx, by) = (real(x) + cx, real(y) + cy);
        let obstacles = shapes.get_or_insert_with(|| {
            let mut list = w.blocker_shapes_read(BlockKind::Trace);
            list.boxes.push(w.stage.ground);
            list
        });
        let half = real(t - b) * 0.5;
        let radius = min(real(r - l) * 0.5, half);
        let hit = obstacles.view().capsule_sweep_all(ax, ay, bx, by, radius, half);
        if let Some(time) = hit {
            o.x += to_int32((bx - ax) * time);
            o.y += to_int32((by - ay) * time);
        } else {
            (o.x, o.y) = (x, y);
        }
        flight.spent = hit.is_some() || flight.age >= p.ticks;
        if hit.is_some() {
            let (x, y) = (o.x, o.y);
            run.event(Trigger::Contact, i, -1, x, y, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projectile_uses_the_launch_point_and_whole_ticks() {
        let shot = Projectile { velocity: [-300, 240], gravity: 480, ticks: 120 };
        let mut f = Flight { origin: [-50, 80], age: 30, ..Flight::default() };
        assert_eq!(f.target(shot), [-200, 140]);
        f.age = 60;
        assert_eq!(f.target(shot), [-350, 80]);
    }
}
