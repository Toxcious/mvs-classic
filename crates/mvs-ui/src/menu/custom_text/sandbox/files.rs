//! Lab Tools setup files and the checkpoint included in a player’s drill.

pub const INVALID: &str = "Invalid preset file";
pub const LARGE: &str = "Preset files can be up to 4 MB";
pub const CHECKPOINT_LARGE: &str = "Preset exceeds 4 MB. Try Settings only.";
pub const MISSING: &str = "Could not read the preset file";
pub const FAILED: &str = "Could not save the preset file";
pub const VERSION: &str = "This preset needs a different game or file version";
pub const REVISION: &str = "Select the same stage and fighter versions first";
pub const ROOT: &str = "Turn on Settings only to load from a different starting frame";
pub const HISTORY: &str = "Turn on Settings only to save without the missing history";
pub const LIMIT: &str = "This checkpoint takes too long. Try Settings only";
pub const MISMATCH: &str = "This checkpoint plays differently. Try Settings only";
pub const CAPACITY: &str = "Some spawns could not fit. Try Settings only";
pub const EMPTY: &str = "No preset to undo";
pub const UNDONE: &str = "Preset undone";
pub const SETUP: &str = "Settings and positions applied";
pub const RESTORED: &str = "Checkpoint restored";
pub const SAVED: &str = "Preset saved";
pub const NAME: &str = "Choose a name up to 32 characters without slashes or colons";

pub fn slot(index: usize) -> String {
    format!("Preset {}", index + 1)
}

pub fn requires(stage: &str, fighters: &[String]) -> String {
    format!("Select {stage} with {}", fighters.join(" + "))
}

pub const MY_PRESETS: &str = "My presets";
pub const FIRST: &str = "Save your first preset";
pub const LOAD: &str = "Load preset";
pub const RENAME: &str = "Name preset";
pub const ICON: &str = "Choose an icon";
pub const INCLUDE_TRACKS: &str = "Include recordings";
pub const SETTINGS_ONLY: &str = "Settings only";
pub const OVERWRITE: &str = "Overwrite preset";
pub const UNDO: &str = "Undo preset";

pub fn save_name(i: usize, name: Option<&str>) -> String {
    format!("{} ({})", i + 1, name.unwrap_or("empty"))
}

// Saved by index. Append new choices so existing saves keep their icons.
pub const ICONS: [(&str, &str); 50] = [
    ("Power", "UI_Stat_MaxDamage_Icon"),
    ("Rocket", "UI_AbilityIcons_Bugs_Rocket"),
    ("Iron Giant", "UI_Stat_C017_Icon"),
    ("Black Adam", "UI_Stat_C021_Icon"),
    ("Dodge", "UI_Stat_Dodged_Icon"),
    ("Morty", "UI_Stat_C019_Icon"),
    ("Double ringout", "UI_Stat_DoubleRingouts_Icon"),
    ("Shaggy", "UI_Stat_Shaggy_Icon"),
    ("Assist", "UI_Stat_Assists_Icon"),
    ("Dice", "ui_icons_dice"),
    ("Duel", "UI_Stat_1v1Wins_Icon"),
    ("Teams", "UI_Stat_2v2Wins_Icon"),
    ("Free for all", "UI_Stat_FFAWins_Icon"),
    ("Best of three", "UI_Stat_BestOf3_Icon"),
    ("Ringout", "UI_Stat_Ringouts_Icon"),
    ("Crown", "UI_Stat_RingoutLeader_Icon"),
    ("Trophy", "UI_Stat_OverallWins_Icon"),
    ("Arcade", "UI_Stat_Aracde_Hard_Icon"),
    ("Basketball", "UI_Stat_PointsScored_TheCourt_Icon"),
    ("Fighter", "UI_Stat_MaxCharacters_Icon"),
    ("Arya", "UI_Stat_Arya_Icon"),
    ("Batman", "UI_Stat_Batman_Icon"),
    ("Bugs Bunny", "UI_Stat_Bugs_Icon"),
    ("Finn", "UI_Stat_Finn_Icon"),
    ("Garnet", "UI_Stat_Garnet_Icon"),
    ("Gizmo", "UI_Stat_C023A_Icon"),
    ("Harley Quinn", "UI_Stat_Harley_Icon"),
    ("Jake", "UI_Stat_Jake_Icon"),
    ("LeBron", "UI_Stat_C016_Icon"),
    ("Marvin", "UI_Stat_C018_Icon"),
    ("Reindog", "UI_Stat_Reindog_Icon"),
    ("Rick", "UI_Stat_C020_Icon"),
    ("Steven", "UI_Stat_Steven_Icon"),
    ("Stripe", "UI_Stat_C023B_Icon"),
    ("Superman", "UI_Stat_Superman_Icon"),
    ("Taz", "UI_Stat_C015_Icon"),
    ("Tom and Jerry", "UI_Stat_TomJerry_Icon"),
    ("Velma", "UI_Stat_Velma_Icon"),
    ("Wonder Woman", "UI_Stat_WW_Icon"),
    ("Sandwich", "sandwich2"),
    ("Shield", "UI_AbilityIcons_WW_Shield"),
    ("Dagger", "UI_AbilityIcons_Arya_Dagger"),
    ("Batarang", "UI_AbilityIcons_Batman_Batarang"),
    ("Bomb", "UI_AbilityIcons_Harley_Bomb"),
    ("Fireball", "UI_AbilityIcons_Reindog_Fireball"),
    ("Tornado", "UI_AbilityIcons_C015_Tornado"),
    ("Blaster", "UI_AbilityIcons_C019_Blaster"),
    ("Portal", "UI_AbilityIcons_C019_Portal"),
    ("Spaceship", "UI_AbilityIcons_C019_Ship"),
    ("Trap", "UI_AbilityIcons_TJ_Trap"),
];
