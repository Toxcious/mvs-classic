//! (the port's own) Replays: a match recorded to a file of its inputs and played back from it.

pub mod controls;
pub mod deps;
pub mod file;
pub mod list;
pub mod play;
pub mod record;
pub mod stage;

/// The data folder's folder of replays.
pub const REPLAY_DIR: &str = "replays";
