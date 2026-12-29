//! Player stages turn a box about its centre in the match plane. The polygon
//! is rebuilt from the authored box, never from the previous tick's corners.
use super::{World, stage};
use crate::{
    Real,
    consts::DELTA_SECONDS,
    fighter::{
        FighterId,
        body::{self, PlatformRef},
        traces::{self, solids::PolyBlock},
    },
    math::{max, min, narrow, real, ue},
    state::{StateHash, StateHasher},
};
use mvs_collision::{
    Ground,
    capsule::{capsule_gap, capsule_sweep},
    solids::{Poly, poly_floor, poly_out, poly_top},
};

/// A solid stays a polygon after it first turns, even when it returns to zero.
/// This keeps references held by a fighter, item or projectile valid.
#[derive(Clone, Copy, Default, Debug)]
pub struct Rotation {
    pub angle: Option<i32>,
    pub delta: Option<i32>,
}

impl StateHash for Rotation {
    fn hash_state(&self, h: &mut StateHasher) {
        if let Some(angle) = self.angle {
            angle.hash_state(h);
            self.delta.hash_state(h);
        }
    }
}

fn radians(angle: i32) -> Real {
    ue::deg_to_rad(real(angle) * 0.01)
}

fn basis(angle: i32) -> [Real; 2] {
    match angle.rem_euclid(36000) {
        0 => [1., 0.],
        9000 => [0., 1.],
        18000 => [-1., 0.],
        27000 => [0., -1.],
        _ => {
            let (s, c) = ue::sin_cos(radians(angle));
            [c, s]
        }
    }
}

fn rotate([x, y]: [Real; 2], [c, s]: [Real; 2]) -> [Real; 2] {
    [x * c - y * s, x * s + y * c]
}

/// Edge followers store local vectors in UE axes, with Y opposite sim X.
pub(crate) fn edge([depth, y, z]: [f64; 3], angle: i32) -> [f64; 3] {
    let [x, y] = rotate([narrow(-y), narrow(z)], basis(angle));
    [depth, f64::from(-x), f64::from(y)]
}

pub(crate) fn section(bounds: [f64; 4], angle: i32) -> Poly {
    let [l, r, b, t] = bounds.map(narrow);
    let (cx, cy) = ((l + r) * 0.5, (b + t) * 0.5);
    let cs = basis(angle);
    let mut p = Poly { xs: Vec::with_capacity(4), ys: Vec::with_capacity(4) };
    for (x, y) in [(l, b), (r, b), (r, t), (l, t)] {
        let [dx, dy] = rotate([x - cx, y - cy], cs);
        p.xs.push(f64::from(cx + dx));
        p.ys.push(f64::from(cy + dy));
    }
    p
}

fn tangent([x, y]: [Real; 2], delta: i32) -> [Real; 2] {
    let speed = radians(delta) / DELTA_SECONDS;
    [-y * speed, x * speed]
}

/// A jump or a walk off the edge inherits the velocity at the foot, in
/// addition to the base's translation. The fighter stays upright.
pub(crate) fn release_velocity(w: &World, i: u32, f: FighterId) -> Option<[Real; 2]> {
    let run = w.stage_run.as_ref()?;
    let s = run.solids.get(i as usize)?;
    let delta = s.rotation.delta.filter(|&d| d != 0)?;
    let b = run.boxes.iter().find(|b| b.solid == i)?;
    let foot = &w.fighter(f).body;
    let x = foot.x - s.m.dx - (b.l0 + b.r0) * 0.5;
    let y = foot.y - body::cap_half(w, f) - body::rest_gap(w, f) - s.m.dy - (b.t0 + b.b0) * 0.5;
    Some(tangent([x, y], delta))
}

/// A staged capsule. A turn blocked at any substep must leave all pawns alone.
struct Pawn {
    id: FighterId,
    x: Real,
    y: Real,
    r: Real,
    hh: Real,
    gap: Real,
    riding: bool,
    release: Option<[Real; 2]>,
    pushed: bool,
}

impl Pawn {
    fn commit(self, w: &mut World) {
        if let Some([vx, vy]) = self.release {
            body::set_grounded(w, self.id, false);
            let b = &mut w.fighter_mut(self.id).body;
            b.vx += vx;
            b.vy += vy;
        } else if self.pushed && self.y > w.fighter(self.id).body.y {
            body::set_grounded(w, self.id, false);
        }
        let b = &mut w.fighter_mut(self.id).body;
        b.x = self.x;
        b.y = self.y;
    }
}

struct Motion {
    bounds: [f64; 4],
    pivot: [Real; 2],
    offset: [Real; 2],
    shift: [Real; 2],
    old: i32,
    delta: i32,
}

