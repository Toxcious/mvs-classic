//! Rage healing pickup defaults. The rolling capsule and team test are shared actor behavior.
use crate::actors::{WorldActorClass, healing_pickup};
use crate::registry::ActorEntry;
use crate::{World, fighter::FighterId, name};

pub use healing_pickup::SnackBox;

pub const SNACK_BOX: &str = "ScoobySnackBox_C";

pub fn entry() -> ActorEntry {
    healing_pickup::entry(WorldActorClass::ScoobySnackBox)
}

pub fn request_snack_box(w: &mut World, f: FighterId) {
    healing_pickup::request(w, f, name!("ScoobySnackBox_C"));
}
