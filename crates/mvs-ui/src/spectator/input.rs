//! Keyboard, controller and pointer input for the spectator dock.

use super::{Action, Camera, Controls, Panel};
use crate::bindings::is_gamepad_key;
use crate::menu::input::{MenuInput, PadEvent};
use crate::menu::manager::menu_button;

mod flight;
pub(super) use flight::Flight;

impl Controls {
    /// Called after match chat has claimed its keys. Time is the match's real clock, in seconds.
    /// The one true return starts UI_Spectator_Hotkeys' existing leave timer.
    pub fn frame(
        &mut self,
        input: &[MenuInput],
        now: f64,
        players: usize,
        mut hit: impl FnMut(&Self, [f64; 2]) -> Option<Action>,
    ) -> bool {
        if self.leaving {
            return false;
        }
        let last = self.last_frame.replace(now);
        let dt = (now - last.unwrap_or(now)).clamp(0.0, 0.1);
        let dock_ready = players > 0 && !self.versus_card;
        if dock_ready {
            self.fade(now);
        }
        let mut pads = Vec::new();
        for &event in input {
            match event {
                MenuInput::Key { key, down, repeat: false, player, .. } if is_gamepad_key(key) => {
                    if key == "Gamepad_LeftTrigger" {
                        self.left_trigger = down;
                    } else if down {
                        self.button(key, player, self.left_trigger, players);
                    }
                }
                MenuInput::Key { key, down, repeat: false, .. } => self.key(key, down, players),
                MenuInput::Pad { pad, player, state } => pads.push((pad, player, state)),
                MenuInput::MouseMove { x, y } => self.motion([x, y]),
                MenuInput::MouseButton { button: 0, down } => self.click(down, players, &mut hit),
                MenuInput::Wheel { notches } if self.flying(players) => {
                    self.flight.scroll(notches as f32);
                    self.pad = false;
                    if !self.is_hidden() {
                        self.show(true);
                    }
                }
                _ => {}
            }
            if self.leaving {
                return true;
            }
        }
        let mut poller = std::mem::take(&mut self.pads);
        poller.poll(&pads, last.is_none(), dt, now, &mut |event| {
            if let PadEvent::Press { key, player, pad, .. } = event {
                // PAD_BUTTONS[6] is LT. Read the whole sample so simultaneous LT + D-pad works
                // and a trigger held across the start of the match is still a modifier.
                let lt = pads.iter().any(|(i, _, state)| *i == pad && state.buttons & (1 << 6) != 0);
                self.button(key, player, lt, players);
            }
        });
        self.pads = poller;
        if self.flying(players) {
            let stick = self.flight.step(&mut self.free, dt as f32, &pads);
            if stick {
                self.pad = true;
            }
            if (stick || self.flight.keys_held()) && !self.is_hidden() {
                self.show(true);
            }
        }
        if dock_ready {
            self.idle_since.get_or_insert(now);
        } else {
            self.idle_since = None;
        }
        if players == 0 {
            self.stop_motion();
        }
        self.leaving
    }

    fn flying(&self, players: usize) -> bool {
        players > 0 && self.camera == Camera::Free && self.panel.is_none() && !self.leaving
    }

    fn key(&mut self, key: &'static str, down: bool, players: usize) {
        const MODIFIERS: [&str; 6] =
            ["LeftControl", "RightControl", "LeftAlt", "RightAlt", "LeftCommand", "RightCommand"];
        if let Some(i) = MODIFIERS.iter().position(|&k| k == key) {
            if down {
                self.modifiers |= 1 << i;
            } else {
                self.modifiers &= !(1 << i);
            }
        }
        // Ctrl descends in free camera. Keep Ctrl+V and other system shortcuts away from the dock.
        if self.flying(players) && (!down || self.modifiers & !0b11 == 0) && self.flight.key(key, down) {
            if down {
                self.pad = false;
            }
            return;
        }
        if !down || self.modifiers != 0 {
            return;
        }
        self.pad = false;
        if let Some(i) = self.rebinding {
            if key == "Escape" {
                self.apply(Action::Back, players);
            } else if let Some(ch) = shortcut(key).filter(|_| fixed(key, false).is_none() && !Flight::uses(key)) {
                if let Some(other) = self.keys.iter().position(|&k| k == ch) {
                    self.keys.swap(i, other);
                } else {
                    self.keys[i] = ch;
                }
                self.rebinding = None;
                self.bad_key = false;
            } else {
                self.bad_key = true;
            }
            return;
        }
        if self.panel.is_some() {
            match key {
                "Up" | "Down" => return self.navigate(key == "Down", players),
                "Left" | "Right" if self.panel == Some(Panel::Stats) => return self.navigate(key == "Right", players),
                "SpaceBar" => return self.apply(self.confirm(), players),
                _ => {}
            }
        }
        if let Some(action) = fixed(key, self.camera == Camera::Free) {
            self.apply(action, players);
        } else if let Some(ch) = shortcut(key)
            && let Some(i) = self.keys.iter().position(|&k| k == ch)
        {
            self.apply(Action::Camera(Camera::PRESETS[i]), players);
        }
    }

