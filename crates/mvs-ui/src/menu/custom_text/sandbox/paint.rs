//! Labels shared by Lab Tools and the in-fight controls.

pub const TITLE: &str = super::LAB_TOOLS;
pub const PAGES: [&str; 7] = ["SPAWN", "FIGHTERS", "EFFECTS", "MATCH", "BUILD", "TRAINING", "PRESETS"];
pub const RESET: &str = super::RESET;
pub const PAUSED: &str = "PAUSED";
pub const LOADING: &str = "Loading…";
pub const MOVE: &str = "MOVE";
pub const UNDO: &str = "UNDO";
pub const FINISH: &str = "SPAWN ALL";
pub const BACK: &str = "BACK";
pub const PAN: &str = "PAN";
pub const ZOOM: &str = "ZOOM";

/// Standard button order in bindings::PAD_BUTTONS. The painter selects the device art.
pub fn pad_icon(index: usize) -> &'static str {
    crate::prompts::XBOX.get(index).copied().unwrap_or("")
}

pub fn keycap(key: &str) -> &str {
    match key {
        "LeftMouseButton" => "LMB",
        "RightMouseButton" => "RMB",
        "MiddleMouseButton" => "MMB",
        "ThumbMouseButton" => "Mouse 4",
        "ThumbMouseButton2" => "Mouse 5",
        "SpaceBar" => "Space",
        "LeftControl" => "L Ctrl",
        "RightControl" => "R Ctrl",
        "LeftShift" => "L Shift",
        "RightShift" => "R Shift",
        _ => key,
    }
}

/// Text fallback for an unavailable controller image. Never show a keyboard key for a pad action.
pub fn button_name(icon: &str, sony: bool) -> &'static str {
    if icon == "XB-Icon-LEFT-STICK" {
        return "Left stick";
    }
    let Some(i) = crate::prompts::XBOX.iter().position(|&n| n == icon) else { return "" };
    crate::prompts::label(crate::prompts::preview_style(sony), crate::bindings::PAD_BUTTONS[i]).unwrap_or_default()
}

pub fn zoom_keys(sony: bool) -> &'static str {
    use crate::controllers::Style;
    match crate::prompts::preview_style(sony) {
        Style::Ps4 | Style::Ps5 | Style::Ps4Back | Style::Ps5Back => "L2 / R2",
        Style::Nintendo | Style::NintendoLetters => "ZL / ZR",
        _ => "LT / RT",
    }
}

pub fn track(index: usize) -> String {
    format!("TRACK {index}")
}

pub fn recording(index: usize, count: usize) -> String {
    format!("RECORDING TRACK {} ({count} FRAME{})", index + 1, if count == 1 { "" } else { "S" })
}

pub fn playing(index: usize, cursor: usize, total: usize) -> String {
    format!("PLAYING TRACK {} ({cursor}/{total})", index + 1)
}

pub fn frames(frame: usize, end: usize) -> String {
    format!("{frame} OF {end} FRAME{}", if end == 1 { "" } else { "S" })
}

pub fn pending(name: &str, count: usize, limit: usize) -> String {
    let name = name.to_uppercase();
    format!("{name} ({count}/{limit} MARKED)")
}

pub fn effect_count(state: mvs_sim::sandbox::effects::Readback) -> String {
    if state.mixed {
        return "Mixed".into();
    }
    if state.native && !state.active {
        return "Base".into();
    }
    if !state.active {
        return String::new();
    }
    let count = if state.count > 1 { format!("\u{d7}{}", state.count) } else { String::new() };
    if state.permanent || state.ticks == 0 {
        return count;
    }
    format!("{} {}s", count, state.ticks.div_ceil(60)).trim().to_owned()
}

pub fn waiting(index: usize) -> String {
    format!("TRACK {} IS WAITING FOR INPUT", index + 1)
}
