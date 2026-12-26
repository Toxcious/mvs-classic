//! Upright capsule sweeps against the stage block, platform boxes and
//! polygon solids, in the same order as the pawn blocker query.

use super::Surface;
use crate::{
    Real,
    actors::scripted::ScriptedBody,
    math::{max, min, narrow},
    world::stage_query::{ShapeRef, Shapes},
};
use mvs_collision::{
    Ground,
    capsule::{capsule_gap, capsule_sweep},
    capsule_mtd::{Mtd, capsule_mtd},
    solids::WALKABLE_Z,
};

pub(super) struct Space<'a> {
    pub ground: &'a Ground,
    pub shapes: Shapes<'a>,
    pub radius: Real,
    pub half_height: Real,
    pub ignore: Option<Surface>,
}

#[derive(Clone, Copy)]
pub(super) struct Hit<'a> {
    pub t: Real,
    pub nx: Real,
    pub ny: Real,
    pub depth: Option<Real>,
    shape: ShapeRef<'a>,
}

impl Hit<'_> {
    fn adjustment(self) -> (Real, Real) {
        let depth = self.depth.unwrap_or(0.);
        let d = if depth > 0. { depth + 0.125 } else { 0.25 };
        (self.nx * d, self.ny * d)
    }
}

impl<'a> Space<'a> {
    fn all(&self) -> impl Iterator<Item = ShapeRef<'a>> {
        std::iter::once(ShapeRef::Box(self.ground))
            .chain(self.shapes.iter())
            .filter(|&b| self.ignore.is_none_or(|ignore| Surface::of(b) != ignore))
    }

    /// The base already moved. Its own new box must not push the capsule
    /// out a second time. A disabled or destroyed base no longer carries.
    pub(super) fn carry(&self, s: &mut ScriptedBody, base: Surface, dx: Real, dy: Real) {
        if (dx != 0. || dy != 0.) && self.shapes.iter().any(|b| Surface::of(b) == base) {
            let others = Space { ignore: Some(base), ..*self };
            others.safe_move(s, dx, dy);
        }
    }

    fn overlaps(&self, shape: ShapeRef, x: Real, y: Real, inflate: Real) -> bool {
        let r = self.radius;
        match shape {
            ShapeRef::Box(g) => capsule_gap(x, y, r, self.half_height, g) < f64::from(r + inflate),
            ShapeRef::Poly(p) => {
                let h = self.half_height - r;
                p.seg_dist2(x, y - h, x, y + h) < (r + inflate) * (r + inflate)
            }
        }
    }

    fn separation(&self, shape: ShapeRef, x: Real, y: Real) -> Mtd {
        let r = self.radius;
        let h = self.half_height - r;
        match shape {
            ShapeRef::Box(g) => capsule_mtd(g, x, y, r, h, 0., 1.),
            ShapeRef::Poly(p) => p.mtd(x, y, r, h, 0., 1.),
        }
    }

    fn normal(&self, shape: ShapeRef, x: Real, y: Real) -> (Real, Real) {
        let h = self.half_height - self.radius;
        let (qx, qy) = match shape {
            ShapeRef::Box(g) => {
                (max(narrow(g.left), min(x, narrow(g.right))), max(narrow(g.bottom), min(y, narrow(g.top))))
            }
            ShapeRef::Poly(p) => p.closest(x, y),
        };
        let nx = x - qx;
        let ny = max(y - h, min(qy, y + h)) - qy;
        let n = (nx * nx + ny * ny).sqrt();
        if n > 0. { (nx / n, ny / n) } else { (0., 1.) }
    }

    /// A start inside a blocker takes precedence over any sweep. During
    /// depenetration only, the move may leave a blocker along its normal.
    fn first(&self, s: &ScriptedBody, dx: Real, dy: Real, escaping: bool) -> Option<Hit<'a>> {
        let (x, y) = (s.x, s.y);
        let (r, hh) = (self.radius, self.half_height);
        let mut overlap = None;
        let mut best = f64::INFINITY;
        let mut sweep = None;
        let mut earliest = f64::INFINITY;
        for shape in self.all() {
            if self.overlaps(shape, x, y, 0.) {
                let m = self.separation(shape, x, y);
                let dot = m.nx * f64::from(dx) + m.ny * f64::from(dy);
                if (!escaping || dot <= 0.) && dot < best {
                    best = dot;
                    overlap =
                        Some(Hit { t: 0., nx: narrow(m.nx), ny: narrow(m.ny), depth: Some(narrow(m.depth)), shape });
                }
                continue;
            }
            if overlap.is_some() {
                continue;
            }
            let t = match shape {
                ShapeRef::Box(g) => capsule_sweep(x, y, x + dx, y + dy, r, hh, g),
                ShapeRef::Poly(p) => p.capsule_sweep(x, y, x + dx, y + dy, r, hh).map(f64::from),
            };
            let Some(t) = t.filter(|&t| t < earliest) else { continue };
            let (nx, ny) = self.normal(shape, x + dx * narrow(t), y + dy * narrow(t));
            if t == 0. && nx * dx + ny * dy >= 0. {
                continue;
            }
            earliest = t;
            sweep = Some(Hit { t: narrow(t), nx, ny, depth: None, shape });
        }
        overlap.or(sweep)
    }

    pub(super) fn floor(&self, s: &ScriptedBody) -> Option<ShapeRef<'a>> {
        self.first(s, 0., -1.25, false).filter(|h| f64::from(h.ny) >= WALKABLE_Z).map(|h| h.shape)
    }

    fn sweep(&self, s: &mut ScriptedBody, dx: Real, dy: Real, escaping: bool) -> Option<Hit<'a>> {
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 4e-4 {
            return None;
        }
        let Some(mut hit) = self.first(s, dx, dy, escaping) else {
            s.x += dx;
            s.y += dy;
            return None;
        };
        // MoveComponent's PullBackHit leaves a gap for the next pass.
        let back = min(max(0.1, 0.1 / len), 1. / len) + 0.001;
        hit.t = max(hit.t - back, 0.);
        s.x += dx * hit.t;
        s.y += dy * hit.t;
        Some(hit)
    }

    /// SafeMoveUpdatedComponent retries a trapped start with a minimum
    /// translation, a combined adjustment in a corner, then the intended move.
    pub(super) fn safe_move(&self, s: &mut ScriptedBody, dx: Real, dy: Real) -> Option<Hit<'a>> {
        let hit = self.sweep(s, dx, dy, false)?;
        if hit.depth.is_none() {
            return Some(hit);
        }
        let (ax, ay) = hit.adjustment();
        if ax == 0. && ay == 0. {
            return Some(hit);
        }
        if !self.all().any(|b| self.overlaps(b, s.x + ax, s.y + ay, 0.1)) {
            s.x += ax;
            s.y += ay;
        } else {
            let (x, y) = (s.x, s.y);
            let moved = |s: &mut ScriptedBody, mx: Real, my: Real| {
                let h = self.sweep(s, mx, my, true);
                (s.x != x || s.y != y || mx * mx + my * my <= 16e-8, h)
            };
            let (mut free, second) = moved(s, ax, ay);
            if !free && let Some(h) = second.filter(|h| h.depth.is_some()) {
                let (sx, sy) = h.adjustment();
                if (sx != ax || sy != ay) && (ax + sx != 0. || ay + sy != 0.) {
                    free = moved(s, ax + sx, ay + sy).0;
                }
            }
            if !free && !moved(s, ax + dx, ay + dy).0 && (dx * ax + dy * ay <= 0. || !moved(s, dx, dy).0) {
                return Some(hit);
            }
        }
        self.sweep(s, dx, dy, true)
    }
}
