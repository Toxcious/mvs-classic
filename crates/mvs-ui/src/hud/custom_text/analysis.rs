//! Lab analysis notifications, attempt playback and trim controls.
use super::playback;

pub const ANALYSIS_READY: &str = "ANALYSIS MODE";
pub const START_ATTEMPT: &str = "Land a hit to start recording automatically.";
pub const RECORDING: &str = "RECORDING";
pub const NO_ATTEMPT: &str = "NO ATTEMPTS YET";
pub const LAND_HIT: &str = "Land a hit to record an attempt.";
pub const KEYS_IN_USE: &str = "REPLAY KEYS IN USE";
pub const DAMAGE: &str = "Damage";

pub fn frames(n: u32) -> &'static str {
    if n == 1 { "Frame" } else { "Frames" }
}

pub fn hit_label(n: usize) -> &'static str {
    if n == 1 { "HIT" } else { "HITS" }
}

pub fn hits(n: usize) -> String {
    format!("{n} {}", hit_label(n))
}

pub const OF: &str = "OF";
pub const BOT: &str = "BOT";
pub const FAILED: &str = "Replay diverged. Choose another attempt or go back.";

pub const ATTEMPT: &str = "ATTEMPT";

pub fn bot_damage(damage: f32) -> String {
    format!("{damage:.1}%")
}

pub const FRAME: &str = "FRAME";

pub fn range(start: u32, end: u32) -> String {
    if start == end { start.to_string() } else { format!("{start} - {end}") }
}

pub const PLAY: (&str, &str) = (playback::SPACE, "Play / pause");
pub const RESTART: (&str, &str) = ("R", "Full replay");
pub const FIRST: (&str, &str) = ("F", "First hit");
pub const SPEED: (&str, &str) = ("S", playback::SPEED);
pub const STEP: &str = "Step";
pub const SET_START: (&str, &str) = ("I", "Set start");
pub const SET_END: (&str, &str) = ("O", "Set end");
pub const RESET: (&str, &str) = ("U", "Reset range");
pub const BACK: (&str, &str) = (playback::ESC, "Back");
