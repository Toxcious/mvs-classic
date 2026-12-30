//! Pad art follows the physical key after the action has been resolved. Never change a binding for display.

use crate::bindings::PAD_BUTTONS;
use crate::bundle::Bundle;
use crate::controllers::Style;
use crate::menu::custom_text::gamepad;

/// A short label for a physical gamepad key, including the ones with no imported artwork.
pub fn label(style: Style, key: &str) -> Option<&'static str> {
    let i = PAD_BUTTONS.iter().position(|&k| k == key)?;
    Some(match style {
        Style::Ps4Back | Style::Ps5Back if i == 8 => gamepad::SELECT,
        Style::Ps4 | Style::Ps5 | Style::Ps4Back | Style::Ps5Back => gamepad::PS[i],
        Style::NintendoLetters if i < 4 => gamepad::XBOX[i],
        Style::Nintendo | Style::NintendoLetters => gamepad::NINTENDO[i],
        _ => gamepad::XBOX[i],
    })
}

pub(crate) const XBOX: [&str; 16] = [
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

/// Older Lab and replay previews specify just whether this is a Sony pad.
pub(crate) fn preview_style(sony: bool) -> Style {
    if sony && !crate::controllers::initialized() { Style::Ps5 } else { crate::controllers::active_style() }
}

/// Translate a default texture name. Nintendo uses the same round letter masks in a different order.
/// None means draw the printed name as a keycap, never the default icon for a different button.
pub(crate) fn picture(style: Style, name: &str) -> Option<&str> {
    let ps = |shock: &'static str, sense: &'static str| {
        if matches!(style, Style::Ps4 | Style::Ps4Back) { shock } else { sense }
    };
    Some(match style {
        Style::Nintendo | Style::NintendoLetters => match name {
            "XB-Icon-A" if style == Style::Nintendo => "XB-Icon-B",
            "XB-Icon-B" if style == Style::Nintendo => "XB-Icon-A",
            "XB-Icon-X" if style == Style::Nintendo => "XB-Icon-Y",
            "XB-Icon-Y" if style == Style::Nintendo => "XB-Icon-X",
            "XB-Icon-LB" | "XB-Icon-RB" | "XB-Icon-LT" | "XB-Icon-RT" | "XB-Icon-VIEW" | "XB-Icon-MENU" => return None,
            _ => name,
        },
        Style::Ps4Back | Style::Ps5Back if name == "XB-Icon-VIEW" => return None,
        Style::Ps4 | Style::Ps5 | Style::Ps4Back | Style::Ps5Back => match name {
            "XB-Icon-A" => "PS-Icon-X",
            "XB-Icon-B" => "PS-Icon-CIRCLE",
            "XB-Icon-X" => "PS-Icon-SQUARE",
            "XB-Icon-Y" => "PS-Icon-TRIANGLE",
            "XB-Icon-LB" => "PS-Icon-L1",
            "XB-Icon-RB" => "PS-Icon-R1",
            "XB-Icon-LT" => "PS-Icon-L2",
            "XB-Icon-RT" => "PS-Icon-R2",
            "XB-Icon-LEFT-STICK-BUTTON" => "PS-Icon-L3",
            "XB-Icon-RIGHT-STICK-BUTTON" => "PS-Icon-R3",
            "XB-Icon-LEFT-STICK" => "PS-Icon-LEFT-STICK",
            "XB-Icon-RIGHT-STICK" => "PS-Icon-RIGHT-STICK",
            "XB-Icon-LEFT-STICK-UP" => "PS-Icon-LEFT-STICK-UP",
            "XB-Icon-LEFT-STICK-DOWN" => "PS-Icon-LEFT-STICK-DOWN",
            "XB-Icon-LEFT-STICK-LEFT" => "PS-Icon-LEFT-STICK-LEFT",
            "XB-Icon-LEFT-STICK-RIGHT" => "PS-Icon-LEFT-STICK-RIGHT",
            "XB-Icon-RIGHT-STICK-UP" => "PS-Icon-RIGHT-STICK-UP",
            "XB-Icon-RIGHT-STICK-DOWN" => "PS-Icon-RIGHT-STICK-DOWN",
            "XB-Icon-RIGHT-STICK-LEFT" => "PS-Icon-RIGHT-STICK-LEFT",
            "XB-Icon-RIGHT-STICK-RIGHT" => "PS-Icon-RIGHT-STICK-RIGHT",
            "XB-Icon-DPAD-UP" => ps("PS_DualShock_Icon_DPad_Up", "PS_DualSense_Icon_DPad_Up"),
            "XB-Icon-DPAD-DOWN" => ps("PS_DualShock_Icon_DPad_Down", "PS_DualSense_Icon_DPad_Down"),
            "XB-Icon-DPAD-LEFT" => ps("PS_DualShock_Icon_DPad_Left", "PS_DualSense_Icon_DPad_Left"),
            "XB-Icon-DPAD-RIGHT" => ps("PS_DualShock_Icon_DPad_Right", "PS_DualSense_Icon_DPad_Right"),
            "XB-Icon-DPAD" => ps("PS_DualShock_Icon_DPad_All", "PS_DualSense_Icon_DPad_All"),
            "XB-Icon-VIEW" => ps("PS_DualShock_Icon_Touchpad", "PS_Dualsense_Icon_Touchpad"),
            "XB-Icon-MENU" => ps("PS_DualShock_Icon_Options", "PS_DualSense_Icon_Options"),
            _ => name,
        },
        _ => name,
    })
}

pub(crate) fn icon<'a>(menu: &'a Bundle, style: Style, key: &str) -> Option<&'a str> {
    let name = PAD_BUTTONS
        .iter()
        .position(|&k| k == key)
        .map(|i| XBOX[i])
        .or_else(|| menu.input_icons.get(key).map(String::as_str))?;
    let art = picture(style, name)?;
    if art == name
        && let Some(path) = menu.input_icon(key)
    {
        return Some(path);
    }
    menu.result_art
        .get(art)
        .map(String::as_str)
        .or_else(|| menu.textures.get(art).map(|t| t.entry()).filter(|p| !p.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_uses_the_printed_letters_and_caps_for_missing_art() {
        let style = Style::Nintendo;
        for (i, expected) in ["B", "A", "Y", "X", "L", "R", "ZL", "ZR", "-", "+"].into_iter().enumerate() {
            assert_eq!(label(style, PAD_BUTTONS[i]), Some(expected));
            if i < 4 {
                assert_eq!(picture(style, XBOX[i]), Some(XBOX[i ^ 1]));
                assert_eq!(picture(Style::NintendoLetters, XBOX[i]), Some(XBOX[i]));
                assert_eq!(label(Style::NintendoLetters, PAD_BUTTONS[i]), Some(["A", "B", "X", "Y"][i]));
            } else {
                assert_eq!(picture(style, XBOX[i]), None);
                assert_eq!(picture(Style::NintendoLetters, XBOX[i]), None);
                assert_eq!(label(Style::NintendoLetters, PAD_BUTTONS[i]), Some(expected));
            }
        }
        assert_eq!(label(style, "SpaceBar"), None);
    }

    #[test]
    fn mapped_sony_select_never_prompts_for_a_touchpad() {
        for style in [Style::Ps4Back, Style::Ps5Back] {
            assert_eq!(picture(style, XBOX[8]), None);
            assert_eq!(label(style, PAD_BUTTONS[8]), Some(gamepad::SELECT));
            assert_eq!(picture(style, XBOX[0]), Some("PS-Icon-X"));
        }
    }

    #[test]
    fn playstation_has_model_specific_system_buttons_and_direction_pads() {
        for (i, name) in XBOX.iter().enumerate() {
            let ps4 = picture(Style::Ps4, name).unwrap();
            let ps5 = picture(Style::Ps5, name).unwrap();
            assert!(ps4.starts_with("PS") && ps5.starts_with("PS"));
            assert_eq!(ps4 != ps5, matches!(i, 8 | 9 | 12..=15));
            assert_eq!(picture(Style::Xbox, name), Some(*name));
        }
    }
}
