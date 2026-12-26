//! Scripted world bodies with upright capsule movement. The collision
//! passes run before pickup, on the world clock. State belongs to the actor.

mod sweep;
#[cfg(test)]
mod tests;

use super::{
    decisions,
    entities::{body, body_mut},
    strike::Impacts,
};
use crate::{
    Real, World,
    actors::{ActorRef, projectile_move::limit_velocity, scripted::ScriptedBody},
    consts::{DT, GRAVITY_Z},
    fighter::{
        PlatformRef,
        body::{floor_anchor, plat},
    },
    math::{
        max, min,
        ue::{SMALL_NUMBER, safe_normal, size},
    },
    world::{spawned_platform::BlockKind, stage_query::ShapeRef},
};
use mvs_data::CharData;
use serde::{Deserialize, Serialize};
use sweep::{Hit, Space};

const MAX_SPEED: Real = 65535.;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct BodyMotion {
    pub(crate) radius: Real,
    pub(crate) half_height: Real,
    gravity_scale: Real,
    #[serde(default)]
    pub(crate) max_speed: Real,
    bounciness: Real,
    friction: Real,
    #[serde(default)]
    pass_rising: bool,
    after_bounce: Option<Rebound>,
    after_ticks: Option<Gravity>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Rebound {
    count: i32,
    bounciness: Real,
    friction: Real,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Gravity {
    ticks: i32,
    gravity_scale: Real,
}

impl BodyMotion {
    pub(crate) fn validate(&self, _d: &CharData) -> Result<(), String> {
        let response = |b: Real, f: Real| (0.0..=1.).contains(&b) && (0.0..=16.).contains(&f);
        if !(0.1..=2048.).contains(&self.radius) || !(self.radius..=2048.).contains(&self.half_height) {
            return Err("body_motion requires 0.1 <= radius <= half_height <= 2048".into());
        }
        if !(0.0..=32.).contains(&self.gravity_scale)
            || !(0.0..=MAX_SPEED).contains(&self.max_speed)
            || !response(self.bounciness, self.friction)
        {
            return Err(
                "body_motion requires gravity_scale 0..32, max_speed 0..65535, bounciness 0..1, friction 0..16".into(),
            );
        }
        if self
            .after_bounce
            .as_ref()
            .is_some_and(|r| !(1..=255).contains(&r.count) || !response(r.bounciness, r.friction))
        {
            return Err("body_motion.after_bounce requires count 1..255 and a valid response".into());
        }
        if self
            .after_ticks
            .as_ref()
            .is_some_and(|g| !(1..=36000).contains(&g.ticks) || !(0.0..=32.).contains(&g.gravity_scale))
        {
            return Err("body_motion.after_ticks requires ticks 1..36000 and gravity_scale 0..32".into());
        }
        Ok(())
    }

    #[cfg(any(test, feature = "package-parity"))]
    pub(crate) fn project(d: &CharData, class: &str) -> Self {
        use crate::registry::props::{flag, num, num_or, obj};
        let def = &d.fighter.actors.as_ref().unwrap()[class];
        let cap = obj(&def.components, "Capsule").unwrap();
        let pm = obj(&def.components, "ProjectileMovement").unwrap();
        // The reference graph changes friction on its limiting bounce
        // and gravity on the first frame after Delay(0.5).
        Self {
            radius: num(cap, "CapsuleRadius").unwrap(),
            half_height: num(cap, "CapsuleHalfHeight").unwrap(),
            gravity_scale: num_or(pm, "ProjectileGravityScale", 1.),
            max_speed: num_or(pm, "MaxSpeed", 0.),
            bounciness: num_or(pm, "Bounciness", 0.6),
            friction: num_or(pm, "Friction", 0.2),
            pass_rising: flag(&def.p, "AimDownProjectileMovement"),
            after_bounce: num(&def.p, "BounceMaxCount").map(|n| Rebound {
                count: crate::math::to_int32(n),
                bounciness: 0.2,
                friction: 5.,
            }),
            after_ticks: Some(Gravity {
                ticks: crate::math::to_int32(crate::fighter::common::latent_frames(0.5)),
                gravity_scale: 8.,
            }),
        }
    }

    fn response(&self, bounces: i32) -> (Real, Real) {
        self.after_bounce
            .as_ref()
            .filter(|r| bounces >= r.count)
            .map_or((self.bounciness, self.friction), |r| (r.bounciness, r.friction))
    }

    fn gravity(&self, age: i32) -> Real {
        GRAVITY_Z * self.after_ticks.as_ref().filter(|g| age > g.ticks).map_or(self.gravity_scale, |g| g.gravity_scale)
    }

    fn limit(&self, s: &ScriptedBody, x: Real, y: Real) -> (Real, Real) {
        let speed = s.motion.speed.unwrap_or(self.max_speed);
        limit_velocity(x, y, if speed == 0. { MAX_SPEED } else { speed })
    }

    /// ComputeBounceResult. Sliding reduces friction at shallow angles.
    fn rebound(&self, s: &mut ScriptedBody, h: Hit, impacts: &mut Impacts) {
        let (b, mut friction) = self.response(s.bounces);
        let vn = s.vx * h.nx + s.vy * h.ny;
        if vn <= 0. {
            let (tx, ty) = (s.vx - vn * h.nx, s.vy - vn * h.ny);
            if s.motion.sliding {
                let speed = size([0., tx, ty]);
                if speed > -vn {
                    friction *= -vn / speed;
                }
            }
            let keep = max(1. - friction, 0.);
            (s.vx, s.vy) = self.limit(s, tx * keep - b * vn * h.nx, ty * keep - b * vn * h.ny);
        }
        s.bounces = s.bounces.saturating_add(1);
        s.follow_bounced = true;
        super::strike::rebound(s, self.after_bounce.as_ref().map_or(0, |r| r.count), impacts);
    }

    /// HandleSliding spends the rest of the pass moving along the surface,
    /// applying only tangential acceleration and friction on a clear move.
    fn slide(&self, s: &mut ScriptedBody, space: &Space, h: Hit, dt: Real, g: Real, impacts: &mut Impacts) -> Real {
        let (vx, vy) = (s.vx, s.vy);
        if let Some(next) = space.safe_move(s, vx * dt, vy * dt) {
            self.rebound(s, next, impacts);
            return if next.depth.is_some() { 0. } else { dt * (1. - next.t) };
        }
        let (ax, ay) = self.limit(s, vx, vy - g * dt);
        let (fx, fy) = (ax - vx, ay - vy);
        let inward = fx * h.nx + fy * h.ny;
        if inward < 0. {
            let (x, y) = (vx + fx - inward * h.nx, vy + fy - inward * h.ny);
            let drag = min(-inward * self.response(s.bounces).1, size([0., x, y]));
            let [_, ux, uy] = safe_normal([0., x, y], SMALL_NUMBER);
            s.vx = x - ux * drag;
            s.vy = y - uy * drag;
        } else {
            (s.vx, s.vy) = (ax, ay);
        }
        0.
    }

    #[cfg(test)]
    fn advance(&self, s: &mut ScriptedBody, space: &Space) -> Option<Surface> {
        self.integrate(s, space, &mut Impacts::default())
    }

    /// ProjectileMovement's four iterations and the first bounce's extra
    /// pass. Use the hit time for acceleration before reflecting velocity.
    fn integrate(&self, s: &mut ScriptedBody, space: &Space, impacts: &mut Impacts) -> Option<Surface> {
        let g = self.gravity(s.entity.age);
        let mut dt = DT;
        for _ in 0..5 {
            if dt < 1e-6 {
                break;
            }
            let (vx, vy) = (s.vx, s.vy);
            let (ax, ay) = self.limit(s, vx, vy - g * dt);
            let dx = vx * dt + (ax - vx) * 0.5 * dt;
            let dy = vy * dt + (ay - vy) * 0.5 * dt;
            let Some(h) = space.safe_move(s, dx, dy) else {
                (s.vx, s.vy) = (ax, ay);
                s.motion.prev_hit = false;
                s.motion.sliding = false;
                break;
            };
            if h.t > 1e-4 {
                (s.vx, s.vy) = self.limit(s, vx, vy - g * (dt * h.t));
            }
            dt *= 1. - h.t;
            self.rebound(s, h, impacts);
            if h.depth.is_some() {
                break;
            }
            let repeat = s.motion.prev_hit && h.t <= 1e-4;
            let along = s.motion.prev_nx * h.nx + s.motion.prev_ny * h.ny;
            let [_, ux, uy] = safe_normal([0., s.vx, s.vy], SMALL_NUMBER);
            s.motion.sliding = (repeat && along >= 0.999845) || ux * h.nx + uy * h.ny <= 0.01;
            if s.motion.sliding {
                if repeat && along <= 0. {
                    (s.vx, s.vy) = (0., 0.);
                } else {
                    let vn = s.vx * h.nx + s.vy * h.ny;
                    s.vx -= vn * h.nx;
                    s.vy -= vn * h.ny;
                }
                if dt > 1e-4 {
                    dt = self.slide(s, space, h, dt, g, impacts);
                }
            }
            s.motion.prev_hit = h.t < 1.;
            s.motion.prev_nx = h.nx;
            s.motion.prev_ny = h.ny;
        }
        // Only a walkable surface under the final position can carry the
        // actor. A wall hit or an earlier contact before a ledge cannot.
        let support = if s.vy.abs() <= g * DT * 0.5 { space.floor(s) } else { None };
        s.grounded = support.is_some();
        support.map(Surface::of)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Surface {
    Box(mvs_collision::Ground),
    Poly(u32),
}

impl Surface {
    fn of(shape: ShapeRef) -> Self {
        match shape {
            ShapeRef::Box(b) => Self::Box(*b),
            ShapeRef::Poly(p) => Self::Poly(p.solid),
        }
    }

    fn platform(w: &World, p: PlatformRef) -> Self {
        match p {
            PlatformRef::Poly(i) => Self::Poly(i),
            _ => Self::Box(plat(w, p).ground()),
        }
    }
}

fn carried_by(w: &World, support: Surface) -> Option<PlatformRef> {
    let b = match support {
        Surface::Poly(i) => return Some(PlatformRef::Poly(i)),
        Surface::Box(b) if b == w.stage.ground => return None,
        Surface::Box(b) => b,
    };
    for (i, _) in w.stage.stage_platforms.iter().enumerate() {
        let p = PlatformRef::Stage(u32::try_from(i).ok()?);
        if plat(w, p).ground() == b {
            return Some(p);
        }
    }
    w.scratch
        .platforms
        .iter()
        .copied()
        .find(|&p| !matches!(p, PlatformRef::Poly(_)) && floor_anchor(w, p).is_some() && plat(w, p).ground() == b)
}

/// A new impulse opens a fresh flight. A speed override belongs to the
/// actor and lasts across launches.
pub(crate) fn launch(w: &mut World, a: ActorRef, vx: Real, vy: Real) -> bool {
    let ActorRef::Actor(id) = a else { return false };
    if !(-MAX_SPEED..=MAX_SPEED).contains(&vx)
        || !(-MAX_SPEED..=MAX_SPEED).contains(&vy)
        || w.actors.actors.get(id).is_none_or(|a| a.dead)
    {
        return false;
    }
    let Some(s) = body_mut(w, id).filter(|s| s.carrier.is_none() && !s.tethered) else { return false };
    (s.vx, s.vy) = (vx, vy);
    s.bounces = 0;
    s.follow_bounced = false;
    s.grounded = false;
    let speed = s.motion.speed;
    s.motion = crate::actors::scripted::MotionState { speed, ..Default::default() };
    true
}

pub(crate) fn set_max_speed(w: &mut World, a: ActorRef, speed: Real) -> bool {
    let ActorRef::Actor(id) = a else { return false };
    if !(0.0..=MAX_SPEED).contains(&speed) || w.actors.actors.get(id).is_none_or(|a| a.dead) {
        return false;
    }
    let Some(s) = body_mut(w, id) else { return false };
    s.motion.speed = Some(speed);
    true
}

pub(crate) fn tick(w: &mut World, a: ActorRef) {
    let ActorRef::Actor(id) = a else { return };
    let Some(actor) = w.actors.actors.get(id).filter(|a| !a.dead && a.mobility.is_none()) else { return };
    let scale = actor.size_scale.unwrap_or(1.);
    let Some(cfg) = decisions::body_motion(w, a) else { return };
    let Some(s) = body(w, id) else { return };
    if s.carrier.is_some() || s.tethered || s.entity.ended {
        if let Some(s) = body_mut(w, id) {
            s.grounded = false;
            s.motion.platform = None;
        }
        return;
    }
    let rising = cfg.pass_rising && s.vy >= 0. && !s.grounded;
    let base = s.motion.platform.and_then(|p| {
        let (x, y) = floor_anchor(w, p)?;
        Some((Surface::platform(w, p), x - s.motion.anchor[0], y - s.motion.anchor[1]))
    });
    let mut blockers = w.blocker_shapes(BlockKind::Pawn);
    if rising {
        let mut fixed = Vec::new();
        crate::fighter::traces::statics_among(w, &blockers.boxes, &mut fixed);
        blockers.boxes = fixed;
        blockers.polys.retain(|p| p.is_static);
    }
    let ground = w.stage.ground;
    let space = Space {
        ground: &ground,
        shapes: blockers.view(),
        radius: cfg.radius * scale,
        half_height: cfg.half_height * scale,
        ignore: None,
    };
    let Some(s) = body_mut(w, id) else { return };
    if let Some((surface, dx, dy)) = base {
        space.carry(s, surface, dx, dy);
    }
    let mut impacts = Impacts::default();
    let support = cfg.integrate(s, &space, &mut impacts);
    let anchor = support.and_then(|h| carried_by(w, h)).and_then(|p| floor_anchor(w, p).map(|(x, y)| (p, [x, y])));
    if let Some(s) = body_mut(w, id) {
        s.motion.platform = anchor.map(|v| v.0);
        s.motion.anchor = anchor.map_or([0.; 2], |v| v.1);
    }
    impacts.flush(w, id);
}
