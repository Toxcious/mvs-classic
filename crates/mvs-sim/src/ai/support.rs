//! Landings for bots and player stage hazards. Both use the surfaces
//! inside the current blast box, in stable stage order.
use super::util::Waypoint;
use crate::{
    Real,
    fighter::{FighterId, traces::solids},
    math::{max, min, narrow, ue},
    world::{World, stage::SOLID_FLOOR},
};
use mvs_collision::{Ground, solids::WALKABLE_Z};

pub(super) fn external(w: &World) -> bool {
    crate::world::stage::external(w) || crate::sandbox::build::blocks(w).iter().any(|b| b.kind.solid())
}

#[derive(Clone, Copy)]
struct Surface {
    l: Real,
    r: Real,
    a: Real,
    b: Real,
}

impl Surface {
    fn height(self, x: Real) -> Real {
        self.a + (self.b - self.a) * ((min(self.r, max(self.l, x)) - self.l) / (self.r - self.l))
    }

    fn centre(self) -> Real {
        (self.l + self.r) * 0.5
    }
}

fn surfaces(w: &World, mut visit: impl FnMut(Surface)) {
    let blast = &w.stage.blast;
    let left = min(blast.left, blast.right);
    let right = max(blast.left, blast.right);
    let mut add = |l: Real, r: Real, a: Real, b: Real| {
        let span = Surface { l, r, a, b };
        let (l, r) = (max(l, left), min(r, right));
        if l >= r {
            return;
        }
        let (a, b) = (span.height(l), span.height(r));
        if min(a, b) > blast.bottom && max(a, b) < blast.top {
            visit(Surface { l, r, a, b });
        }
    };
    let floor = w.stage.ground;
    add(narrow(floor.left), narrow(floor.right), narrow(floor.top), narrow(floor.top));
    for p in &w.stage.stage_platforms {
        add(p.left, p.right, p.top, p.top);
    }
    for (i, b) in crate::sandbox::build::blocks(w).iter().enumerate() {
        if !b.kind.solid() {
            continue;
        }
        let b = crate::sandbox::build::visible(w, i);
        let y = b.y + b.h * 0.5;
        add(b.x - b.w * 0.5, b.x + b.w * 0.5, y, y);
    }
    let Some(run) = &w.stage_run else { return };
    for b in &run.boxes {
        if !b.dead && b.flags & SOLID_FLOOR != 0 && b.on(run) {
            let g = b.ground(run);
            add(narrow(g.left), narrow(g.right), narrow(g.top), narrow(g.top));
        }
    }
    solids::with_solids(w, |all| {
        for p in &all.fighters {
            let s = &run.solids[p.solid as usize];
            if !s.enabled || p.flags & SOLID_FLOOR == 0 {
                continue;
            }
            // Counter-clockwise corners. Only faces running right to left
            // have an upward normal. Apply the same slope test as poly_floor.
            let (xs, ys) = (&p.poly.xs, &p.poly.ys);
            for i in 0..xs.len() {
                let j = (i + 1) % xs.len();
                let (l, r) = (narrow(xs[j]) + s.m.dx, narrow(xs[i]) + s.m.dx);
                let (a, b) = (narrow(ys[j]) + s.m.dy, narrow(ys[i]) + s.m.dy);
                if r > l && f64::from((r - l) / ue::size2d([r - l, b - a])) >= WALKABLE_Z {
                    add(l, r, a, b);
                }
            }
        }
    });
}

/// Prefer a place directly below the fighter. Otherwise aim for the nearest
/// edge, measuring both the horizontal gap and the height still to climb.
pub(crate) fn nearest(w: &World, id: FighterId) -> Ground {
    if !external(w) {
        return w.stage.ground;
    }
    let b = &w.fighter(id).body;
    let mut best: Option<(bool, Real, Ground)> = None;
    surfaces(w, |s| {
        let top = s.height(b.x);
        let gap = max(0., max(s.l - b.x, b.x - s.r));
        let dy = b.y - top;
        let over = gap == 0. && dy >= 0.;
        let dist = gap * gap + dy * dy;
        if best.is_none_or(|(above, d, _)| over && !above || over == above && dist < d) {
            best = Some((
                over,
                dist,
                Ground { left: f64::from(s.l), right: f64::from(s.r), top: f64::from(top), bottom: f64::from(top) },
            ));
        }
    });
    if let Some((_, _, g)) = best {
        return g;
    }
    // Every landing may be disabled during a transition. Stay near the
    // middle of the playable area until one returns. A parked floor can
    // sit thousands of units below the bottom blast line.
    let blast = &w.stage.blast;
    let x = f64::from((blast.left + blast.right) * 0.5);
    let y = f64::from((blast.top + blast.bottom) * 0.5);
    Ground { left: x, right: x, top: y, bottom: y }
}

pub(crate) fn for_each_top(w: &World, mut visit: impl FnMut(Real, Real, Real)) {
    surfaces(w, |s| visit(s.l, s.r, s.height(s.centre())));
}

pub(super) fn tops(w: &World) -> Vec<(Real, Real, Real)> {
    let mut tops = vec![];
    for_each_top(w, |l, r, y| tops.push((l, r, y)));
    tops
}

/// Authored points keep their order and recovery numbers while supported.
/// A live platform still has a destination when it has moved away from them.
pub(super) fn waypoints(w: &World, authored: impl Iterator<Item = Waypoint>) -> Vec<Waypoint> {
    let mut spans = Vec::new();
    surfaces(w, |s| spans.push(s));
    let mut points: Vec<_> = authored
        .filter(|p| {
            p.z < w.stage.blast.top
                && spans.iter().any(|s| {
                    let x = -p.y;
                    x >= s.l && x <= s.r && p.z >= s.height(x)
                })
        })
        .collect();
    for s in spans {
        let x = s.centre();
        let z = min(s.height(x) + 100., w.stage.blast.top);
        points.push(Waypoint { x: 0., y: -x, z, edge: false, recovery: 0. });
    }
    points
}
