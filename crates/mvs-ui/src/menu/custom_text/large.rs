//! Words for the shared custom game lineup.
use super::{REPLAY_CUSTOM, TEAMS};

pub const WAITING: &str = "Waiting for players";

pub fn versus(a: usize, b: usize) -> String {
    format!("{a} VS {b}")
}

pub fn teams(n: usize) -> String {
    format!("{n} {TEAMS}").to_uppercase()
}

pub fn spectating(shape: &str) -> String {
    format!("{REPLAY_CUSTOM} / {shape}")
}

pub fn progress(locked: usize, total: usize, perks: bool) -> String {
    let state = if perks { "ready" } else { "locked in" };
    format!("{locked} of {total} {state}")
}
