//! Independent Local Play pointers. Reuse the screen's pad poller for button edges so holding a button across
//! a modal boundary never confirms twice. A held key belongs to a player, even if another keyboard uses that key.

use super::{LEFT_STICK_DEAD_ZONE, MenuInput, MenuPad, Pointer};
use crate::menu::local_play_match::{InputSource, local_player_of, set_last_menu_device};
use crate::menu::{Manager, MenuView};

impl MenuView {
    /// Joined device slots while the lobby owns input. Its editors, dialogs and stage picker use ordinary focus.
    pub fn local_slots(&mut self) -> Option<[bool; 4]> {
        (self.manager.get_modal("localPlay").is_some()
            && !self.local_editor
            && self.manager.handle_input
            && !self.manager.is_waiting
            && !self.manager.is_transitioning()
            && Manager::latest_modal_id(self) == "localPlay"
            && !Manager::is_dialog_active(self))
        .then_some(self.local_joined)
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct LocalInput {
    pub axis: [f64; 2],
    pub device: Option<i32>,
    pub mouse: Option<[f64; 2]>,
    pub click: bool,
    pub accept: bool,
    pub back: bool,
    pub prev: bool,
    pub next: bool,
    pub start: bool,
    pub join: bool,
    pub perks: bool,
    pub options: bool,
    pub rules: bool,
    pub team_prev: bool,
    pub team_next: bool,
}

impl LocalInput {
    /// Any pad button joins; of a keyboard's keys only the confirm keys do, so Alt-Tab or Shift seats nobody.
    pub fn press(&mut self, key: &str) {
        let pad = key.starts_with("Gamepad_");
        self.join |= pad;
        self.device = Some(if pad { 0 } else { 1 });
        match key {
            "Enter" | "SpaceBar" | "C" | "V" | "Gamepad_FaceButton_Bottom" => {
                self.accept = true;
                self.join = true;
            }
            "Escape" | "Gamepad_FaceButton_Right" => self.back = true,
            "X" | "Gamepad_FaceButton_Left" => self.perks = true,
            "Y" | "Gamepad_FaceButton_Top" => self.options = true,
            "Q" | "Gamepad_LeftShoulder" => self.prev = true,
            "E" | "Gamepad_RightShoulder" => self.next = true,
            "H" | "R" | "Gamepad_LeftTrigger" => self.team_prev = true,
            "J" | "T" | "Gamepad_RightTrigger" => self.team_next = true,
            "Tab" | "Gamepad_Special_Left" => self.rules = true,
            "G" | "Gamepad_Special_Right" => self.start = true,
            _ => {}
        }
    }

    fn pointer(&mut self, at: [f64; 2], [w, h]: [u32; 2]) {
        self.device = Some(2);
        let layout = crate::menu::widgets::local_play::LobbyLayout::new([f64::from(w), f64::from(h)]);
        self.mouse = Some(layout.pointer(at));
    }

    fn stick(&mut self, state: MenuPad) {
        let held = |i: u32| f64::from(u8::from(state.buttons & (1_u32 << i) != 0));
        self.axis = [held(15) - held(14), held(13) - held(12)];
        for (dir, raw) in self.axis.iter_mut().zip(state.axes) {
            if *dir == 0.0 && raw.abs() > LEFT_STICK_DEAD_ZONE {
                *dir = raw;
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct LocalKeys([u8; 4]);

impl LocalKeys {
    /// Give a new user the first available number, skipping the devices reserved
    /// on entry that haven't joined. Never move a player already on the board.
    pub fn order_joins(&mut self, view: &mut MenuView) {
        use crate::menu::local_play_match::{local_player_devices, set_local_player_devices};
        let free = |i: usize| !view.local_joined[i];
        for i in 1..4 {
            if !free(i) || view.local_input[i].join {
                continue;
            }
            let Some(j) = (i + 1..4).find(|&j| free(j) && view.local_input[j].join) else { continue };
            let mut owners = local_player_devices();
            if owners.len() != 4 {
                break;
            }
            owners.swap(i, j);
            set_local_player_devices(owners);
            self.0.swap(i, j);
            view.local_input.swap(i, j);
        }
    }

    fn direction(&mut self, player: usize, key: &str, down: bool) {
        let Some(i) = ["A", "D", "W", "S", "Left", "Right", "Up", "Down"].iter().position(|k| *k == key) else {
            return;
        };
        if down {
            self.0[player] |= 1 << i;
        } else {
            self.0[player] &= !(1 << i);
        }
    }

    fn movement(&self, player: usize) -> [f64; 2] {
        let held = |mask: u8| f64::from(u8::from(self.0[player] & mask != 0));
        [held(0x22) - held(0x11), held(0x88) - held(0x44)]
    }

    pub fn read(
        &mut self,
        view: &mut MenuView,
        pointer: &mut Pointer,
        input: &[MenuInput],
        pads: &mut Vec<(usize, usize, MenuPad)>,
    ) {
        let mouse = local_player_of(InputSource::Kbm, -1).filter(|p| *p < 4);
        let size = view.size();
        for ev in input {
            match *ev {
                MenuInput::Key { key, down, repeat: false, player, .. } if player < 4 => {
                    self.direction(player, key, down);
                    if down {
                        view.local_pad = key.starts_with("Gamepad_");
                        if !view.local_pad {
                            set_last_menu_device(InputSource::Kbm);
                        }
                        view.local_input[player].press(key);
                    }
                }
                MenuInput::MouseMove { x, y } => {
                    let moved = pointer.mouse.replace([x, y]) != Some([x, y]);
                    pointer.set(x, y);
                    view.set_pointer(x, y);
                    if let Some(p) = mouse.filter(|&p| moved && view.local_joined[p]) {
                        view.local_pad = false;
                        view.local_input[p].pointer([x, y], size);
                    }
                }
                MenuInput::MouseButton { button, down: true } => {
                    if let (Some(p), Some(at)) = (mouse, view.mouse) {
                        set_last_menu_device(InputSource::Kbm);
                        view.local_pad = false;
                        let frame = &mut view.local_input[p];
                        frame.pointer(at, size);
                        frame.join |= button == 0;
                        frame.click |= button == 0;
                        frame.back |= button == 2;
                    }
                }
                // (an editor can close with its scroll bar's thumb held: the drag ends here too)
                MenuInput::MouseButton { button, down: false } => view.mouse_up(button),
                MenuInput::Pad { pad, player, state } if player < 4 => {
                    self.0[player] = 0;
                    pads.push((pad, player, state));
                    let frame = &mut view.local_input[player];
                    frame.stick(state);
                    if frame.axis != [0.0; 2] {
                        frame.device = Some(0);
                        view.local_pad = true;
                    }
                }
                _ => {}
            }
        }
        for (p, frame) in view.local_input.iter_mut().enumerate() {
            if self.0[p] != 0 {
                frame.axis = self.movement(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::ElementList;
    use crate::menu::local_play_match::{Device, set_local_player_devices, toggle_multi_input};
    use crate::menu::view::{Layer, NoRich, ViewBars};
    use crate::slate::{Tree, WidgetId};
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn local_play_mouse_tracks_its_own_keyboard_while_two_pads_move() {
        set_local_player_devices(vec![
            Some(Device::Pad(2)),
            Some(Device::Kbm),
            Some(Device::Keyboard(1)),
            Some(Device::Pad(0)),
        ]);
        let mut view = MenuView::new(Default::default(), Default::default(), [1280, 720]);
        let mut keys = LocalKeys::default();
        let mut pointer = Pointer::default();
        let mut pads = Vec::new();
        let key = |player, down| MenuInput::Key { key: "D", down, repeat: false, player, keyboard: player - 1 };
        keys.read(
            &mut view,
            &mut pointer,
            &[
                MenuInput::MouseMove { x: 640.0, y: 180.0 },
                MenuInput::MouseButton { button: 0, down: true },
                key(1, true),
                key(2, true),
                MenuInput::Pad { pad: 2, player: 0, state: MenuPad { axes: [-0.8, 0.12, 0.0, 0.0], buttons: 0 } },
                MenuInput::Pad { pad: 0, player: 3, state: MenuPad { axes: [0.0; 4], buttons: 1 << 13 } },
            ],
            &mut pads,
        );
        let f = view.local_input;
        assert!(f[1].click && !f[0].click);
        assert_eq!(f[1].mouse, Some([960.0, 270.0]));
        assert_eq!(f[0].axis, [-0.8, 0.0]);
        assert_eq!(f[3].axis, [0.0, 1.0]);
        view.local_input = Default::default();
        keys.read(&mut view, &mut pointer, &[key(1, false)], &mut pads);
        assert_eq!(view.local_input[1].axis, [0.0; 2]);
        assert_eq!(view.local_input[2].axis, [1.0, 0.0]);
        assert!(!view.local_input[1].click);
        toggle_multi_input(false);
    }

    /// Scroll bars whose thumb is held.
    #[derive(Debug)]
    struct HeldThumb(Rc<Cell<bool>>);

    impl ViewBars for HeldThumb {
        fn collect(&mut self, _: &Tree, _: &[Layer]) {}
        fn tick(&mut self, _: &mut Tree, _: f64, _: Option<[f64; 2]>) {}
        fn hover(&mut self, _: &Tree, _: [f64; 2], _: i32) -> bool {
            false
        }
        fn dragging(&self) -> bool {
            self.0.get()
        }
        fn mouse_down(&mut self, _: &mut Tree, _: Option<[f64; 2]>) -> bool {
            false
        }
        fn mouse_up(&mut self) {
            self.0.set(false);
        }
        fn wheel(&mut self, _: &mut Tree, _: WidgetId, _: f64) -> bool {
            false
        }
        fn scroll_into_view_centre(&mut self, _: &mut Tree, _: WidgetId, _: WidgetId, _: bool) {}
        fn prepare(&mut self, _: &mut Tree, _: usize) -> bool {
            false
        }
        fn paint(&mut self, _: &Tree, _: &mut ElementList, _: usize) {}
    }

    #[test]
    fn a_release_in_the_lobby_ends_a_closed_editors_scroll_drag() {
        let mut view = MenuView::new(Default::default(), Default::default(), [1280, 720]);
        let held = Rc::new(Cell::new(true));
        view.set_parts(Box::new(HeldThumb(held.clone())), Box::new(NoRich));
        let mut release = |button| {
            let input = [MenuInput::MouseButton { button, down: false }];
            LocalKeys::default().read(&mut view, &mut Pointer::default(), &input, &mut Vec::new());
            held.get()
        };
        assert!(release(2), "the right button holds no thumb");
        assert!(!release(0));
    }

    #[test]
    fn only_the_confirm_keys_the_left_button_and_a_pad_join() {
        for key in ["LeftAlt", "LeftShift", "Tab", "F5", "Escape", "D"] {
            let mut f = LocalInput::default();
            f.press(key);
            assert!(!f.join, "{key} joined");
        }
        for key in ["Enter", "SpaceBar", "Gamepad_FaceButton_Bottom", "Gamepad_Special_Right"] {
            let mut f = LocalInput::default();
            f.press(key);
            assert!(f.join, "{key} did not join");
        }
        // A second key of the same frame keeps the join.
        let mut f = LocalInput::default();
        f.press("Enter");
        f.press("LeftShift");
        assert!(f.join);

        set_local_player_devices(vec![Some(Device::Pad(0)), Some(Device::Kbm)]);
        for (button, joins) in [(0, true), (1, false), (2, false)] {
            let mut view = MenuView::new(Default::default(), Default::default(), [1280, 720]);
            let click = [MenuInput::MouseMove { x: 640.0, y: 180.0 }, MenuInput::MouseButton { button, down: true }];
            LocalKeys::default().read(&mut view, &mut Pointer::default(), &click, &mut Vec::new());
            assert_eq!(view.local_input[1].join, joins, "button {button}");
        }
        toggle_multi_input(false);
    }
}