impl Motion {
    fn sweep(&self, w: &mut World, solid: u32, slot: u32) -> bool {
        let [cx, cy] = self.pivot;
        let [dx, dy] = self.shift;
        let [ox, oy] = self.offset;
        let radius = ue::size2d([narrow(self.bounds[1]) - cx, narrow(self.bounds[3]) - cy]);
        let mut pawns = Vec::new();
        let mut stride = 8.;
        for id in w.fighters.ids() {
            let f = w.fighter(id);
            if f.life.dead > 0. || body::no_collision(w, id) {
                continue;
            }
            let (x, y) = (f.body.x, f.body.y);
            let (r, hh) = (body::cap_radius(w, id), body::cap_half(w, id));
            let riding = f.body.on_floor
                && (f.platforms.base == Some(PlatformRef::Solid(slot))
                    || f.platforms.base == Some(PlatformRef::Poly(solid)));
            if !riding && ((x - cx - ox).abs() > radius + r + dx.abs() || (y - cy - oy).abs() > radius + hh + dy.abs())
            {
                continue;
            }
            stride = min(stride, max(1., r * 0.5));
            pawns.push(Pawn { id, x, y, r, hh, gap: body::rest_gap(w, id), riding, release: None, pushed: false });
        }
        if pawns.is_empty() {
            return true;
        }

        // Bound travel of the tip between collision checks. An extreme
        // request near a pawn waits instead of tunnelling or stalling a tick.
        let distance = ue::size2d(self.shift) + radius * radians(self.delta).abs();
        if distance >= 128. * stride {
            return false;
        }
        let steps = 1 + ue::floor_to_int(distance / stride);
        let walls = obstacles(w, solid);
        let mut previous = section(self.bounds, self.old);
        let mut from = self.old;
        let mut last = [ox - dx, oy - dy];
        for step in 1..=steps {
            let angle = self.old + self.delta * step / steps;
            let cs = basis(angle - from);
            let poly = section(self.bounds, angle);
            let t = real(steps - step) / real(steps);
            let (u, v) = (ox - dx * t, oy - dy * t);
            for p in &mut pawns {
                let (mut x, mut y) = (p.x, p.y);
                if p.riding && self.delta == 0 {
                    x += u - last[0];
                    y += v - last[1];
                } else if p.riding {
                    let top = narrow(poly_top(&previous, last[0], last[1], x));
                    let foot = rotate([x - cx - last[0], top - cy - last[1]], cs);
                    x = cx + u + foot[0];
                    let (walk, height) = poly_floor(&poly, u, v, x, p.r);
                    if walk && height.is_finite() {
                        y = narrow(height) + p.hh + p.gap;
                    } else {
                        p.riding = false;
                        let [vx, vy] = tangent(foot, self.delta);
                        p.release = Some([vx + dx / DELTA_SECONDS, vy + dy / DELTA_SECONDS]);
                    }
                }
                if !p.riding
                    && let Some(hit) = poly_out(&poly, u, v, x, y, p.r, p.hh - p.r)
                {
                    let depth = narrow(hit.depth) + 0.125;
                    x += depth * narrow(hit.nx);
                    y += depth * narrow(hit.ny);
                    p.pushed = true;
                }
                if (x != p.x || y != p.y) && walls.iter().any(|g| g.blocks([p.x, p.y], [x, y], p.r, p.hh)) {
                    return false;
                }
                p.x = x;
                p.y = y;
            }
            previous = poly;
            from = angle;
            last = [u, v];
        }
        for p in pawns {
            // Translation alone still uses the movement pass's base follow.
            if !p.riding || self.delta != 0 {
                p.commit(w);
            }
        }
        true
    }
}

struct Obstacle {
    bounds: Ground,
    poly: Option<PolyBlock>,
}

impl Obstacle {
    fn rect(bounds: Ground) -> Self {
        Self { bounds, poly: None }
    }

    fn blocks(&self, [ax, ay]: [Real; 2], [bx, by]: [Real; 2], r: Real, hh: Real) -> bool {
        let g = &self.bounds;
        let Some(t) = capsule_sweep(ax, ay, bx, by, r, hh, g) else { return false };
        // A rider can pass through the open corner of an adjacent ramp's
        // bounds. If already touching, allow the capsule to leave the face.
        if let Some(p) = &self.poly {
            let Some(t) = p.capsule_sweep(ax, ay, bx, by, r, hh) else { return false };
            if t > 0. {
                return t < 1.;
            }
            let depth = |x, y| poly_out(&p.poly, p.ox, p.oy, x, y, r, hh - r).map_or(0., |hit| hit.depth);
            return depth(bx, by) > depth(ax, ay);
        }
        if t > 0. { t < 1. } else { capsule_gap(bx, by, r, hh, g) < capsule_gap(ax, ay, r, hh, g) }
    }
}

