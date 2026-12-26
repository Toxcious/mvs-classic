//! Ground travel with queued impulses, gravity while falling, and speed limits.
use super::{NotifyRef, Props, Real, State, World, active, fighter, flag, max, min, num};
use crate::{
    consts::{DT, GRAVITY_SCALE},
    fighter::{FighterId, moves::net_impulse},
};

const MOVE: i32 = 7;

pub(super) fn clear_push(w: &mut World, f: FighterId) {
    let m = &mut w.fighter_mut(f).moves;
    for pending in [&mut m.net, &mut m.impulse] {
        if pending.as_ref().is_some_and(|p| p.kind == MOVE) {
            *pending = None;
        }
    }
}

#[derive(State, Debug, Copy)]
pub(super) struct Stride {
    origin: Real,
    elapsed: Real,
    speed: Real,
    stop: bool,
}

impl Stride {
    pub(super) fn new(w: &World, f: FighterId, p: &Props) -> Self {
        let b = &w.fighter(f).body;
        Self {
            origin: b.x,
            elapsed: 0.,
            speed: num(p, "Speed").expect("checked speed") * b.facing_dir,
            stop: flag(p, "Stop"),
        }
    }

    // Account for the launch still waiting to be applied. Braking and walls
    // can leave us behind the target. Catch up only in the original direction.
    fn advance(&mut self, x: Real, queued: Real, paused: bool) -> Option<Real> {
        if paused {
            self.origin = x - self.speed * self.elapsed;
            return None;
        }
        self.elapsed += DT;
        let target = self.origin + self.speed * self.elapsed;
        let needed = (target - (x + queued * DT)) / DT;
        let bound = 3. * self.speed;
        Some(min(max(needed, min(0., bound)), max(0., bound)))
    }

    pub(super) fn step(mut self, w: &mut World, f: FighterId) {
        if self.speed == 0. {
            return;
        }
        let fi = w.fighter(f);
        if fi.life.dead != 0. || fighter::in_hitstun(w, f) {
            self.speed = 0.;
        } else if !fi.body.on_floor && fi.hit.hitpause <= 0. {
            // End travel at the ledge. Air movement starts at most at walk speed.
            self.speed = 0.;
            let cap = fighter::max_walk(w, f);
            let vx = min(max(fi.body.vx, -cap), cap);
            clear_push(w, f);
            w.fighter_mut(f).body.vx = vx;
        } else {
            let queued = fi.moves.impulse.as_ref().filter(|p| p.kind == MOVE).map_or(0., |p| p.vx);
            if let Some(vx) = self.advance(fi.body.x, queued, fi.hit.hitpause > 0.) {
                net_impulse(w, f, vx, 0., true, false, crate::real(MOVE), false, 0.);
            }
        }
        if let Some(a) = active(w, f) {
            a.stride = Some(self);
        }
    }

    pub(super) fn finish(self, w: &mut World, f: FighterId) {
        if self.stop && w.fighter(f).body.on_floor && !fighter::in_hitstun(w, f) {
            clear_push(w, f);
            w.fighter_mut(f).body.vx = 0.;
        }
    }

    // Teleporting cancels further pushes, but the original end still owns Stop.
    pub(super) fn cancel(&mut self) {
        self.speed = 0.;
    }
}

#[derive(State, Debug, Copy)]
pub(super) struct Gravity {
    source: NotifyRef,
    scale: Real,
    falling: bool,
    still: bool,
    sink: Option<Real>,
}

impl Gravity {
    pub(super) fn new(source: NotifyRef, p: &Props) -> Self {
        Self {
            source,
            scale: num(p, "Scale").expect("checked gravity"),
            falling: flag(p, "Falling"),
            still: flag(p, "Still"),
            sink: num(p, "MaxFallSpeed"),
        }
    }

    pub(super) fn apply(self, w: &mut World, f: FighterId) {
        let fi = w.fighter(f);
        if fi.body.on_floor || fi.life.dead != 0. || fi.moves.gravity_mod_count > 0 {
            return;
        }
        let scale = if self.falling && fi.body.vy > 0. { 1. } else { self.scale };
        let stunned = fighter::in_hitstun(w, f);
        let fi = w.fighter_mut(f);
        fi.moves.net_gravity = Some(GRAVITY_SCALE * scale);
        if !stunned {
            if self.still {
                fi.body.vx = 0.;
                fi.body.vy = 0.;
            } else if let Some(sink) = self.sink {
                fi.body.vy = max(fi.body.vy, -sink);
            }
        }
    }
}

pub(super) fn release_gravity(w: &mut World, f: FighterId, n: NotifyRef) {
    let Some(a) = active(w, f) else { return };
    // Adjacent windows can deliver the previous end after the new begin.
    if a.gravity.take_if(|g| g.source == n).is_some() {
        let m = &mut w.fighter_mut(f).moves;
        if m.gravity_mod_count == 0 {
            m.net_gravity = Some(GRAVITY_SCALE);
        }
    }
}

#[derive(State, Debug, Copy)]
pub(super) struct Clamp {
    x: Option<Real>,
    y: Option<Real>,
}

impl Clamp {
    pub(super) fn new(p: &Props) -> Self {
        Self { x: num(p, "MaxX"), y: num(p, "MaxY") }
    }

    pub(super) fn apply(self, w: &mut World, f: FighterId) {
        if w.fighter(f).life.dead != 0. || fighter::in_hitstun(w, f) {
            return;
        }
        let b = &mut w.fighter_mut(f).body;
        if let Some(x) = self.x {
            b.vx = min(max(b.vx, -x), x);
        }
        if let Some(y) = self.y {
            b.vy = min(max(b.vy, -y), y);
        }
    }
}

#[cfg(test)]
#[test]
fn travel_accounts_for_pending_motion_and_restarts_from_the_hit_pause() {
    for speed in [960., -960.] {
        let mut v = Stride { speed, stop: true, elapsed: 0., origin: 0. };
        assert_eq!(v.advance(0., 0., false), Some(speed * DT / DT));
        let step = v.elapsed;
        assert_eq!(v.advance(0., speed, false), Some(speed * DT / DT));
        assert_eq!(v.advance(0., 0., true), None);
        assert_eq!(v.elapsed, 2. * step);
        let after = v.advance(0., 0., false).unwrap();
        assert!((after - speed).abs() < 0.01);
        assert_eq!(v.advance(-speed, 0., false), Some(3. * speed));
        assert_eq!(v.advance(speed, 0., false), Some(0.));
    }
}
