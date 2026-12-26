//! The crate's integration tests in one program: a program each would be linked each. A new file in `tests/` is
//! listed here, or has a `[[test]]` of its own in `Cargo.toml` when it needs a process to itself.

mod camera_check;
mod emissive;
mod evil_morty;
mod heart_skin;
mod minion_rollback;
mod posing;
mod preview_toggles;
mod retarget;
mod reused_ids;
mod skin_intro;
mod swim_bones;
mod tape_check;

#[path = "../../mvs-dev/shared/tests_listed.rs"]
mod tests_listed;
