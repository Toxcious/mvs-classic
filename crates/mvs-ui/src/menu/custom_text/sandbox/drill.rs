//! Lab Tools recording, checkpoint and fighter control notices.
pub const TRACK_FULL: &str = "Recording stopped at the one-minute limit.";
pub const NO_CHECKPOINT: &str = "Save a checkpoint first.";
pub const NO_TRACK: &str = "Record a track first.";
pub const GUEST: &str = "Guests control their own fighters.";
pub const PICK_BOT: &str = "Pick a different fighter.";
pub const ONE_TARGET: &str = "Pick one fighter.";
pub const NO_TARGET: &str = "Select at least one fighter.";
pub const CONTROL: &str = "You now control the selected fighter.";
pub const RESTORED: &str = "You control P1 again.";
pub const ON_INPUT: &str = "Move or attack to start recording.";
pub const RECORDED: &str = "Finished recording the track.";
pub const EMPTY: &str = "Stopped without recording any inputs.";
pub const STOPPED: &str = "Stopped playback.";
pub const CLEARED: &str = "Cleared the track.";
pub const PLAYING: &str = "Started playing the track.";
pub const NO_START: &str = "Record this track here to practice with a teammate.";
pub const ONE_PARTNER: &str = "Pick a teammate from the recording.";
pub const PARTNER: &str = "You now control the recorded fighter's teammate.";
pub const INVALID_TRACK: &str = "This recording is invalid.";

pub fn saved(slot: usize) -> String {
    format!("Saved checkpoint {}.", slot + 1)
}
pub fn loaded(slot: usize) -> String {
    format!("Loaded checkpoint {}.", slot + 1)
}
