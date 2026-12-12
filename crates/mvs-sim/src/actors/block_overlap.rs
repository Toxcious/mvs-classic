//! What a projectile-blocking volume of profile ProjectileDestructible meets besides the World's projectiles: the
//! components of the HitBox object type that overlap ProjectileDestructible (DefaultEngine.ini: the profile overlaps
//! HitBox alone) on the other SpawnedActorParent children. Two volumes use it: ProjectileBarrier's StopProjectiles (a
//! sphere, `actors/barrier.rs`) and WW_ShieldActor's BlockCollision (a box, `actors/shield_actor.rs`), which its
//! children Velma_ProjectileShieldActor and Steven_ShieldActor_U_SpecialPlatform keep.
//!
//! The shapes met: a thrown item's ThrowHitBox ([`item_touches`]), a world actor's HitBox-type components through its
//! kind's `hit_shapes` ([`actor_touches`]) and a Morty portal's Box ([`portal_touches`]), each in the play plane.

#![allow(clippy::neg_cmp_op_on_partial_ord)] // the negated tests keep a NaN

use crate::Real;
use crate::actors::projectile::truthy;
use crate::actors::world_actor::{actor_entry, actor_p, world_actor_place_of};
use crate::actors::{AcceleratorId, ActorId, ActorRef, ItemId};
use crate::combat::boxes::{WorldSphere, seg_box_dist2};
use crate::fighter::common::{actor_def, first_check, warn_text};
use crate::fighter::traces::{BodyInfo, OBJ_PROJECTILE_DESTRUCTIBLE, body_info, response_to};
use crate::math::max;
use crate::name;
use crate::registry::entries::ActorHooks;
use crate::registry::props::{num, obj};
use crate::world::World;

/// `OBJ.HitBox`: the object type index.
pub const OBJ_HIT_BOX: i32 = 7;

/// The blocking volume now, in the play plane.
#[derive(Clone, Copy, Debug)]
pub enum Region {
    /// A sphere as its circle (StopProjectiles).
    Ball { x: Real, y: Real, r: Real },
    /// A box by its centre and half extents (BlockCollision, extruded along the depth).
    Box { x: Real, y: Real, hx: Real, hy: Real },
}

impl Region {
    /// A circle of radius `r` at (`x`, `y`).
    pub fn circle_in(&self, x: Real, y: Real, r: Real) -> bool {
        match *self {
            Region::Ball { x: bx, y: by, r: br } => {
                let (dx, dy, rr) = (x - bx, y - by, br + r);
                dx * dx + dy * dy <= rr * rr
            }
            Region::Box { x: bx, y: by, hx, hy } => {
                let dx = max((x - bx).abs() - hx, 0.0);
                let dy = max((y - by).abs() - hy, 0.0);
                dx * dx + dy * dy <= r * r
            }
        }
    }

    /// One of an actor's HitBox-type shapes against the volume: a sphere (or a capsule) as the circle at its place (its
    /// depth not read); a box at the depth of its centre against the sphere, or by its bounds in the play plane
    /// against the box (as `shield_actor::shield_box_on` meets a projectile's one-call hit box).
    pub fn shapes_in(&self, shapes: &[WorldSphere]) -> bool {
        shapes.iter().any(|s| match (s.bx, *self) {
            (None, _) => self.circle_in(s.x, s.y, s.r),
            (Some(_), Region::Ball { x, y, r }) => {
                let z = s.z.unwrap_or(0.0);
                seg_box_dist2(s, x, y, z, x, y, z) <= r * r
            }
            (Some(v), Region::Box { x, y, hx, hy }) => {
                let (sx, sy) = box_bounds(&v);
                !((s.x - x).abs() > hx + sx || (s.y - y).abs() > hy + sy)
            }
        })
    }
}

/// A BoxComponent's half extents in the play plane (x, y): the sums of its three half-extent vectors' parts.
pub fn box_bounds(v: &[Real; 9]) -> (Real, Real) {
    (v[0].abs() + v[3].abs() + v[6].abs(), v[1].abs() + v[4].abs() + v[7].abs())
}

/// A thrown item's ThrowHitBox (object type HitBox) while it is on and out of a hand, at the item (the circle its hits
/// test).
pub fn item_touches(w: &World, it: ItemId, r: &Region) -> bool {
    let Some(i) = w.actors.items.get(it) else { return false };
    if i.dead || i.owner.is_none() || !i.box_on() || i.holder >= 0 {
        return false;
    }
    r.circle_in(i.x, i.y, crate::actors::item::item_hit_radius(w, it))
}

