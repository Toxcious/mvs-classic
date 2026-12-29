//! Headings and actions for related groups of Lab Tools controls.
pub const DEBUFFS: &str = "Debuffs";
pub const PROTECTION: &str = "Protection and healing";
pub const BOOSTS: &str = "Boosts";
pub const UNLISTED: &str = "Unlisted";
pub const MOVEMENT: &str = "Movement";
pub const DAMAGE: &str = "Damage";
pub const LOCK_DAMAGE: &str = "Lock damage";
pub const REACTION: &str = "Hit reactions";
pub const DEFENSE: &str = "Defense";
pub const POSITION: &str = "Position";
pub const TURN: &str = "Turn around";
pub const TO_SPAWN: &str = "Return to spawn";
pub const CONTROL: &str = "Fighter controls";
pub fn remove_bots(count: usize) -> String {
    if count == 1 { "Remove extra bot".into() } else { format!("Remove {count} extra bots") }
}
pub const AIR: &str = "Ground and air";
pub const DODGE: &str = "Dodge meter";
pub const RESPAWNS: &str = "Respawns";
pub const AUTO: &str = "Active auto-spawn";
pub const CLEANUP: &str = "Cleanup";
pub const CAMERA: &str = "Camera";
pub const WHEEL: &str = "Chaos Wheel";
pub const AUTO_SPIN: &str = "Automatic spins";
pub fn show_pool(count: usize) -> String {
    format!("Edit pool ({count} selected)")
}
pub fn pool_entry(name: &str, tier: &str) -> String {
    format!("{name} ({tier})")
}
pub const PLAYBACK: &str = "Playback";
pub const TRACK_ACTIONS: &str = "Manage track";
pub const TRACK_SETTINGS: &str = "Track settings";
pub const BOT: &str = "Bot behavior";
pub const RESET: &str = "Emergency reset";
pub const OPTIONS: &str = "Preset options";
pub const STOP_RECORDING: &str = "Stop recording";
pub const STOP_PLAYBACK: &str = "Stop playback";
pub const PLAYING: &str = "Now playing";
pub const REPLACE_TRACK: &str = "Record over track";
pub const START_RECORDING: &str = "Recording starts with your first input. Reopen Lab Tools to stop.";
pub const RESUME_RECORDING: &str = "Close Lab Tools to keep recording.";
pub const WAIT_FOR_INPUT: &str = "Close Lab Tools and move or attack to start recording.";

pub fn recording(used: usize, total: usize) -> String {
    format!("{} ({used} of {total} tracks used)", super::RECORDING)
}

pub fn track(index: usize, frames: usize) -> String {
    let n = index + 1;
    match frames {
        0 => super::slot(index, false),
        1 => format!("{n} (1 frame)"),
        _ => format!("{n} ({frames} frames)"),
    }
}