    fn button(&mut self, key: &str, player: usize, lt: bool, players: usize) {
        let key = menu_button(key, crate::controllers::player_swapped(player));
        if self.panel.is_some() && !lt {
            // The camera list labels the D-pad shortcuts. Keep those live while the
            // left stick moves through the list, including any extra players.
            let next = match key {
                "Gamepad_LeftStick_Up" => Some(false),
                "Gamepad_LeftStick_Down" => Some(true),
                "Gamepad_DPad_Up" if self.panel != Some(Panel::Cameras) => Some(false),
                "Gamepad_DPad_Down" if self.panel != Some(Panel::Cameras) => Some(true),
                "Gamepad_DPad_Left" | "Gamepad_LeftStick_Left" if self.panel == Some(Panel::Stats) => Some(false),
                "Gamepad_DPad_Right" | "Gamepad_LeftStick_Right" if self.panel == Some(Panel::Stats) => Some(true),
                _ => None,
            };
            if let Some(next) = next {
                self.pad = true;
                self.rebinding = None;
                self.bad_key = false;
                return self.navigate(next, players);
            }
        }
        let action = match key {
            "Gamepad_FaceButton_Bottom" => self.confirm(),
            "Gamepad_FaceButton_Right" => Action::Back,
            "Gamepad_FaceButton_Left" => Action::Exit,
            "Gamepad_FaceButton_Top" => Action::Hide,
            "Gamepad_LeftShoulder" => Action::Previous,
            "Gamepad_RightShoulder" => Action::Next,
            "Gamepad_Special_Left" => Action::Panel(Panel::Cameras),
            "Gamepad_Special_Right" => Action::Panel(Panel::Display),
            "Gamepad_RightTrigger" if !self.flying(players) => Action::Camera(Camera::Free),
            "Gamepad_DPad_Up" => Action::Camera(if lt { Camera::Wide } else { Camera::Match }),
            "Gamepad_DPad_Left" => Action::Camera(if lt { Camera::Ledge } else { Camera::Follow(0) }),
            "Gamepad_DPad_Down" => Action::Camera(if lt { Camera::Low } else { Camera::Split }),
            "Gamepad_DPad_Right" => Action::Camera(if lt { Camera::Sky } else { Camera::Follow(1) }),
            _ => return,
        };
        if action != Action::Prompts {
            self.pad = true;
        }
        self.apply(action, players);
    }

    fn motion(&mut self, at: [f64; 2]) {
        let old = self.pointer.replace(at);
        if old != Some(at) {
            self.keyboard_navigation = false;
        }
        match self.drag {
            Some(from) => {
                self.drag = Some(at);
                self.flight.drag((at[0] - from[0]) as f32, (at[1] - from[1]) as f32);
            }
            None => {
                if old != Some(at)
                    && (!self.is_hidden() || old.is_none_or(|[x, y]| (x - at[0]).abs() + (y - at[1]).abs() > 2.0))
                {
                    self.pad = false;
                    if !self.manual_hide {
                        self.show(true);
                    }
                }
            }
        }
    }

    fn click(&mut self, down: bool, players: usize, hit: &mut impl FnMut(&Self, [f64; 2]) -> Option<Action>) {
        if !down {
            self.drag = None;
            return;
        }
        self.keyboard_navigation = false;
        let Some(at) = self.pointer else { return };
        let action = hit(self, at);
        if action != Some(Action::Prompts) {
            self.pad = false;
        }
        match action {
            Some(a) => self.apply(a, players),
            None if self.flying(players) => {
                self.drag = Some(at);
            }
            None => {}
        }
    }
}

fn fixed(key: &str, free: bool) -> Option<Action> {
    Some(match key {
        "Tab" => Action::Hide,
        "Escape" => Action::Back,
        "Q" | "Left" => Action::Previous,
        "E" | "Right" => Action::Next,
        "C" => Action::Panel(Panel::Cameras),
        "D" if !free => Action::Panel(Panel::Display),
        "S" if !free => Action::Panel(Panel::Stats),
        "F2" if free => Action::Panel(Panel::Display),
        "F1" if free => Action::Panel(Panel::Stats),
        "R" => Action::Camera(Camera::Match),
        "V" => Action::Exit,
        _ => return None,
    })
}

fn shortcut(key: &str) -> Option<char> {
    const NUMBERS: [&str; 10] = ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];
    if let Some(i) = NUMBERS.iter().position(|&k| k == key.strip_prefix("NumPad").unwrap_or(key)) {
        return char::from_digit(i as u32, 10);
    }
    let ch = key.chars().next()?;
    (key.len() == 1 && ch.is_ascii_alphanumeric()).then_some(ch.to_ascii_uppercase())
}
