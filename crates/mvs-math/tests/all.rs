//! The crate's integration tests in one program: a program each would be linked each. A new file in `tests/` is
//! listed here, or has a `[[test]]` of its own in `Cargo.toml` when it needs a process to itself.

mod f32_crt;
mod f32_estimate;
mod f32_fmath;
mod f32_vector;
mod tape;

#[path = "../../mvs-dev/shared/tests_listed.rs"]
mod tests_listed;