/// The portal's Box, of the HitBox object type and overlapping ProjectileDestructible, on from the spawn. Its depth
/// extent is the box's Y.
pub fn portal_shape(w: &World, ac: AcceleratorId) -> Option<WorldSphere> {
    let c = w.actors.accelerators.get(ac)?;
    let d = actor_def(w, ActorRef::Fighter(c.owner), c.cls);
    let b = d.and_then(|d| obj(&d.components, "Box"));
    let e = b.and_then(|b| obj(b, "BoxExtent"));
    let l = b.and_then(|b| obj(b, "RelativeLocation"));
    let g = |p: Option<&mvs_data::value::Props>, k: &str| p.and_then(|p| num(p, k)).unwrap_or(0.0);
    Some(WorldSphere {
        x: c.x + g(l, "X") * c.facing,
        y: c.y + g(l, "Z"),
        z: Some(0.0),
        r: 0.0,
        bx: Some([g(e, "X"), 0.0, 0.0, 0.0, g(e, "Z"), 0.0, 0.0, 0.0, g(e, "Y")]),
        ..WorldSphere::default()
    })
}

/// A Morty portal of the World by its Box.
pub fn portal_touches(w: &World, ac: AcceleratorId, r: &Region) -> bool {
    let Some(p) = w.actors.accelerators.get(ac) else { return false };
    if p.dead {
        return false;
    }
    portal_shape(w, ac).is_some_and(|s| r.shapes_in(&[s]))
}

/// `then` of a world actor's `hitShapes`: `None` for a class without the hook, `Some(None)` for a null.
fn with_shapes<R>(w: &World, o: ActorId, then: impl FnOnce(Option<Option<&[WorldSphere]>>) -> R) -> R {
    let Some(f) = actor_entry(w, ActorRef::Actor(o)).and_then(|e| match e.hooks {
        ActorHooks::World(h) => h.hit_shapes,
        _ => None,
    }) else {
        return then(None);
    };
    // The World's buffer, taken out for the call (a nested call finds it empty and uses its own).
    let mut v = std::mem::take(&mut *w.scratch.actor_shapes.borrow_mut());
    v.clear();
    let r = then(Some(if f(w, o, &mut v) { Some(&v) } else { None }));
    *w.scratch.actor_shapes.borrow_mut() = v;
    r
}

/// The blocking volume, for the warning of a class it cannot meet ([`unmet_check`]).
#[derive(Clone, Copy, Debug)]
pub struct Blocker {
    /// The once-per-class check's name.
    pub check: &'static str,
    /// The volume's actor class and component, as the warning names them.
    pub class: &'static str,
    pub comp: &'static str,
}

/// An actor of the World's actors (not `me`, the volume's own) by its HitBox-type components that overlap
/// ProjectileDestructible.
pub fn actor_touches(w: &World, me: ActorId, o: ActorId, r: &Region, who: &Blocker) -> bool {
    let Some(x) = w.actors.actors.get(o) else { return false };
    if x.dead || o == me {
        return false;
    }
    with_shapes(w, o, |s| match s {
        None => {
            unmet_check(w, o, who);
            false
        }
        Some(None) => false,
        Some(Some(v)) => r.shapes_in(v),
    })
}

/// A world actor class with no `hit_shapes` whose data has a component that would meet the volume (of the HitBox
/// object type, overlapping ProjectileDestructible) and DestroyOnBlocked: warned once, the volume passes it. A class
/// without DestroyOnBlocked or with BPI_EnvironmentalHazard is not warned: the barrier's rule, which the shield shares
/// though its own test reads 'Is Environmental Hazard' and calls Blocked without DestroyOnBlocked too (no class with
/// no `hit_shapes` differs today). Run once per class and volume.
fn unmet_check(w: &World, o: ActorId, who: &Blocker) {
    let r = ActorRef::Actor(o);
    let Some(x) = w.actors.actors.get(o) else { return };
    if !first_check(w, who.check, x.cls) {
        return;
    }
    if !truthy(actor_p(w, r).get("DestroyOnBlocked")) || actor_entry(w, r).is_some_and(|e| e.hazard.is_some()) {
        return; // (BPI_EnvironmentalHazard: the barrier's predicate refuses it)
    }
    let Some(d) = actor_def(w, ActorRef::Fighter(x.owner), x.cls) else { return };
    for (n, c) in &d.components {
        let comp = c.as_obj();
        let hit = body_info(comp, None).is_some_and(|i: BodyInfo| i.kind == OBJ_HIT_BOX)
            && response_to(comp, crate::real(OBJ_PROJECTILE_DESTRUCTIBLE)) != name!("ECR_Ignore");
        if hit {
            let (cls, class, vol) = (w.names.str(x.cls), who.class, who.comp);
            warn_text(w, &format!("{class}: {cls}'s {n} would meet {vol}; its kind gives no hitShapes, so it passes"));
            return;
        }
    }
}

/// An actor of the World's actors with no place of its own: its first hit shape's centre.
pub fn actor_at(w: &World, o: ActorId) -> (Real, Real) {
    // (`typeof o.x === 'number'`: a class with a place of its own)
    if let Some((px, py, _)) = world_actor_place_of(w, o) {
        return (px, py);
    }
    with_shapes(w, o, |s| match s {
        Some(Some(v)) if !v.is_empty() => (v[0].x, v[0].y),
        _ => (0.0, 0.0),
    })
}
