//! The crate's integration tests in one program: a program each would be linked each. A new file in `tests/` is
//! listed here, or has a `[[test]]` of its own in `Cargo.toml` when it needs a process to itself.

mod path_vectors;
mod protocol_vectors;
mod record_vectors;
mod referee_tape;
mod referee_watchers;
mod relay_messages;
mod seal_vectors;
mod wire_vectors;

#[path = "../../mvs-dev/shared/tests_listed.rs"]
mod tests_listed;
