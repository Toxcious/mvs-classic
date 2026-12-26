//! Actor commands for directional aiming and projectile flight. The event rule
//! chooses when to run a command (including before movement). Only homing is
//! evaluated per movement substep. Positions and directions use simulation axes.

use super::{entities, equipment};
use crate::{
    Real, World,
    actors::{
        ActorRef, Projectile,
        projectile::{self, ProjectileExt},
        world_actor::actor_place,
    },
    consts::DELTA_SECONDS,
    fighter::{
        FighterId, actor_y, anim, facing, mesh_wx, mesh_wy,
        moves::V2,
        traces::{TRACE_WALL_JUMP, sphere_trace_single},
    },
    math::ue::{deg_atan2, size},
};
use mvs_data::CharData;
use serde::{Deserialize, Serialize};

#[cfg(feature = "package-parity")]
mod reference;
mod trajectory;
#[cfg(feature = "package-parity")]
pub(crate) use reference::commands as reference;
#[cfg(test)]
mod tests;

type Pair = [Real; 2];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Steering {
    /// Resolve a target once, retaining its arena generation. Optionally
    /// initialize the world-space point used before the first aim sample.
    Capture { slot: u8, point: Option<Pair> },
    /// A single delay counts the spawn frame. At expiry, remove this body
    /// unless its creator is still in one of the specified montages.
    Retire {
        at_age: u16,
        unless: Vec<String>,
        #[serde(default)]
        include_blend_out: bool,
    },
    /// Start is a facing-relative vector. Limits are degrees from start. The
    /// optional trace holds the ray's two distances and the alpha's two distances.
    Aim {
        start: Pair,
        limits: Pair,
        speed: Real,
        trace: Option<[Real; 4]>,
        #[serde(default)]
        reset: bool,
    },
    /// Use the stick only with a turn rate. Aim holds two angles and the speed
    /// at which the owner's animation receives full weight.
    Drive { turn: Option<Real>, acceleration: Real, aim: Option<[Real; 3]> },
    /// Time, value, arrive tangent and leave tangent. Reset immediately samples
    /// time zero and captures facing for the whole flight.
    Arc {
        keys: Vec<[Real; 4]>,
        #[serde(default)]
        reset: bool,
    },
    /// Return toward the target at an estimated horizontal speed. Flight sets the
    /// actual gravity scale and bounciness separately from the estimate.
    Return {
        lift: Real,
        gravity: Real,
        lead: Real,
        minimum: Real,
        flight: Option<Pair>,
        #[serde(default)]
        disable_hitbox: bool,
    },
    /// Return toward the target at fixed horizontal and vertical speeds.
    Bounce {
        speed: Pair,
        flight: Option<Pair>,
        #[serde(default)]
        disable_hitbox: bool,
    },
    /// Offset from the live target's root. Zero magnitude clears homing.
    Home { offset: Pair, magnitude: Real },
    /// Sample direction from this actor (or the owner's socket) to a live
    /// target. Ahead is a fallback distance along facing if the target is
    /// missing. Aim holds the base angle and limits relative to that angle.
    Target { offset: Pair, ahead: Option<Real>, speed: Option<Real>, socket: Option<String>, aim: Option<[Real; 3]> },
    /// Apply the direction recorded by Aim or Target, optionally on another
    /// actor of this fighter. With a socket, aim from its current position
    /// toward the point saved by Target. Only this actor's velocity changes.
    Launch {
        speed: Real,
        socket: Option<String>,
        #[serde(default)]
        from_target: bool,
    },
}

// The entity words are restored with the actor. Floats are raw f32 bits.
// Aim, Arc and Target share the captured launch state. A clock of -1 marks
// a point sampled by Target, distinct from an arrow or an arc in progress.
const DX: usize = 16;
const DY: usize = 17;
const AXIS: usize = 18;
const CONTROL: usize = 19;
const START_X: usize = 20;
const START_Y: usize = 21;
const CLOCK: usize = 22;
const ALPHA: usize = 23;

fn bits(x: Real) -> i32 {
    x.to_bits().cast_signed()
}

fn read(value: i32) -> Real {
    Real::from_bits(value.cast_unsigned())
}

const MAX: Real = 65_535.;

fn direction([x, y]: Pair) -> bool {
    (1e-4..=4.).contains(&(x * x + y * y))
}

fn valid_angles([lo, hi]: Pair) -> bool {
    lo.abs() <= 180. && hi.abs() <= 180. && (lo == hi || (lo - hi).abs() >= 0.001)
}

