//! Authored terrain shares the stage's collision and based movement. Never
//! push a pawn out of a newly built wall or crush a rider against a ceiling.
use super::{FighterId, World, fighter, stage};
use crate::fighter::{PlatformRef, body};
use crate::math::dbl;
use mvs_collision::{Ground, capsule::capsule_sweep};

// The stage already counts the pass-through platforms. Charge the same
// budget for solid helpers, which live only in the run-time list.
pub(super) fn count(w: &World) -> usize {
    w.stage.stage_platforms.len() + stage::runtime_floor_boxes(w).filter(|s| s.spec < 0).count()
}

fn base(s: &stage::RuntimeSolid) -> PlatformRef {
    match s.solid {
        stage::RuntimeBox::Platform(i) => PlatformRef::Stage(i),
        _ => PlatformRef::Runtime(s.spec),
    }
}

// Moving helpers run on the world clock. On a skipped fighter tick the
// normal movement pass does not run, so carry the rider here exactly once.
pub(crate) fn hold_rider(w: &mut World, f: FighterId) {
    if let Some(b) = w.fighter(f).platforms.base
        && w.runtime_solids.iter().flatten().any(|s| s.spec < 0 && base(s) == b)
    {
        body::base_update(w, f, false);
    }
}

pub(super) fn fits(w: &mut World, d: &stage::RuntimeSolidSpec) -> bool {
    let [_, x, y] = d.center;
    let [_, a, b] = d.half_extent;
    let g =
        Ground { left: f64::from(-x - a), right: f64::from(-x + a), bottom: f64::from(y - b), top: f64::from(y + b) };
    clear(w, None, Some(g), 0., 0.)
}

pub(super) fn translate(w: &mut World, spec: i32, dx: f32, dy: f32) {
    if dx == 0. && dy == 0. {
        return;
    }
    let Some(s) = body::runtime_solid(w, spec) else { return };
    let (x, y) = s.at();
    let wall = (s.solid == stage::RuntimeBox::Floor).then(|| s.ground());
    if clear(w, Some(base(s)), wall, dx, dy) {
        stage::runtime_solid_place(w, spec, x + dx, y + dy);
    }
}

// Read the live list, including walls made earlier in this pass. The
// fighters' cached platform lists are rebuilt only after helper service.
fn obstructed(w: &World, own: Option<PlatformRef>, hit: impl Fn(Ground) -> bool) -> bool {
    if hit(w.stage.ground) || stage::runtime_floor_boxes(w).any(|s| Some(base(s)) != own && hit(s.ground())) {
        return true;
    }
    let Some(run) = &w.stage_run else { return false };
    if run.boxes.iter().any(|b| !b.dead && b.on(run) && hit(b.ground(run))) {
        return true;
    }
    // Conservatively reserve polygon bounds, including any stage motion.
    w.scratch.solids.as_ref().is_some_and(|solids| {
        solids.fighters.iter().any(|p| {
            let s = &run.solids[p.solid as usize];
            s.enabled && hit(mvs_collision::solids::poly_bounds(&p.poly, s.m.dx, s.m.dy))
        })
    })
}

fn clear(w: &mut World, own: Option<PlatformRef>, wall: Option<Ground>, dx: f32, dy: f32) -> bool {
    // A restored snapshot may not have rebuilt the polygon cache yet.
    // Use the same preparation as platforms_of_frame, before reading it.
    if fighter::traces::solids::cached(w).is_none() && w.stage_run.as_ref().is_some_and(|run| !run.solids.is_empty()) {
        fighter::traces::stage_solids(w);
    }
    // The full swept rectangle prevents tunnelling through a thin wall.
    // Exact edge contact is legal, e.g. a wall sitting on the floor.
    if let Some(g) = wall {
        let (x, y) = (f64::from(dx), f64::from(dy));
        if obstructed(w, own, |b| {
            g.left + dbl::min(x, 0.) < b.right
                && g.right + dbl::max(x, 0.) > b.left
                && g.bottom + dbl::min(y, 0.) < b.top
                && g.top + dbl::max(y, 0.) > b.bottom
        }) {
            return false;
        }
    }
    for &f in w.pawns.as_deref().unwrap_or(&w.players) {
        let fi = w.fighter(f);
        if fi.life.dead != 0. {
            continue;
        }
        let x = fi.body.x;
        let y = fighter::actor_y(w, f);
        let r = fighter::cap_radius(w, f);
        let h = fighter::capsule_half(w, f);
        if own.is_some() && fi.platforms.base == own {
            // Every rider must have room before any of them move.
            if obstructed(w, own, |b| capsule_sweep(x + dx, y + dy, x, y, r, h, &b).is_some_and(|t| t < 1.)) {
                return false;
            }
        } else if let Some(g) = wall {
            // Sweep backwards in the wall's frame so a touching pawn
            // doesn't prevent a wall moving away.
            let blocked = |tx, ty| capsule_sweep(tx, ty, x, y, r, h, &g).is_some_and(|t| t < 1.);
            if blocked(x - dx, y - dy) {
                return false;
            }
            // An earlier helper can already have moved, while its rider
            // will only follow in the physics pass. Reserve that path too.
            if own.is_some()
                && let Some(b) = fi.platforms.base
                && let Some(s) = w.runtime_solids.iter().flatten().find(|s| base(s) == b)
                && blocked(x + (s.state.m.dx - s.x0) - dx, y + (s.state.m.dy - s.y0) - dy)
            {
                return false;
            }
        }
    }
    true
}
