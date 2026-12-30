//! Classic's spectator controls, camera shortcuts and local match totals.

use crate::spectator::Camera;

pub const TAB: &str = "Tab";
pub const STATS: &str = "Stats";
pub const DISPLAY: &str = "Display";
pub const HIDE: &str = "Hide controls";
pub const LEAVING: &str = "LEAVING MATCH…";
pub const CAMERAS: &str = "CAMERAS";
pub const DISPLAY_TITLE: &str = "DISPLAY";
pub const SHORTCUTS: &str = "Camera shortcuts";
pub const RESET: &str = "Reset";
pub const LISTENING: &str = "Press a key";
pub const SET_KEY: &str = "New shortcut";
pub const INVALID_KEY: &str = "Choose another key";
pub const CANCEL: &str = "Esc   Cancel";
pub const AUTO: &str = "Auto-hide";
pub const DELAY: &str = "3s";
pub const PIN: &str = "Pinned";
pub const HIDDEN: &str = "Hidden";
pub const PROMPTS: [&str; 2] = ["Prompts   Keyboard   ›", "Prompts   Controller   ›"];
pub const STATS_ROWS: [&str; 6] =
    ["Ring-outs", "Damage dealt", super::DETAIL_ROWS[0], super::DETAIL_ROWS[1], "Best combo", super::ATTACKS_DODGED];

pub const ALL: &str = "ALL";
pub const FLIGHT: [(&str, &str); 6] =
    [("WASD", "Move"), ("Drag", "Look"), ("Space", "Up"), ("Ctrl", "Down"), ("Shift", "Fast"), ("Scroll", "Zoom")];
pub const STICKS: [&str; 2] = ["Left stick", "Right stick"];

pub fn number(slot: usize) -> String {
    format!("P{}", slot + 1)
}

pub fn camera(camera: Camera, long: bool) -> &'static str {
    let labels = match camera {
        Camera::Match => ["Match"; 2],
        Camera::Follow(_) => [""; 2],
        Camera::Split => ["Split", "Split screen"],
        Camera::Wide => ["Wide"; 2],
        Camera::Ledge => ["Ledge", "Ledge cam"],
        Camera::Low => ["Low", "Low angle"],
        Camera::Sky => ["Sky", "Sky cam"],
        Camera::Free => ["Free", "Free camera"],
    };
    labels[usize::from(long)]
}