fn valid_flight(flight: Option<Pair>) -> bool {
    flight.is_none_or(|[gravity, bounce]| (0. ..=100.).contains(&gravity) && (0. ..=1.).contains(&bounce))
}

impl Steering {
    /// A fallback can operate without a contact. Launching from another
    /// actor's stored aim requires a source with its own entity state.
    pub(super) fn supports_target(&self, target: bool, actor: bool) -> bool {
        match self {
            Self::Launch { from_target: true, .. } => actor,
            Self::Return { .. } | Self::Bounce { .. } => target,
            Self::Home { magnitude, .. } => target || *magnitude == 0.,
            Self::Target { ahead, .. } => target || ahead.is_some(),
            Self::Capture { point, .. } => target || point.is_some(),
            _ => true,
        }
    }

    pub(super) fn supports_body(&self, has_motion: bool) -> bool {
        match self {
            Self::Aim { .. } | Self::Target { speed: None, .. } | Self::Capture { .. } | Self::Retire { .. } => true,
            Self::Launch { .. } | Self::Target { speed: Some(_), .. } => has_motion,
            Self::Drive { .. } | Self::Arc { .. } | Self::Return { .. } | Self::Bounce { .. } | Self::Home { .. } => {
                false
            }
        }
    }

    pub(super) fn supports_shot(&self) -> bool {
        !matches!(self, Self::Retire { .. })
    }

    pub(super) fn must_be_last(&self) -> bool {
        matches!(self, Self::Retire { .. })
    }

    pub(crate) fn check(&self, d: &CharData) -> Result<(), String> {
        if let Self::Retire { unless, .. } = self {
            let mut seen = std::collections::BTreeSet::new();
            if !(1..=16).contains(&unless.len())
                || unless.iter().any(|key| !seen.insert(key) || !d.fighter.montages.contains_key(key))
            {
                return Err("steering.retire.unless requires 1..16 distinct local fighter montages".into());
            }
        }
        if let Self::Target { socket: Some(key), .. } | Self::Launch { socket: Some(key), .. } = self
            && !socket_valid(d, key)
        {
            return Err(format!("steering.socket requires a sampled lower-case socket: {key}"));
        }
        self.check_numbers()
    }

    fn check_numbers(&self) -> Result<(), String> {
        let speed = |v: Real| (0. ..=MAX).contains(&v);
        let offset = |xy: Pair| xy.iter().all(|v| v.abs() <= MAX);
        let bad = match *self {
            Self::Capture { slot, point } => {
                if slot < 4 && point.is_none_or(offset) {
                    return Ok(());
                }
                "capture.slot or point"
            }
            Self::Retire { at_age, .. } => {
                if at_age > 0 {
                    return Ok(());
                }
                "retire.at_age"
            }
            Self::Aim { start, limits, speed: rate, trace, .. } => {
                if !direction(start) || !valid_angles(limits) || !speed(rate) {
                    "aim.start, limits or speed"
                } else if trace.is_some_and(|[a, b, low, high]| {
                    ![a, b, low, high].into_iter().all(speed) || b <= a || high - low < 0.001
                }) {
                    "aim.trace"
                } else {
                    return Ok(());
                }
            }
            Self::Drive { turn, acceleration, aim } => {
                if turn.is_none_or(speed)
                    && acceleration.abs() <= MAX
                    && aim.is_none_or(|[lo, hi, full]| valid_angles([lo, hi]) && (0.001..=MAX).contains(&full))
                {
                    return Ok(());
                }
                "drive.turn, acceleration or aim"
            }
            Self::Arc { ref keys, .. } => {
                if (2..=64).contains(&keys.len())
                    && keys[0][0] == 0.
                    && keys.windows(2).all(|p| p[1][0] - p[0][0] >= 1e-6)
                    && keys.iter().all(|&[t, v, a, b]| {
                        (0. ..=600.).contains(&t) && v.abs() <= 16. && a.abs() <= MAX && b.abs() <= MAX
                    })
                {
                    return Ok(());
                }
                "arc.keys"
            }
            Self::Return { lift, gravity, lead, minimum, flight, .. } => {
                if speed(lift)
                    && (gravity == 0. || (0.001..=100.).contains(&gravity))
                    && speed(lead)
                    && speed(minimum)
                    && valid_flight(flight)
                {
                    return Ok(());
                }
                "return velocity or flight"
            }
            Self::Bounce { speed: [x, y], flight, .. } => {
                if speed(x) && y.abs() <= MAX && valid_flight(flight) {
                    return Ok(());
                }
                "bounce.speed or flight"
            }
            Self::Home { offset: by, magnitude } => {
                if offset(by) && (0. ..=1_000_000.).contains(&magnitude) {
                    return Ok(());
                }
                "home.offset or magnitude"
            }
            Self::Target { offset: by, speed: rate, ahead, aim, .. } => {
                if offset(by)
                    && ahead.is_none_or(|v| (0.001..=MAX).contains(&v))
                    && rate.is_none_or(speed)
                    && aim.is_none_or(|[base, lo, hi]| base.abs() <= 180. && valid_angles([lo, hi]))
                {
                    return Ok(());
                }
                "target.offset, ahead, speed or aim"
            }
            Self::Launch { speed: rate, .. } => {
                if speed(rate) {
                    return Ok(());
                }
                "launch.speed"
            }
        };
        Err(format!("invalid steering.{bad}"))
    }

