//! Physical button names in bindings::PAD_BUTTONS order. These also label controls with no imported picture.

pub const STYLE_LABELS: [&str; 5] = ["Auto", "Xbox", "PS4", "PS5", "Nintendo"];
pub const SELECT: &str = "Select";
pub const XBOX: [&str; 16] =
    ["A", "B", "X", "Y", "LB", "RB", "LT", "RT", "View", "Menu", "LS", "RS", "Up", "Down", "Left", "Right"];
pub const PS: [&str; 16] = [
    "Cross",
    "Circle",
    "Square",
    "Triangle",
    "L1",
    "R1",
    "L2",
    "R2",
    "Touch pad",
    "Options",
    "L3",
    "R3",
    "Up",
    "Down",
    "Left",
    "Right",
];
pub const NINTENDO: [&str; 16] =
    ["B", "A", "Y", "X", "L", "R", "ZL", "ZR", "-", "+", "LS", "RS", "Up", "Down", "Left", "Right"];