fn obstacles(w: &mut World, solid: u32) -> Vec<Obstacle> {
    let geometry = traces::stage_solids(w);
    let run = w.stage_run.as_ref().expect("a bound stage");
    let mut walls = vec![Obstacle::rect(w.stage.ground)];
    walls.extend(stage::runtime_floor_boxes(w).filter(|s| s.state.enabled).map(|s| Obstacle::rect(s.ground())));
    walls.extend(
        run.boxes.iter().filter(|b| !b.dead && b.solid != solid && b.on(run)).map(|b| Obstacle::rect(b.ground(run))),
    );
    for p in &geometry.fighters {
        let s = &run.solids[p.solid as usize];
        if s.enabled && p.solid != solid {
            let poly = traces::solids::poly_block(w, p);
            walls.push(Obstacle { bounds: poly.bounds(), poly: Some(poly) });
        }
    }
    walls
}

/// A request is absolute. Follow the shorter arc across the zero-degree seam.
/// On a blocked carry the caller restores the previous translation too.
pub(super) fn turn(w: &mut World, solid: u32, angle: i32) -> Option<i32> {
    let s = &mut w.stage_run.as_mut().expect("a bound stage").solids[solid as usize];
    if s.rotation.angle.is_some() {
        s.rotation.delta = Some(0);
    }
    let run = w.stage_run.as_ref().expect("a bound stage");
    let s = &run.solids[solid as usize];
    let old = s.rotation.angle.unwrap_or_default();
    let shifted = s.m.mx != 0. || s.m.my != 0.;
    if angle == old && !shifted {
        return Some(angle);
    }
    let slot = run.boxes.iter().position(|b| b.solid == solid);
    let delta = (angle - old + 18000).rem_euclid(36000) - 18000;
    let moving = s.enabled && !s.fresh && (shifted || delta != 0);
    let first = s.rotation.angle.is_none();
    if let Some(index) = slot
        && moving
    {
        let b = &run.boxes[index];
        let motion = Motion {
            bounds: [b.l0, b.r0, b.b0, b.t0].map(f64::from),
            pivot: [(b.l0 + b.r0) * 0.5, (b.b0 + b.t0) * 0.5],
            offset: [s.m.dx, s.m.dy],
            shift: [s.m.mx, s.m.my],
            old,
            delta,
        };
        if !motion.sweep(w, solid, u32::try_from(index).expect("a solid box index")) {
            return None;
        }
        if !w.actors.projectiles.is_empty() {
            traces::edges::stage_moved(w, index, delta);
        }
    }
    if angle == old {
        return Some(angle);
    }
    let run = w.stage_run.as_mut().expect("a bound stage");
    run.solids[solid as usize].rotation = Rotation { angle: Some(angle), delta: Some(if moving { delta } else { 0 }) };
    w.scratch.solids = None;
    if let Some(index) = slot
        && first
    {
        // Retire only the box representation. The same solid remains live.
        run.boxes[index].dead = true;
        let old = PlatformRef::Solid(u32::try_from(index).expect("a solid box index"));
        let new = PlatformRef::Poly(solid);
        for id in w.fighters.ids().collect::<Vec<_>>() {
            let p = &mut w.fighter_mut(id).platforms;
            for r in [&mut p.base, &mut p.walk_base, &mut p.swept_base] {
                if *r == Some(old) {
                    *r = Some(new);
                }
            }
            if p.swept_hit == Some(Some(old)) {
                p.swept_hit = Some(Some(new));
            }
        }
    }
    Some(angle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_collision::solids::poly_bounds;

    #[test]
    fn a_carried_fighter_can_pass_an_angled_deck_but_cannot_cross_it() {
        let p = PolyBlock {
            solid: 0,
            poly: section([-300., 300., -20., 20.], 4500).into(),
            ox: 0.,
            oy: 0.,
            is_static: true,
        };
        let ramp = Obstacle { bounds: p.bounds(), poly: Some(p) };
        assert!(!ramp.blocks([-300., 150.], [-100., 150.], 20., 30.));
        assert!(ramp.blocks([-300., 150.], [300., 150.], 20., 30.));
    }

    #[test]
    fn turning_through_a_quarter_uses_the_shaft_and_preserves_the_pivot() {
        let shape = [-290., 310., 330., 370.];
        let p = section(shape, 9000);
        let g = poly_bounds(&p, 0., 0.);
        assert_eq!((g.left, g.right, g.bottom, g.top), (-10., 30., 50., 650.));
        assert!(poly_out(&p, 0., 0., 10., 550., 8., 5.).is_some());
        assert!(poly_out(&p, 0., 0., 210., 350., 8., 5.).is_none());
        assert_eq!(section(shape, -27000).xs, p.xs);
        assert!(tangent([100., 0.], 150)[1] > 0.);
        assert!(tangent([100., 0.], -150)[1] < 0.);
    }
}
