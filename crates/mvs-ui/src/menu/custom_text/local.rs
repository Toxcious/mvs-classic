//! The port's own words on the shared Local Play roster (the beta's: `widgets/local_play/beta_text.rs`).

pub const ADD_CPU: &str = "+ CPU";
pub const ADD_SLOT: &str = "+ Slot";
pub const START: &str = "Select Stage";
pub const CPU: &str = "CPU";
pub const VACANT: &str = "Open";
pub const PICK: &str = "Pick a fighter";
pub const TAUNTS: &str = "Taunts and Stickers";
pub const COSMETICS: &str = "Cosmetics";
pub const CONFIRM: &str = "Pick";
pub const OPTIONS: &str = "Options";
pub const VERSUS: &str = "Versus";

pub fn count(n: usize, max: usize) -> String {
    format!("{n} / {max}")
}
pub fn player(n: usize) -> String {
    format!("P{}", n + 1)
}
pub fn team(n: u8) -> String {
    (n + 1).to_string()
}
/// Before the rules line, in Versus.
pub fn teams(n: u8) -> String {
    format!("{n} teams, ")
}

pub const RECOMMEND: &str = "Auto Equip";
pub const ALLY: &str = "Teammate equipped";
pub const SLOT: &str = "Change slot";
