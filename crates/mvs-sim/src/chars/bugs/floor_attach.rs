//! An actor of Bugs Bunny's attached to the floor its ground trace met (KeepWorld): the safe's target
//! (BugsBunny_SafeDrop @4300, K2_AttachToComponent) and his tunnel (BugsBunnyTunnelParent @1968, K2_AttachToActor). The
//! port keeps the floor and where the two were at the attach, and puts the actor where its floor has gone in the
//! actor's own step.

use crate::Real;
use crate::State;
use crate::fighter::body::{PlatformRef, floor_anchor};
use crate::fighter::common::warn_text;
use crate::fighter::traces::TraceHit;
use crate::world::World;
use crate::world::stage::RuntimeBox;

/// An attachment to a floor: where the two were at the attach.
#[derive(State, Copy, PartialEq, Debug)]
pub struct FloorAttach {
    pub floor: PlatformRef,
    /// The floor's anchor (`floor_anchor`).
    pub floor_x: Real,
    pub floor_y: Real,
    /// The actor's place.
    pub x: Real,
    pub y: Real,
}

/// The attach of `who` at (`x`, `y`) to what its trace met. The stage block (no floor, no actor) never moves: nothing
/// to keep; nor a floor already gone.
// Deviation: an actor's body that is no floor of the port's is warned and not followed; of a floor only its place is
// followed, not its scale (the build's attachment takes both).
pub fn attach_to(w: &World, h: &TraceHit, x: Real, y: Real, who: &str) -> Option<FloorAttach> {
    let floor = match h.floor {
        // A run-time platform by its own number: the stage list's places move as its platforms leave.
        Some(PlatformRef::Stage(i)) => {
            let spec = w.runtime_solids.iter().flatten().find(|s| s.solid == RuntimeBox::Platform(i)).map(|s| s.spec);
            spec.map_or(PlatformRef::Stage(i), PlatformRef::Runtime)
        }
        Some(f) => f,
        None => {
            if let Some(a) = h.actor {
                let cls = crate::actors::world_actor::actor_cls(w, a).map_or("an actor", |c| w.names.str(c));
                let part = w.names.str(h.component);
                warn_text(w, &format!("{who}: it lands on {cls} ({part}), which it does not follow"));
            }
            return None;
        }
    };
    let (floor_x, floor_y) = floor_anchor(w, floor)?;
    Some(FloorAttach { floor, floor_x, floor_y, x, y })
}

/// Where the attached actor is now: as far from its floor as at the attach. A floor only turned off (a broken wall, a
/// pillar, ice) keeps it; `None` for one destroyed, which leaves the actor where it is (the caller drops the
/// attachment).
// Unverified: DestroyActor's detach of the actors attached to the floor's keeps their world place.
pub fn follow(w: &World, a: &FloorAttach) -> Option<(Real, Real)> {
    let (x, y) = floor_anchor(w, a.floor)?;
    Some((a.x + (x - a.floor_x), a.y + (y - a.floor_y)))
}