    pub(crate) fn apply(&self, w: &mut World, f: FighterId, a: ActorRef, target: Option<ActorRef>) {
        if !w.fighters.contains(f)
            || !entities::live(w, a)
            || entities::state(w, a).is_none_or(|e| e.creator != f || e.ended)
        {
            return;
        }
        let left = facing(w, f) < 0.;
        let inp = &w.fighter(f).controls.inp;
        let stick = [inp.x, inp.y];
        match *self {
            Self::Capture { slot, point } => {
                let live = target.filter(|&t| t != a && entities::live(w, t));
                let Some(e) = entities::state_mut(w, a) else { return };
                let Some(saved) = e.refs.get_mut(usize::from(slot)) else { return };
                *saved = live;
                if let Some(point) = point {
                    store_point(&mut e.words, Some(point));
                }
            }
            Self::Retire { at_age, ref unless, include_blend_out } => {
                if !matches!(a, ActorRef::Actor(_)) || entities::state(w, a).is_none_or(|e| e.age != i32::from(at_age))
                {
                    return;
                }
                let current = if include_blend_out {
                    crate::fighter::active_montage_name(w, f)
                } else {
                    anim::grouped::active_instance(w, f).map(|s| anim::montages::slot_name(w, f, s))
                };
                if current.is_none_or(|name| !unless.iter().any(|key| key == w.names.str(name))) {
                    crate::world::spawning::k2_destroy_actor(w, a);
                }
            }
            Self::Aim { start: [x, y], limits, speed, trace, reset } => {
                let Some(e) = entities::state(w, a) else { return };
                let initial = [read(e.words[START_X]), read(e.words[START_Y])];
                let prior = [read(e.words[DX]), read(e.words[DY])];
                let start = if reset || !direction(initial) { [if left { -x } else { x }, y] } else { initial };
                let prior = if direction(prior) && direction(initial) { prior } else { start };
                let dir = if reset { start } else { trajectory::turn(start, prior, left, stick, limits, speed) };
                let el = deg_atan2(start[1], if left { -start[0] } else { start[0] });
                let axis = trajectory::axis(dir, left, el, limits);
                let alpha = if reset { 0. } else { trace.map_or(0., |ray| trace_alpha(w, a, dir, ray)) };
                if let Some(e) = entities::state_mut(w, a) {
                    e.words[START_X] = bits(start[0]);
                    e.words[START_Y] = bits(start[1]);
                    e.words[CLOCK] = 0;
                    e.words[ALPHA] = bits(alpha);
                    record(&mut e.words, dir, axis, false);
                }
                if !reset {
                    equipment::set_aim(w, f, axis);
                }
            }
            Self::Target { offset, ahead, speed, ref socket, aim } => {
                let from = match socket {
                    Some(key) => socket_position(w, f, key),
                    None => position(w, a),
                };
                let Some(from) = from else { return };
                let to = target.and_then(|t| position(w, t));
                let point = match to {
                    Some([x, y]) => Some([x + offset[0], y + offset[1]]),
                    None => ahead.map(|distance| [from[0] + distance * facing(w, f), from[1]]),
                };
                let dir = point.map_or([0.; 2], |p| trajectory::toward(from, p, [0.; 2]));
                let mut behind = false;
                let mut axis = 0.;
                if let Some([base, lo, hi]) = aim {
                    if let Some([x, _]) = to {
                        let other_left = x < w.fighter(f).body.x;
                        behind = left != other_left;
                        axis = trajectory::axis(dir, other_left, if left { base } else { -base }, [lo, hi]);
                    }
                    equipment::set_aim(w, f, axis);
                    equipment::set_mirror(w, f, behind);
                }
                if let Some(e) = entities::state_mut(w, a) {
                    store_point(&mut e.words, point);
                    record(&mut e.words, dir, axis, behind);
                }
                if point.is_some()
                    && let Some(speed) = speed
                {
                    launch(w, a, dir, speed);
                }
            }
            Self::Launch { speed, from_target, ref socket } => {
                let source = if from_target { target } else { Some(a) };
                let Some(e) = source.filter(|s| entities::live(w, *s)).and_then(|s| entities::state(w, s)) else {
                    return;
                };
                if e.creator != f || e.ended {
                    return;
                }
                let dir = if let Some(key) = socket {
                    let Some(dir) = aim_from_socket(w, f, e, key) else { return };
                    dir
                } else {
                    [read(e.words[DX]), read(e.words[DY])]
                };
                if direction(dir) || socket.is_some() {
                    launch(w, a, dir, speed);
                }
            }
            Self::Drive { turn, acceleration, aim } => {
                let from = [w.fighter(f).body.x, actor_y(w, f)];
                let Some(p) = shot(w, a) else { return };
                let (v, control) = trajectory::drive([p.vx, p.vy], stick, turn, acceleration);
                if !velocity(v) {
                    return;
                }
                [p.vx, p.vy] = v;
                let dir = trajectory::toward(from, [p.x, p.y], [0., 0.]);
                let axis = aim.map_or(0., |range| trajectory::weighted_axis(dir, v, range));
                if let Some(e) = entities::state_mut(w, a) {
                    record(&mut e.words, dir, axis, control);
                }
                if aim.is_some() {
                    equipment::set_aim(w, f, axis);
                    equipment::set_control(w, f, control);
                }
            }
            Self::Arc { ref keys, reset } => {
                let Some(p) = shot(w, a) else { return };
                let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
                let words = &mut s.entity.words;
                let Some(last) = keys.last() else { return };
                let now = read(words[CLOCK]);
                let t = if reset {
                    words[START_X] = bits(if left { -1. } else { 1. });
                    words[START_Y] = 0;
                    0.
                } else if (0. ..=last[0]).contains(&now) {
                    now + DELTA_SECONDS
                } else {
                    return;
                };
                // On crossing the end sample the last key once, then stop.
                words[CLOCK] = bits(t);
                let v = trajectory::arc([p.vx, p.vy], read(words[START_X]) < 0., trajectory::sample(keys, t));
                if velocity(v) {
                    [p.vx, p.vy] = v;
                }
            }
            Self::Home { offset, magnitude } => {
                let live = target.filter(|&t| magnitude > 0. && t != a && position(w, t).is_some());
                let Some(p) = shot(w, a) else { return };
                let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
                s.home_target = live;
                // Homing can be on without a target. Acceleration still
                // requires a live target at each movement substep.
                s.home_on = magnitude > 0.;
                s.home_offset = offset;
                s.home_mag = magnitude;
            }
            Self::Return { .. } | Self::Bounce { .. } => {
                let Some(to) = target.and_then(|t| position(w, t)) else { return };
                let Some(p) = shot(w, a) else { return };
                self.return_to(p, to);
            }
        }
    }

