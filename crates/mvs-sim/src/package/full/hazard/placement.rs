//! Ground attachment, destruction and carry of a stationary hazard.
use super::{decisions, entities, prepare, snap, state, state_mut};
use crate::{
    Real, World,
    actors::{ActorId, ActorRef},
    fighter::{
        body::plat,
        common::{actor_class_def, owner_team, warn_text},
        match_side::SpawnRequest,
        moves::V2,
        traces::{TRACE_PROJECTILE_GROUND, box_trace_single},
    },
    registry::{
        Registry, RegistryError,
        entries::{ActorEntry, CarryHooks},
    },
    world::{
        spawn_spot::spawn_spot,
        spawning::{SpawnSpotA, SpawnSpotR},
        wall_bp::{WallActor, bind_ground_destroyed, wall_delegate_fns},
    },
};
use serde::{Deserialize, Serialize};

const DETACH: &str = "@body.HazardGroundDestroyed";

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ground {
    start_depth: Real,
    end_depth: Real,
    half_width: Real,
    half_depth: Real,
    carry: bool,
}

impl Ground {
    pub(super) fn validate(&self) -> Result<(), String> {
        if !(0.0..=65535.).contains(&self.start_depth)
            || self.end_depth <= self.start_depth
            || ![self.end_depth, self.half_width, self.half_depth].into_iter().all(|n| (0.01..=65535.).contains(&n))
        {
            return Err("hazard.ground needs a downward probe and positive extents up to 65535".into());
        }
        Ok(())
    }

    #[cfg(feature = "package-parity")]
    pub(super) fn project() -> Self {
        Self { start_depth: 50., end_depth: 150., half_width: 100., half_depth: 100., carry: true }
    }
}

// FindTeleportSpot uses only the root capsule. Package bodies cannot attach
// through their spawner, so the skip-on-attach flag is always absent.
pub(crate) fn place(w: &mut World, r: &SpawnRequest, s: &mut entities::ScriptedBody) {
    let Some(def) = actor_class_def(w, s.entity.creator, r.cls) else { return };
    let Some(cap) = def.components.get("Capsule") else { return };
    let root = SpawnSpotA { components: [("Capsule".into(), cap.clone())].into() };
    let req = SpawnSpotR { cls: r.cls, p: Default::default() };
    let at = spawn_spot(w, &req, &root, s.x, s.y);
    (s.x, s.y) = (at.x, at.y);
}

pub(crate) fn spawned(w: &mut World, id: ActorId) {
    if !prepare(w, id) {
        return;
    }
    let a = ActorRef::Actor(id);
    let Some(g) = decisions::hazard(w, a).and_then(|r| r.ground) else { return };
    let Some(b) = entities::body(w, id) else { return };
    let (x, y) = (b.x, b.y);
    let Some(hit) = box_trace_single(
        w,
        x,
        y - g.start_depth,
        x,
        y - g.end_depth,
        g.half_width,
        0.,
        g.half_depth,
        TRACE_PROJECTILE_GROUND,
        &[],
        Some(a),
    ) else {
        return;
    };
    let Some(h) = state_mut(w, id) else { return };
    h.attached = true;
    h.floor = hit.floor;
    if hit.floor.is_none() && hit.actor.is_some() {
        warn_text(w, "placed hazard hit a component without a floor and cannot ride it");
    }
    bind_ground_destroyed(w, Some(&hit), a, DETACH);
}

// The spawner already follows its base during the spawn frame.
pub(super) fn ride(w: &mut World, id: ActorId) {
    let Some(floor) = state(w, id).and_then(|h| h.floor) else { return };
    let base = plat(w, floor);
    if let Some(b) = entities::body_mut(w, id)
        && !base.dead
        && b.entity.age > 1
    {
        b.x += base.dx;
        b.y += base.dy;
    }
}

fn ground_destroyed(w: &mut World, a: ActorRef, _wall: WallActor) {
    if let ActorRef::Actor(id) = a
        && entities::live(w, a)
        && let Some(h) = state_mut(w, id)
    {
        h.attached = false;
        snap(w, id, None);
    }
}

pub(crate) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    wall_delegate_fns(r, &[(DETACH, ground_destroyed)])
}

fn carry_place(w: &mut World, a: ActorRef, x: Real, y: Real) {
    let ActorRef::Actor(id) = a else { return };
    let Some(b) = entities::body_mut(w, id) else { return };
    if b.hazard.as_ref().is_some_and(|h| !h.attached || h.no_collision) {
        (b.x, b.y) = (x, y);
    }
}

fn carry_collision(w: &mut World, a: ActorRef, _buff: u32, on: bool) {
    let ActorRef::Actor(id) = a else { return };
    let Some(h) = state_mut(w, id) else { return };
    h.no_collision = !on;
    if !on {
        h.inside.clear();
        h.invulnerable.clear();
        h.over.clear();
    }
}

const CARRY: CarryHooks = CarryHooks {
    moving: |_, _| false,
    team: owner_team,
    at: |w, a| match a {
        ActorRef::Actor(id) => entities::body(w, id).map_or(V2 { x: 0., y: 0. }, |b| V2 { x: b.x, y: b.y }),
        _ => V2 { x: 0., y: 0. },
    },
    place: carry_place,
    velocity: |_, _| V2 { x: 0., y: 0. },
    set_velocity: |_, _, _, _| {},
    collision: carry_collision,
    // MaxLifetime is a timer. The hazard's own latent delays keep running.
    pause_life: |w, a, _, on| {
        if let ActorRef::Actor(id) = a
            && let Some(h) = state_mut(w, id)
        {
            h.lifetime_paused = on;
        }
    },
    tick: None,
};

// The registry stores one immutable entry for every scripted body. Its
// carry variant has the same class and hooks and contains no package data.
pub(crate) fn carry_entry(w: &World, id: ActorId, entry: &'static ActorEntry) -> &'static ActorEntry {
    static CARRIED: std::sync::OnceLock<ActorEntry> = std::sync::OnceLock::new();
    let a = ActorRef::Actor(id);
    if entities::live(w, a)
        && state(w, id).is_some()
        && decisions::hazard(w, a).and_then(|r| r.ground).is_some_and(|g| g.carry)
    {
        CARRIED.get_or_init(|| ActorEntry { carry: Some(CARRY), ..*entry })
    } else {
        entry
    }
}
