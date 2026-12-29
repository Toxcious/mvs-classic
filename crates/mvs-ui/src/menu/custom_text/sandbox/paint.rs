//! Labels shared by Lab Tools and the in-fight controls.

pub const TITLE: &str = super::LAB_TOOLS;
pub const TOUCH: &str = "Touch pad";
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

/// Standard button order in bindings::PAD_BUTTONS. The painter selects the PlayStation art.
pub fn pad_icon(index: usize) -> &'static str {
    const ICONS: [&str; 16] = [
        "XB-Icon-A",
        "XB-Icon-B",
        "XB-Icon-X",
        "XB-Icon-Y",
        "XB-Icon-LB",
        "XB-Icon-RB",
        "XB-Icon-LT",
        "XB-Icon-RT",
        "XB-Icon-VIEW",
        "XB-Icon-MENU",
        "XB-Icon-LEFT-STICK-BUTTON",
        "XB-Icon-RIGHT-STICK-BUTTON",
        "XB-Icon-DPAD-UP",
        "XB-Icon-DPAD-DOWN",
        "XB-Icon-DPAD-LEFT",
        "XB-Icon-DPAD-RIGHT",
    ];
    ICONS.get(index).copied().unwrap_or("")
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
    let (xbox, ps) = match icon {
        "XB-Icon-A" => ("A", "X"),
        "XB-Icon-B" => ("B", "Circle"),
        "XB-Icon-X" => ("X", "Square"),
        "XB-Icon-Y" => ("Y", "Triangle"),
        "XB-Icon-LT" => ("LT", "L2"),
        "XB-Icon-RT" => ("RT", "R2"),
        "XB-Icon-LEFT-STICK-BUTTON" => ("LS", "L3"),
        "XB-Icon-RIGHT-STICK-BUTTON" => ("RS", "R3"),
        "XB-Icon-LB" => ("LB", "L1"),
        "XB-Icon-RB" => ("RB", "R1"),
        "XB-Icon-LEFT-STICK" => return "Left stick",
        "XB-Icon-DPAD-UP" => return "Up",
        "XB-Icon-DPAD-RIGHT" => return "Right",
        "XB-Icon-DPAD-LEFT" => return "Left",
        "XB-Icon-DPAD-DOWN" => return "Down",
        "XB-Icon-VIEW" => ("View", TOUCH),
        "XB-Icon-MENU" => ("Menu", "Options"),
        _ => return "",
    };
    if sony { ps } else { xbox }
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
