//! Labels on the shared Local Play roster.

pub const SETTINGS: &str = "Match Settings";
pub const ADD_CPU: &str = "+ CPU";
pub const ADD_SLOT: &str = "+ Slot";
pub const START: &str = "Select Stage";
pub const JOIN: &str = "Press a button to join";
pub const CPU: &str = "CPU";
pub const VACANT: &str = "Open";
pub const PICK: &str = "Pick a fighter";
pub const BANNER: &str = "Banner";
pub const RINGOUT: &str = "Ringout";
pub const TAUNTS: &str = "Taunts and Stickers";
pub const PERKS: &str = "Edit Perks";
pub const OPTIONS: [&str; 3] = ["Controls", "Cosmetics", "Name"];
pub const FOOTER: [&str; 6] = ["Back", "Pick", "Perks", "Options", "Skin", "Team"];
pub const DIFFICULTY: [&str; 5] = ["Very Easy", "Easy", "Medium", "Hard", super::EXPERT];

pub fn count(n: usize, max: usize) -> String {
    format!("{n} / {max}")
}
pub fn player(n: usize) -> String {
    format!("P{}", n + 1)
}
pub fn team(n: u8) -> String {
    (n + 1).to_string()
}
pub fn settings(p: &mvs_settings::LocalPlaySettings) -> (&'static str, String) {
    let (mode, score) = match p.team_style {
        2 => ("Local: Free for All", "Highest score".into()),
        style => (if style == 0 { "Local: 1 vs 1" } else { "Local: Teams" }, format!("{} ringouts", p.ringouts)),
    };
    let time = if p.time == 0 { "No time limit".into() } else { format!("{} min", p.time / 60) };
    let hazards = if p.hazards { "On" } else { "Off" };
    let teams = if p.team_style == 1 { format!("{} teams   /   ", p.teams) } else { String::new() };
    (mode, format!("{teams}{score}   /   {time}   /   Hazards {hazards}"))
}

pub const CATEGORIES: [&str; 4] = ["Offense", "Defense", "Utility", "Signature"];
pub const RECOMMEND: &str = "Auto Equip";
pub const CLEAR: &str = "Clear All";
pub const DONE: &str = "Done";
pub const STACKED: &str = "Stacked";
pub const STACKS: &str = "When stacked";
pub const ALLY: &str = "Teammate equipped";
pub const EMPTY: &str = "Empty";
pub const EQUIP: &str = "Equip";
pub const REMOVE: &str = "Remove";
pub const SLOT: &str = "Change slot";
