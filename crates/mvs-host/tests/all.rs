//! The crate's integration tests in one program: a program each would be linked each. A new file in `tests/` is
//! listed here, or has a `[[test]]` of its own in `Cargo.toml` when it needs a process to itself.

mod common;

mod draws_vectors;
mod host_tape;
mod lobby_defense;
mod lobby_fighters;
mod lobby_highlights;
mod lobby_name;
mod lobby_rematch;
mod lobby_rotation;
mod lobby_spectators;
mod lobby_start_maps;
mod lobby_teams;
mod lobby_weather;
mod lobby_wheel;
mod open_queue;
mod pairing_cities;
mod path_core;
mod pm_perk_preview;
mod ways;

#[path = "../../mvs-dev/shared/tests_listed.rs"]
mod tests_listed;
