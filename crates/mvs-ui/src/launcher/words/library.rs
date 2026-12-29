//! What the launcher says when installing or recovering mods.

pub const WORKER: &str = "The mod check stopped. Try again.";
pub const AMBIGUOUS: &str = "Use a separate folder for each mod.";
pub const FIGHTERS_OFF: &str = "This version of the game cannot load custom fighters.";
pub const CHANGED: &str = "The files have changed. Check the new version and try again.";
pub const MANUAL: &str = "This is a manual copy. Move it out of the mods folder before installing another version.";
pub const INSTALLED: &str = "Already installed.";
pub const RECHECK: &str = "The files changed. Check this mod before turning it back on.";
pub const DAMAGED: &str = "Could not read the stage and rule switches. Check content.json in the data folder.";
pub const DUPLICATE: &str = "Two mods have the same ID. Keep one copy in the mods folder.";
pub const REMOVED: &str = "Moved to the backup folder.";

pub fn detail(kind: &str, version: &str, author: &str) -> String {
    let kind = match kind {
        "mode" => "Mode",
        "mutator" => "Mutator",
        _ => "Stage",
    };
    if author.is_empty() { format!("{kind}  ·  {version}") } else { format!("{kind}  ·  {version}  ·  {author}") }
}

pub const PRIVATE: &str = "This file belongs to another mod. Choose the whole folder.";
pub const SCRIPT: &str = "Script";
pub fn recovered(file: &str) -> String {
    format!("Reset stage and rule switches. Your previous choices are in {file}.")
}
pub const BUSY: &str = "Finish the changes in Mods before starting the game.";

pub fn cosmetics_recovered(file: &str) -> String {
    format!("Cosmetics are off. Check your switches. We kept your old list in {file}.")
}

pub fn cosmetics_unreadable(why: &str) -> String {
    format!("Cosmetics are off. Check mods.json and restart. {why}")
}
