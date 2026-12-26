//! The crate's integration tests in one program: a program each would be linked each. A new file in `tests/` is
//! listed here, or has a `[[test]]` of its own in `Cargo.toml` when it needs a process to itself.

mod ambience;
mod announcer_equip;
mod audio_tape;
mod base_scope;
mod input_tape;
mod lab_pause_mix;
mod match_chat_shot;
mod posted;
mod prematch_music;
mod scope_lists;
mod shell_store;
mod tape_notes;

#[path = "../../mvs-dev/shared/tests_listed.rs"]
mod tests_listed;