    pub(super) fn return_to(&self, p: &mut Projectile, to: Pair) {
        match *self {
            Self::Return { lift, gravity, lead, minimum, flight, disable_hitbox } => {
                let v = trajectory::returning([p.x, p.y], to, lift, gravity, lead, minimum);
                redirect(p, v, flight, disable_hitbox);
            }
            Self::Bounce { speed: [x, y], flight, disable_hitbox } => {
                redirect(p, [if p.x <= to[0] { x } else { -x }, y], flight, disable_hitbox);
            }
            _ => {}
        }
    }
}

fn store_point(words: &mut [i32; 32], point: Option<Pair>) {
    let [x, y] = point.unwrap_or_default();
    words[START_X] = bits(x);
    words[START_Y] = bits(y);
    words[CLOCK] = if point.is_some() { bits(-1.) } else { 0 };
}

fn record(words: &mut [i32; 32], [x, y]: Pair, axis: Real, control: bool) {
    words[DX] = bits(x);
    words[DY] = bits(y);
    words[AXIS] = bits(axis);
    words[CONTROL] = i32::from(control);
}

fn velocity([x, y]: Pair) -> bool {
    x.abs() <= 1_000_000. && y.abs() <= 1_000_000.
}

fn shot(w: &mut World, a: ActorRef) -> Option<&mut Projectile> {
    let ActorRef::Projectile(id) = a else { return None };
    let p = w.actors.projectiles.get_mut(id)?;
    (!p.dead && matches!(p.ext, ProjectileExt::ScriptedShot(_))).then_some(p)
}

