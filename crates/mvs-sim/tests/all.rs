//! The crate's integration tests in one program: a program each would be linked each. A new file in `tests/` is
//! listed here, or has a `[[test]]` of its own in `Cargo.toml` when it needs a process to itself.

#[cfg(feature = "custom-fighters")]
#[allow(dead_code)]
mod spark;

mod blend_spaces_tape;
mod box_pose_tape;
mod no_globals;
mod package_actors;
mod package_air;
mod package_charge;
mod package_companion_split;
mod package_companion_tennis;
mod package_effects;
mod package_full_script;
mod package_movement;
mod package_moves;
mod package_pose;
mod package_precision;
mod package_recovery;
mod package_rollback;
mod package_roster;
mod package_script;
mod package_sections;
mod package_state;
mod package_stress;
mod package_variant;
mod perks;
mod registry;
mod slot_blend_tape;
mod state;

#[path = "../../mvs-dev/shared/tests_listed.rs"]
mod tests_listed;
