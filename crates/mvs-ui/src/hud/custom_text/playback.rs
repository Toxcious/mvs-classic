//! The saved replay's status and controls.

pub const PLAYING: &str = "PLAYING";
pub const PAUSED: &str = "PAUSED";
pub const END: &str = "END";
pub const SEEKING: &str = "SEEKING";
pub const FROM: &str = "FROM";
pub const DRIFTED: &str = "Plays differently from the recording";

pub fn destination(time: &str) -> String {
    format!("TO {time}")
}

pub fn progress(fraction: f64) -> String {
    let percent = (fraction.clamp(0.0, 1.0) * 100.0).floor();
    format!("{percent}%")
}

pub const PAUSE: &str = "Pause";
pub const RESUME: &str = "Resume";
pub const REPLAY: &str = "Replay";
pub const BACK: &str = "Back 5s";
pub const FORWARD: &str = "Forward 5s";
pub const SPEED: &str = "Speed";
pub const HIDE: &str = "Hide HUD";
pub const LEAVE: &str = "Leave";

pub const SPACE: &str = "Space";
pub const HIDE_KEY: &str = "H";
pub const ESC: &str = "Esc";