fn redirect(p: &mut Projectile, v: Pair, flight: Option<Pair>, disable_hitbox: bool) {
    if !velocity(v) {
        return;
    }
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    s.home_on = false;
    s.home_target = None;
    [p.vx, p.vy] = v;
    if let Some([gravity, bounce]) = flight {
        projectile::set_gravity_scale(p, gravity);
        projectile::set_bounciness(p, bounce);
    }
    if disable_hitbox {
        projectile::set_hitbox(p, false);
    }
}

fn launch(w: &mut World, a: ActorRef, [x, y]: Pair, speed: Real) {
    let v = [x * speed, y * speed];
    if !velocity(v) {
        return;
    }
    if matches!(a, ActorRef::Actor(_)) {
        // A stored aim vector can be longer than one. Keep ordinary unit
        // directions bit-exact and scale oversized inputs into launch bounds.
        let v = if v[0].abs() > MAX || v[1].abs() > MAX {
            trajectory::toward([0.; 2], [x, y], [0.; 2]).map(|n| n * speed)
        } else {
            v
        };
        super::body_motion::launch(w, a, v[0], v[1]);
    } else if let Some(p) = shot(w, a) {
        [p.vx, p.vy] = v;
    }
}

fn position(w: &World, a: ActorRef) -> Option<Pair> {
    if let ActorRef::Fighter(f) = a {
        let fi = w.fighters.get(f)?;
        if fi.life.dead > 0. {
            return None;
        }
        return Some([fi.body.x, actor_y(w, f)]);
    }
    let (x, y, dead) = actor_place(w, a)?;
    (!dead).then_some([x, y])
}

pub(super) fn socket_valid(d: &CharData, key: &str) -> bool {
    key.starts_with("socket:")
        && key.len() > 7
        && d.boxes.shapes.iter().any(|s| s.kind == mvs_data::boxes::BoxKind::Socket && s.name.to_lowercase() == key)
}

/// Re-sample the origin at release. The target point remains the one from
/// the last aim update, even if the actor it followed has since moved.
pub(super) fn aim_from_socket(w: &World, f: FighterId, e: &entities::Entity, key: &str) -> Option<Pair> {
    let point = [read(e.words[START_X]), read(e.words[START_Y])];
    if e.creator != f || e.words[CLOCK] != bits(-1.) || !point.iter().all(|v| v.abs() <= 1_000_000.) {
        return None;
    }
    Some(trajectory::toward(socket_position(w, f, key)?, point, [0.; 2]))
}

fn socket_position(w: &World, f: FighterId, key: &str) -> Option<Pair> {
    socket_with_offset(w, f, key, [0.; 2])
}

/// Keep offset addition on the same side of the facing multiplication as
/// the projectile constructor when aiming from its future spawn location.
pub(super) fn socket_with_offset(w: &World, f: FighterId, key: &str, [dx, dy]: Pair) -> Option<Pair> {
    let b = w.fixed.samplers.get(&w.fighter(f).ch)?;
    let i = *b.by_lower.get(key)?;
    let offset = usize::try_from(*b.offsets.get(i as usize)?).ok()?;
    let sampled = anim::sampled_boxes(w, f)?;
    let xy = sampled
        .get(offset..offset + 2)
        .map(|p| [mesh_wx(w, f) + (p[0] + dx) * facing(w, f), mesh_wy(w, f) + p[1] + dy]);
    anim::put_pose(w, sampled);
    xy
}

fn trace_alpha(w: &mut World, a: ActorRef, [dx, dy]: Pair, [near, far, lo, hi]: [Real; 4]) -> Real {
    let Some([x, y]) = position(w, a) else { return 0. };
    let hit = sphere_trace_single(
        w,
        x + dx * near,
        y + dy * near,
        x + dx * far,
        y + dy * far,
        0.,
        TRACE_WALL_JUMP,
        &[],
        Some(a),
    );
    match hit {
        Some(h) if h.blocking => 1. - trajectory::fraction(size([0., x - h.ix, y - h.iy]), lo, hi),
        _ => 0.,
    }
}

pub(crate) fn home_accel(w: &World, p: &Projectile, target: ActorRef, offset: Pair, magnitude: Real) -> Option<V2> {
    let [x, y] = trajectory::toward([p.x, p.y], position(w, target)?, offset);
    Some(V2 { x: x * magnitude, y: y * magnitude })
}
