//! The crate's integration tests in one program: a program each would be linked each. A new file in `tests/` is
//! listed here, or has a `[[test]]` of its own in `Cargo.toml` when it needs a process to itself.

mod common;
#[path = "common/tape.rs"]
mod tape;

mod backend_stop;
mod backends_held;
mod big_lobby;
mod big_match;
mod codes_vectors;
mod encode_input;
mod kept;
mod lan_vectors;
mod netproc_custom;
mod netproc_queue;
mod police_minion;
mod rollback_fuzz;
mod sessions;
mod signin;
mod trace_session;
mod unsent;
mod watch;

#[path = "../../mvs-dev/shared/tests_listed.rs"]
mod tests_listed;
