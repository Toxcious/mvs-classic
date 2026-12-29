//! Keyboard, mouse and controller access to Lab Tools and its emergency reset.

mod build;
mod cursor;

use super::{FrameIn, Input, SandboxMenu, Shell};
use mvs_ui::bindings::{Bindings, PAD_BUTTONS, is_gamepad_key};
use mvs_ui::menu::MenuInput;
use mvs_ui::menu::input::{LEFT_STICK_DEAD_ZONE, RIGHT_STICK_DEAD_ZONE, mouse_button_key};

const VIEW: u32 = 1 << 8;
const MENU: u32 = 1 << 9;
const CHORD: u32 = VIEW | MENU;
const RESET_SECONDS: f64 = 0.8;
const DPAD: u32 = 0b1111 << 12;

fn direct_keys(bindings: &Bindings) -> [&'static str; 3] {
    let free = |k: &str| (0..4).all(|set| bindings.actions_of(k, set).is_empty());
    let mut spare = ["F10", "F11", "F12", "PageUp", "PageDown", "Home", "Insert"].into_iter().filter(|k| free(k));
    ["F3", "F4", "End"].map(|k| if free(k) { k } else { spare.next().unwrap_or("") })
}

#[derive(Default)]
pub(super) struct Controls {
    previous: Option<u32>,
    binding_revision: Option<u64>,
    other_keys: Vec<String>,
    other_buttons: u32,
    sticks: [f64; 4],
    dragging: bool,
    held: f64,
    repeat: f64,
    direction: Option<Input>,
    cursor: Option<[f32; 2]>,
    end: bool,
    menu_tap: bool,
    build: build::Gestures,
    pad_cursor: cursor::Cursor,
}

impl Controls {
    pub(super) fn new(sh: &Shell, menu: &mut SandboxMenu) -> Self {
        let mut controls = Self::default();
        if let Some(ui) = &sh.ui {
            controls.bind(&ui.bindings, menu);
        }
        // The pause menu can switch devices without a gameplay read. A mixed
        // keyboard/controller binding alone doesn't mean a pad is connected.
        menu.pad =
            sh.devices.main_pad().is_some() && sh.ui.as_ref().is_some_and(|ui| ui.pointer.interaction.last_type == 0);
        menu.sony = sh.devices.sony_pad(0);
        controls.cursor = sh.devices.pointer.map(|(x, y)| [x, y]);
        controls
    }

    fn bind(&mut self, bindings: &Bindings, menu: &mut SandboxMenu) {
        if self.binding_revision == Some(bindings.revision()) {
            return;
        }
        self.binding_revision = Some(bindings.revision());
        self.other_keys.clear();
        self.other_buttons = 0;
        menu.open_key.clear();
        menu.open_button = None;
        for key in bindings.lab_tools_keys() {
            if let Some(i) = PAD_BUTTONS.iter().position(|&b| b == key) {
                if menu.open_button.is_none() {
                    menu.open_button = Some(i);
                } else {
                    self.other_buttons |= 1 << i;
                }
            } else if !is_gamepad_key(key) {
                if menu.open_key.is_empty() {
                    menu.open_key = key.to_owned();
                } else {
                    self.other_keys.push(key.to_owned());
                }
            }
        }
        menu.direct_keys = direct_keys(bindings);
    }

    fn open_key(&self, menu: &SandboxMenu, key: &str) -> bool {
        !key.is_empty() && (key == menu.open_key || self.other_keys.iter().any(|k| k == key))
    }

    fn open_buttons(&self, menu: &SandboxMenu) -> u32 {
        self.other_buttons | menu.open_button.filter(|&i| i < PAD_BUTTONS.len()).map_or(0, |i| 1 << i)
    }

    pub(super) fn buttons(&self) -> u32 {
        self.previous.unwrap_or_default()
    }

    /// A menu button still held on Resume Training is not a new press.
    pub(super) fn resume_lab(&mut self, buttons: u32) {
        *self = Self { previous: Some(buttons), cursor: self.cursor, ..Self::default() };
    }

    pub(super) fn claimed(&self) -> bool {
        self.buttons() & CHORD == CHORD
    }

    /// Once the player holds past a short tap, do not step an overloaded simulation
    /// between input polls while waiting for the rest of the reset hold.
    pub(super) fn resetting(&self) -> bool {
        (0.12..RESET_SECONDS).contains(&self.held)
    }

    fn emergency(&mut self, held: bool, dt: f64) -> bool {
        let before = self.held;
        self.held = if held { before + dt } else { 0. };
        before < RESET_SECONDS && self.held >= RESET_SECONDS
    }

    pub(super) fn read(&mut self, sh: &Shell, menu: &mut SandboxMenu, raw: &FrameIn, dt: f64) -> Vec<Input> {
        if let Some(ui) = &sh.ui {
            self.bind(&ui.bindings, menu);
        }
        self.pad_cursor.speed = Some(sh.settings.ui.cursor_speed_multiplier);
        let key = menu.direct_keys[2];
        let held = |key: &str| {
            !sh.devices.lab_keyboard_reserved()
                && if sh.script.is_some() { sh.devices.key_held(key) } else { sh.window.held(key) }
        };
        let reset = !key.is_empty() && held(key);
        if menu.build.active {
            self.build.keyboard(held, &raw.menu);
        }
        self.events(menu, raw, dt, reset)
    }

    // The menu sees the main pad's raw sample, even while the gameplay input is
    // suppressed. Count a deliberate stick move once, so a held axis or its small
    // fluctuations cannot steal the hints back from a keyboard or mouse.
    fn moved_stick(&mut self, axes: [f64; 4]) -> bool {
        let mut moved = false;
        for (i, (last, now)) in self.sticks.iter_mut().zip(axes).enumerate() {
            let dead = if i < 2 { LEFT_STICK_DEAD_ZONE } else { RIGHT_STICK_DEAD_ZONE };
            if !now.is_finite() || now.abs() <= dead {
                *last = 0.;
            } else if (now - *last).abs() >= 0.08 || (i < 2 && last.abs() <= 0.5 && now.abs() > 0.5) {
                *last = now;
                moved = true;
            }
        }
        moved
    }

    fn move_pointer(&mut self, menu: &mut SandboxMenu, x: f64, y: f64) -> Option<[f32; 2]> {
        let point = [x as f32, y as f32];
        if !point.iter().all(|v| v.is_finite())
            || self.cursor == Some(point)
            || menu.pad && !self.dragging && self.cursor.is_some_and(|p| (p[0] - point[0]).hypot(p[1] - point[1]) <= 1.)
        {
            return None;
        }
        self.cursor = Some(point);
        menu.pad = false;
        Some(point)
    }

    fn events(&mut self, menu: &mut SandboxMenu, raw: &FrameIn, dt: f64, reset: bool) -> Vec<Input> {
        let mut events = Vec::new();
        let pad = raw.pad.unwrap_or_default();
        let down = pad.buttons;
        let moved = self.moved_stick(pad.axes);
        let pad_used = moved || down & !self.previous.unwrap_or_default() != 0;
        let editing = menu.open || menu.free || menu.placing;
        if editing {
            self.end = false;
        }
        if raw.pad.is_none() {
            menu.pad = false;
        }
        let old = self.previous.replace(down).unwrap_or(down);
        let mut pressed = down & !old;
        let chord = down & CHORD == CHORD;
        self.dragging &= menu.placing;
        let emergency = self.emergency(chord || reset, dt);
        // Opening the pause menu hands polling to the Lab. Wait for Menu up
        // during play so View can join the reset chord on a later poll.
        if editing || chord || emergency || raw.pad.is_none() {
            self.menu_tap = false;
        } else if pressed & MENU != 0 {
            self.menu_tap = true;
            pressed &= !MENU;
        } else if down & MENU == 0 && std::mem::take(&mut self.menu_tap) {
            pressed |= MENU;
        }
        // The chord consumes button releases. Cancel a held drag before
        // clearing its gesture, even if the player lets go before reset.
        if menu.build.active && menu.build.dragging && chord && old & CHORD != CHORD && !emergency {
            events.push(Input::Back);
        }
        if !menu.build.active || chord || emergency {
            self.build = build::Gestures::default();
            menu.build.erase_progress = 0.;
        }
        if menu.build.active || chord || emergency {
            menu.pad_cursor = None;
            self.pad_cursor = cursor::Cursor::default();
        }
        if chord || emergency {
            menu.pad = chord;
            self.end = false;
            self.dragging = false;
            if emergency {
                events.push(Input::Reset);
            }
            return events;
        }
        if menu.build.active {
            self.direction = None;
            return self.build_events(menu, raw, dt, pressed, pad_used);
        }
        for e in &raw.menu {
            // Left click still selects controls in an open editor.
            let event = match *e {
                MenuInput::MouseButton { button, down }
                    if !editing && self.open_key(menu, mouse_button_key(button)) =>
                {
                    MenuInput::Key { key: mouse_button_key(button), down, repeat: false, player: 0, keyboard: 0 }
                }
                event => event,
            };
            match event {
                MenuInput::MouseButton { down: true, .. } => menu.pad = false,
                MenuInput::Wheel { notches } if notches.is_finite() && notches != 0. => menu.pad = false,
                MenuInput::Key { key, down: true, repeat: false, .. } => menu.pad = is_gamepad_key(key),
                MenuInput::Char(c) if menu.typing.is_some() && !c.is_control() => menu.pad = false,
                _ => {}
            }
            match event {
                MenuInput::Key { key, down: false, .. } if key == menu.direct_keys[2] => {
                    if std::mem::take(&mut self.end) && !editing {
                        events.push(Input::Refill);
                    }
                }
                MenuInput::Key { key, down: true, repeat, .. } => {
                    if let Some(ev) = self.key(menu, key, repeat) {
                        events.push(ev);
                    }
                }
                MenuInput::Char(c) if editing && !c.is_control() => events.push(Input::Text(c)),
                MenuInput::MouseMove { x, y } => {
                    if let Some(point) = self.move_pointer(menu, x, y)
                        && editing
                    {
                        // Keep the latest pointer before a click, even at very high polling rates.
                        if matches!(events.last(), Some(Input::Pointer(_))) {
                            events.pop();
                        }
                        events.push(Input::Pointer(point));
                    }
                }
                MenuInput::MouseButton { button, down: true }
                    if editing && button > 0 && self.open_key(menu, mouse_button_key(button)) =>
                {
                    events.push(Input::Toggle);
                }
                MenuInput::MouseButton { button: 0, down: true } if editing => {
                    if let Some(p) = self.cursor {
                        // Mark the release position so the player can drag the preview first.
                        self.dragging = menu.placing;
                        events.push(if self.dragging { Input::Pointer(p) } else { Input::Click(p) });
                    }
                }
                MenuInput::MouseButton { button: 0, down: false } if std::mem::take(&mut self.dragging) => {
                    if let Some(p) = self.cursor {
                        events.push(Input::Click(p));
                    }
                }
                MenuInput::MouseButton { button: 0, down: false } if menu.open && !menu.placing => {
                    events.push(Input::Release)
                }
                MenuInput::MouseButton { button: 2, down: true } if editing => events.push(Input::Back),
                MenuInput::Wheel { notches } if !editing && notches.is_finite() && notches != 0. => {
                    let key = if notches > 0. { "MouseScrollUp" } else { "MouseScrollDown" };
                    if self.open_key(menu, key) {
                        events.push(Input::Toggle);
                    }
                }
                MenuInput::Wheel { notches } if menu.open && !menu.placing && notches.is_finite() => {
                    // Retain fractional notches from touchpads and high-resolution wheels.
                    let delta = (notches as f32) * 60.;
                    if let Some(Input::Scroll(previous)) = events.last_mut() {
                        *previous += delta;
                    } else {
                        events.push(Input::Scroll(delta));
                    }
                }
                _ => {}
            }
        }
        // Focus loss can drop a key-up. Never refill on a later stray release.
        self.end &= reset;
        if pad_used {
            menu.pad = true;
        }
        self.pad_cursor.update(menu, pressed, down, pad.axes, dt, &mut events);
        if !editing && pressed & self.open_buttons(menu) != 0 {
            events.push(Input::Toggle);
        } else if pressed & MENU != 0 {
            events.push(Input::Back);
        } else if editing && menu.pad {
            self.pad(menu, pressed, down, pad.axes, dt, &mut events);
        } else {
            self.direction = None;
        }
        events
    }

    fn key(&mut self, menu: &SandboxMenu, key: &str, repeat: bool) -> Option<Input> {
        let editing = menu.open || menu.free || menu.placing;
        if !repeat && key == "Escape" {
            return Some(Input::Back);
        }
        if !editing {
            if repeat {
                return None;
            }
            if self.open_key(menu, key) {
                return Some(Input::Toggle);
            }
            return match menu.direct_keys.iter().position(|&k| !k.is_empty() && k == key)? {
                0 => Some(Input::Freeze),
                1 => Some(Input::Spawn),
                _ => {
                    self.end = true;
                    None
                }
            };
        }
        Some(match key {
            "Up" => Input::Up,
            "Down" => Input::Down,
            "Left" => Input::Left,
            "Right" => Input::Right,
            "BackSpace" => Input::Delete,
            "Enter" if !repeat => Input::Accept,
            "SpaceBar" if !repeat && menu.typing.is_none() => Input::Accept,
            "Q" | "PageUp" if !repeat => Input::Previous,
            "E" | "Tab" | "PageDown" if !repeat => Input::Next,
            // A rebind must leave the editor's own navigation and text input usable.
            _ if !repeat
                && self.open_key(menu, key)
                && (menu.typing.is_none() || key.strip_prefix('F').is_some_and(|s| s.parse::<u8>().is_ok())) =>
            {
                Input::Toggle
            }
            _ => return None,
        })
    }

    fn pad(&mut self, menu: &mut SandboxMenu, pressed: u32, down: u32, axes: [f64; 4], dt: f64, out: &mut Vec<Input>) {
        if pressed & 2 != 0 {
            out.push(Input::Back);
        } else if pressed & 1 != 0 {
            if menu.pad_cursor.is_none() {
                out.push(Input::Accept);
            }
        } else if pressed & (1 << 4) != 0 {
            out.push(Input::Previous);
        } else if menu.placing && pressed & 4 != 0 {
            out.push(Input::Delete);
        } else if pressed & (1 << 5) != 0 {
            out.push(Input::Next);
        } else if menu.open && !menu.placing && pressed & (3 << 6) != 0 {
            // The drivers already threshold L2/R2. Use their rising edges once per squeeze.
            let delta = i32::from(pressed & (1 << 7) != 0) - i32::from(pressed & (1 << 6) != 0);
            if delta != 0 {
                out.push(Input::Subtab(delta));
            }
            return;
        } else if pressed & self.open_buttons(menu) & !DPAD != 0 {
            // D-pad directions, like the menu buttons above, keep their navigation roles.
            out.push(Input::Toggle);
            return;
        }
        let [mut x, mut y, ..] = axes;
        if menu.open && !menu.placing && !menu.free {
            x = 0.;
            y = 0.;
        }
        if menu.placing && (x.abs() > 0.25 || y.abs() > 0.25) {
            menu.pad = true;
            let [u, v] = menu.placement;
            menu.placement = [(u + (x * dt * 0.55) as f32).clamp(0., 1.), (v + (y * dt * 0.85) as f32).clamp(0., 1.)];
            x = 0.;
            y = 0.;
        }
        let axis = if down & (1 << 12) != 0 || y < -0.5 {
            Some(Input::Up)
        } else if down & (1 << 13) != 0 || y > 0.5 {
            Some(Input::Down)
        } else if down & (1 << 14) != 0 || x < -0.5 {
            Some(Input::Left)
        } else if down & (1 << 15) != 0 || x > 0.5 {
            Some(Input::Right)
        } else {
            None
        };
        self.repeat -= dt;
        if let Some(dir) = axis
            && (axis != self.direction || self.repeat <= 0.)
        {
            self.repeat = if axis == self.direction { 0.08 } else { 0.3 };
            out.push(dir);
        }
        self.direction = axis;
        let vertical = axes[3];
        if axis.is_none()
            && pressed == 0
            && menu.open
            && !menu.placing
            && vertical.is_finite()
            && vertical.abs() > RIGHT_STICK_DEAD_ZONE
        {
            let speed = (vertical.abs().min(1.) - RIGHT_STICK_DEAD_ZONE) / (1. - RIGHT_STICK_DEAD_ZONE);
            out.push(Input::Scroll((-vertical.signum() * speed * 1000. * dt.clamp(0., 0.1)) as f32));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_preserves_fractional_input_and_never_acts_as_navigation() {
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        menu.open = true;
        let mut raw = FrameIn {
            menu: vec![MenuInput::Wheel { notches: -0.25 }, MenuInput::MouseButton { button: 0, down: false }],
            ..Default::default()
        };
        assert_eq!(c.events(&mut menu, &raw, 0.016, false), [Input::Scroll(-15.), Input::Release]);
        raw.menu.clear();
        raw.pad = Some(mvs_ui::menu::input::MenuPad { axes: [0., 0., 0., 1.], ..Default::default() });
        assert_eq!(c.events(&mut menu, &raw, 0.016, false), [Input::Scroll(-16.)]);
        menu.placing = true;
        assert!(c.events(&mut menu, &raw, 0.016, false).is_empty());
    }
    #[test]
    fn hints_follow_combat_controls_even_when_the_editor_is_closed() {
        use mvs_ui::menu::input::MenuPad;
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        let mut raw = FrameIn::default();
        c.events(&mut menu, &raw, 0.016, false);
        assert!(!menu.pad);
        // Connecting after startup and staying in a dead zone aren't input.
        raw.pad = Some(MenuPad { axes: [0.18, -0.13, 0.2, 0.22], ..Default::default() });
        c.events(&mut menu, &raw, 0.016, false);
        assert!(!menu.pad);
        for button in [0, 2, 4, 5, 6, 8, 9, 10, 12, 15] {
            raw.pad = Some(MenuPad { buttons: 1 << button, ..Default::default() });
            c.events(&mut menu, &raw, 0.016, false);
            assert!(menu.pad, "button {button}");
            raw.pad = Some(MenuPad::default());
            c.events(&mut menu, &raw, 0.016, false);
            raw.menu.push(MenuInput::Key { key: "A", down: true, repeat: false, player: 0, keyboard: 0 });
            c.events(&mut menu, &raw, 0.016, false);
            assert!(!menu.pad);
            raw.menu.clear();
        }
        for axis in 0..4 {
            let mut pad = MenuPad::default();
            pad.axes[axis] = -0.8;
            raw.pad = Some(pad);
            c.events(&mut menu, &raw, 0.016, false);
            assert!(menu.pad, "axis {axis}");
            raw.menu.push(MenuInput::MouseButton { button: 0, down: true });
            c.events(&mut menu, &raw, 0.016, false);
            raw.menu.clear();
            c.events(&mut menu, &raw, 0.016, false);
            assert!(!menu.pad, "a held stick must not count as a new interaction");
        }
        raw.pad = Some(MenuPad { buttons: CHORD, ..Default::default() });
        c.events(&mut menu, &raw, 0.016, false);
        assert!(menu.pad);
        assert!(c.events(&mut menu, &FrameIn::default(), 0.016, false).is_empty());
        assert!(!menu.pad);
    }

    #[test]
    fn connecting_the_first_pad_after_a_keyboard_start_reaches_the_open_editor() {
        use crate::input::{DeviceKind, Devices, pad::PadState};
        use mvs_ui::menu::input::MenuPad;
        let mut devices = Devices::new(Bindings::new(&Default::default()), &[(0, DeviceKind::KbmPad0, 0)]);
        devices.script_pads(None);
        devices.poll();
        assert_eq!(devices.main_pad(), None);
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        menu.open = true;
        let mut raw = FrameIn::default();
        c.events(&mut menu, &raw, 0.016, false);
        assert!(!menu.pad);
        devices.script_pads(Some(PadState::of_page([0., -1., 0., 0.], 0)));
        devices.poll();
        devices.resume_sandbox();
        devices.poll();
        let slot = devices.main_pad().unwrap();
        let p = devices.pads_mut().state[slot].unwrap();
        raw.pad = Some(MenuPad { axes: [p.lx, -p.ly, p.rx, -p.ry], buttons: u32::from(p.buttons) });
        assert!(matches!(c.events(&mut menu, &raw, 0.016, false).as_slice(), [Input::Pointer([_, y])] if *y < 450.));
        assert!(menu.pad);
        assert_eq!(devices.device(0).unwrap().read().y, 0., "menu navigation leaves the fighter still");
    }

    #[test]
    fn left_stick_points_and_clicks_until_dpad_navigation_resumes() {
        let mut c = Controls::default();
        c.resume_lab(0);
        let mut menu = SandboxMenu::default();
        menu.open = true;
        let mut frame = buttons(0);
        frame.pad.as_mut().unwrap().axes[0] = 1.;
        let first = c.events(&mut menu, &frame, 0.016, false);
        let pos = menu.pad_cursor.unwrap();
        assert_eq!(first, [Input::Pointer(pos)]);
        assert!(pos[0] > menu.size[0] * 0.5);
        assert_eq!(c.events(&mut menu, &buttons(1), 0.016, false), [Input::Click(pos)]);
        frame.pad.as_mut().unwrap().buttons = 1;
        assert!(matches!(c.events(&mut menu, &frame, 0.016, false).as_slice(), [Input::Pointer(_)]));
        assert_eq!(c.events(&mut menu, &buttons(0), 0.016, false), [Input::Release]);
        frame.pad.as_mut().unwrap().buttons = 0;
        frame.pad.as_mut().unwrap().axes = [0., 0., 0., 1.];
        assert_eq!(c.events(&mut menu, &frame, 0.016, false), [Input::Scroll(-16.)]);
        assert!(menu.pad_cursor.is_some());
        assert_eq!(c.events(&mut menu, &buttons(1 << 13), 0.016, false), [Input::Down]);
        assert!(menu.pad_cursor.is_none());
        assert_eq!(c.events(&mut menu, &buttons(1), 0.016, false), [Input::Accept]);
    }

    #[test]
    fn idle_mouse_does_not_replace_pad_hints_or_steal_focus() {
        use mvs_ui::menu::input::MenuPad;
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        menu.open = true;
        let mut raw = FrameIn { menu: vec![MenuInput::MouseMove { x: 120., y: 80. }], ..Default::default() };
        c.events(&mut menu, &raw, 0.016, false);
        raw.pad = Some(MenuPad { buttons: 1 << 5, ..Default::default() });
        assert_eq!(c.events(&mut menu, &raw, 0.016, false), [Input::Next]);
        raw.pad = Some(MenuPad::default());
        assert!(c.events(&mut menu, &raw, 0.016, false).is_empty());
        assert!(menu.pad);
        raw.menu[0] = MenuInput::MouseMove { x: 121., y: 80. };
        assert!(c.events(&mut menu, &raw, 0.016, false).is_empty());
        assert!(menu.pad);
        raw.menu[0] = MenuInput::MouseMove { x: 125., y: 80. };
        assert_eq!(c.events(&mut menu, &raw, 0.016, false), [Input::Pointer([125., 80.])]);
        assert!(!menu.pad);
    }

    #[test]
    fn opener_follows_both_lab_tools_slots_after_a_rebind() {
        let mut b = Bindings::new(&Default::default());
        let mut menu = SandboxMenu::default();
        let mut c = Controls::default();
        c.bind(&b, &mut menu);
        assert_eq!(menu.open_button, Some(11));
        assert_eq!(menu.open_key, "F1");
        assert_eq!(c.key(&menu, "F2", false), None);
        b.remove_action_mapping("Lab Tools-P0", "F1");
        b.remove_action_mapping("Lab Tools-P0", PAD_BUTTONS[11]);
        b.add_action_mapping("Lab Tools-P0", "F4");
        b.add_action_mapping("Lab Tools-P0", "K");
        b.add_action_mapping("Lab Tools-P0", PAD_BUTTONS[10]);
        b.add_action_mapping("Lab Tools-P0", PAD_BUTTONS[3]);
        c.bind(&b, &mut menu);
        assert_eq!(menu.open_button, Some(10));
        assert_eq!(menu.open_key, "F4");
        assert!(!menu.direct_keys.contains(&"F4"));
        menu.open = true;
        assert_eq!(c.key(&menu, "F4", false), Some(Input::Toggle));
        assert_eq!(c.key(&menu, "K", false), Some(Input::Toggle));
        assert_eq!(c.key(&menu, "F1", false), None);
        menu.open = false;
        let mut buttons = |buttons| {
            let frame = FrameIn {
                pad: Some(mvs_ui::menu::input::MenuPad { buttons, ..Default::default() }),
                ..Default::default()
            };
            c.events(&mut menu, &frame, 0.016, false)
        };
        for down in [0, VIEW, 0, VIEW | (1 << 2), 0, 1 << 11, 0] {
            assert!(buttons(down).is_empty());
        }
        for open in [1 << 10, 1 << 3] {
            assert_eq!(buttons(open), [Input::Toggle]);
            assert!(buttons(open).is_empty());
            assert!(buttons(0).is_empty());
        }
    }

    #[test]
    fn a_rebound_mouse_button_opens_immediately_without_selecting_a_menu_row() {
        let mut menu = SandboxMenu::default();
        let mut c = Controls::default();
        let mut b = Bindings::new(&Default::default());
        b.add_action_mapping("Lab Tools-P0", "ThumbMouseButton");
        c.bind(&b, &mut menu);
        let frame = |down| FrameIn { menu: vec![MenuInput::MouseButton { button: 3, down }], ..Default::default() };
        assert_eq!(c.events(&mut menu, &frame(true), 0.016, false), [Input::Toggle]);
        menu.open = true;
        assert!(c.events(&mut menu, &FrameIn::default(), 0.26, false).is_empty());
        assert!(c.events(&mut menu, &frame(false), 0.4, false).is_empty());
        assert_eq!(c.events(&mut menu, &frame(true), 0.016, false), [Input::Toggle]);
    }

    #[test]
    fn wheel_binding_opens_the_editor_then_scrolls_the_page() {
        let mut menu = SandboxMenu::default();
        let mut c = Controls::default();
        let mut b = Bindings::new(&Default::default());
        b.add_action_mapping("Lab Tools-P0", "MouseScrollDown");
        c.bind(&b, &mut menu);
        let wheel = |notches| FrameIn { menu: vec![MenuInput::Wheel { notches }], ..Default::default() };
        assert!(c.events(&mut menu, &wheel(1.), 0.016, false).is_empty());
        assert_eq!(c.events(&mut menu, &wheel(-0.5), 0.016, false), [Input::Toggle]);
        menu.open = true;
        assert_eq!(c.events(&mut menu, &wheel(-0.5), 0.016, false), [Input::Scroll(-30.)]);
    }

    #[test]
    fn rebinding_lab_tools_to_confirm_preserves_menu_navigation() {
        let mut menu = SandboxMenu::default();
        let mut c = Controls::default();
        let mut b = Bindings::new(&Default::default());
        b.add_action_mapping("Lab Tools-P0", PAD_BUTTONS[0]);
        b.add_action_mapping("Lab Tools-P0", "Enter");
        c.bind(&b, &mut menu);
        menu.open = true;
        assert_eq!(c.key(&menu, "Enter", false), Some(Input::Accept));
        for (down, event) in [(1, Input::Accept), (1 << 11, Input::Toggle)] {
            c.previous = Some(0);
            let frame = FrameIn {
                pad: Some(mvs_ui::menu::input::MenuPad { buttons: down, ..Default::default() }),
                ..Default::default()
            };
            assert_eq!(c.events(&mut menu, &frame, 0.016, false), [event]);
        }
    }

    #[test]
    fn direct_keys_follow_free_bindings() {
        let mut b = Bindings::new(&Default::default());
        let defaults = direct_keys(&b);
        assert_eq!(defaults, ["F3", "F4", "End"]);
        b.add_action_mapping("Attack-P0", "F3");
        b.add_action_mapping("Special-P0", "End");
        b.add_action_mapping("Jump-P0", "Home");
        let found = direct_keys(&b);
        assert!(!found.contains(&"F3"));
        assert_ne!(found[2], "End");
        assert_eq!(found[1], defaults[1]);
        let mut menu = SandboxMenu::default();
        menu.direct_keys = found;
        let mut controls = Controls::default();
        assert_eq!(controls.key(&menu, "F5", false), None);
        assert_eq!(controls.key(&menu, "End", false), None);
        assert_eq!(controls.key(&menu, "Home", false), None);
        assert!(!controls.end);
        assert_eq!(controls.key(&menu, found[2], false), None);
        assert!(controls.end);
    }

    #[test]
    fn escape_and_start_go_back_while_the_lab_tools_binding_toggles_the_editor() {
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        for open in [true, false] {
            menu.open = open;
            assert_eq!(c.key(&menu, "Escape", false), Some(Input::Back));
            let start = FrameIn {
                pad: Some(mvs_ui::menu::input::MenuPad { buttons: MENU, ..Default::default() }),
                ..Default::default()
            };
            c.resume_lab(0);
            if open {
                assert_eq!(c.events(&mut menu, &start, 0.016, false), [Input::Back]);
            } else {
                assert!(c.events(&mut menu, &start, 0.016, false).is_empty());
                assert_eq!(c.events(&mut menu, &buttons(0), 0.016, false), [Input::Back]);
            }
            c.resume_lab(MENU);
            assert!(c.events(&mut menu, &start, 0.016, false).is_empty());
            assert!(c.events(&mut menu, &buttons(0), 0.016, false).is_empty());
        }
    }

    #[test]
    fn placement_confirms_only_after_a_drag() {
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        menu.open = true;
        menu.placing = true;
        let button = |down| MenuInput::MouseButton { button: 0, down };
        // Release of the menu's Place click must not spawn a batch.
        let mut raw = FrameIn {
            menu: vec![button(false), MenuInput::MouseMove { x: 4., y: 7. }, button(true)],
            ..Default::default()
        };
        let before = c.events(&mut menu, &raw, 0.016, false);
        assert!(before.iter().all(|e| matches!(e, Input::Pointer(_))));
        raw.menu = vec![MenuInput::MouseMove { x: 38., y: 19. }, button(false)];
        assert_eq!(c.events(&mut menu, &raw, 0.016, false), [Input::Pointer([38., 19.]), Input::Click([38., 19.])]);
    }

    fn key_event(key: &'static str, down: bool) -> MenuInput {
        MenuInput::Key { key, down, repeat: false, player: 0, keyboard: 0 }
    }

    fn keys(inputs: &[(&'static str, bool)]) -> FrameIn {
        FrameIn { menu: inputs.iter().map(|&(key, down)| key_event(key, down)).collect(), ..Default::default() }
    }

    fn buttons(buttons: u32) -> FrameIn {
        FrameIn { pad: Some(mvs_ui::menu::input::MenuPad { buttons, ..Default::default() }), ..Default::default() }
    }

    #[test]
    fn triggers_cycle_subtabs_once_per_squeeze_and_bumpers_still_switch_pages() {
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        menu.open = true;
        c.resume_lab(0);
        let mut press = |menu: &mut SandboxMenu, mask| c.events(menu, &buttons(mask), 0.016, false);
        for (button, expected) in
            [(4, Input::Previous), (5, Input::Next), (6, Input::Subtab(-1)), (7, Input::Subtab(1))]
        {
            for _ in 0..2 {
                assert_eq!(press(&mut menu, 1 << button), [expected]);
                assert!(press(&mut menu, 1 << button).is_empty());
                assert!(press(&mut menu, 0).is_empty());
            }
        }
        assert!(press(&mut menu, 3 << 6).is_empty());
        assert!(press(&mut menu, 0).is_empty());
        menu.placing = true;
        assert!(press(&mut menu, 1 << 6).is_empty());
        menu.placing = false;
        menu.open = false;
        menu.free = true;
        assert!(press(&mut menu, 1 << 7).is_empty());
    }

    #[test]
    fn tools_toggle_once_on_press_even_when_held() {
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        let repeat = FrameIn {
            menu: vec![MenuInput::Key { key: "F1", down: true, repeat: true, player: 0, keyboard: 0 }],
            ..Default::default()
        };
        let r3 = 1 << 11;
        for open in [true, false] {
            menu.open = open;
            assert_eq!(c.events(&mut menu, &keys(&[("F1", true)]), 0.016, false), [Input::Toggle]);
            menu.open = !open;
            assert!(c.events(&mut menu, &repeat, 0.5, false).is_empty());
            assert!(c.events(&mut menu, &keys(&[("F1", false)]), 0.016, false).is_empty());
            assert_eq!(c.events(&mut menu, &buttons(r3), 0.016, false), [Input::Toggle]);
            menu.open = open;
            assert!(c.events(&mut menu, &buttons(r3), 0.5, false).is_empty());
            assert!(c.events(&mut menu, &buttons(0), 0.016, false).is_empty());
        }
    }

    #[test]
    fn build_only_finishes_a_press_that_began_on_stage() {
        use mvs_ui::menu::screens::sandbox::BuildInput as Build;
        let mut c = Controls::default();
        c.resume_lab(1);
        let mut menu = SandboxMenu::default();
        menu.open = true;
        menu.build.active = true;
        let mut frame = buttons(0);
        frame.menu = vec![key_event("Enter", false), MenuInput::MouseButton { button: 0, down: false }];
        assert!(c.events(&mut menu, &frame, 0.016, false).is_empty());
        assert_eq!(c.events(&mut menu, &buttons(1), 0.016, false), [Input::Build(Build::Press)]);
        assert!(menu.pad);
        assert!(c.events(&mut menu, &buttons(1), 0.016, false).is_empty());
        assert_eq!(c.events(&mut menu, &buttons(0), 0.016, false), [Input::Build(Build::Release)]);
        assert_eq!(c.events(&mut menu, &buttons(1), 0.016, false), [Input::Build(Build::Press)]);
        menu.build.dragging = true;
        assert_eq!(c.events(&mut menu, &buttons(CHORD | 1), 0.016, false), [Input::Back]);
        menu.build.dragging = false;
        assert!(c.events(&mut menu, &buttons(0), 0.016, false).is_empty());
        frame.menu = vec![
            MenuInput::MouseMove { x: 10., y: 3. },
            MenuInput::MouseButton { button: 0, down: true },
            MenuInput::MouseMove { x: 20., y: 6. },
            MenuInput::MouseMove { x: 30., y: 9. },
            MenuInput::MouseButton { button: 0, down: false },
        ];
        assert_eq!(
            c.events(&mut menu, &frame, 0.016, false),
            [
                Input::Build(Build::Pointer([10., 3.])),
                Input::Build(Build::Press),
                Input::Build(Build::Pointer([30., 9.])),
                Input::Build(Build::Release),
            ]
        );
        assert!(!menu.pad);
        assert_eq!(
            c.events(&mut menu, &keys(&[("Enter", true), ("Enter", false)]), 0.016, false),
            [Input::Build(Build::Press), Input::Build(Build::Release)]
        );
    }

    #[test]
    fn build_tap_resizes_and_a_hold_erases_once() {
        use mvs_ui::menu::screens::sandbox::BuildInput as Build;
        let mut c = Controls::default();
        c.resume_lab(0);
        let mut menu = SandboxMenu::default();
        menu.open = true;
        menu.build.active = true;
        let mut press = |menu: &mut SandboxMenu, mask, dt| c.events(menu, &buttons(mask), dt, false);
        assert!(press(&mut menu, 4, 0.016).is_empty());
        assert_eq!(press(&mut menu, 0, 0.016), [Input::Build(Build::Resize)]);
        assert!(press(&mut menu, 4, 1.).is_empty());
        assert!(press(&mut menu, 4, 0.3).is_empty());
        assert_eq!(menu.build.erase_progress, 0.5);
        assert_eq!(press(&mut menu, 4, 0.31), [Input::Build(Build::Delete)]);
        assert!(press(&mut menu, 4, 0.61).is_empty());
        assert!(press(&mut menu, 0, 0.016).is_empty());
        assert_eq!(menu.build.erase_progress, 0.);
        assert!(press(&mut menu, 4, 0.016).is_empty());
        assert_eq!(press(&mut menu, 6, 0.016), [Input::Back]);
        assert!(press(&mut menu, 0, 0.016).is_empty());
    }

    #[test]
    fn build_owns_the_sticks_shoulders_and_edit_keys() {
        use mvs_ui::menu::screens::sandbox::BuildInput as Build;
        let mut c = Controls::default();
        c.resume_lab(0);
        let mut menu = SandboxMenu::default();
        menu.open = true;
        menu.build.active = true;
        for (button, action) in [
            (3, Build::Duplicate),
            (4, Build::Cycle),
            (5, Build::Rotate),
            (6, Build::Undo),
            (7, Build::Redo),
            (10, Build::Snap),
            (12, Build::Nudge([0, -1])),
        ] {
            assert_eq!(c.events(&mut menu, &buttons(1 << button), 0.016, false), [Input::Build(action)]);
            assert!(c.events(&mut menu, &buttons(0), 0.016, false).is_empty());
        }
        let mut frame = buttons(0);
        frame.pad.as_mut().unwrap().axes = [1., 0., 0., -1.];
        assert!(matches!(c.events(&mut menu, &frame, 0.016, false).as_slice(),
              [Input::Build(Build::Move([x,_])), Input::Build(Build::Pan([_,y]))] if *x > 0. && *y < 0.));
        frame.pad.as_mut().unwrap().buttons = VIEW;
        assert!(
            matches!(c.events(&mut menu, &frame, 0.016, false).last(), Some(Input::Build(Build::Zoom(v))) if *v > 0.)
        );
        let chord =
            keys(&[("LeftControl", true), ("D", true), ("Z", true), ("Y", true), ("LeftControl", false), ("X", true)]);
        assert_eq!(
            c.events(&mut menu, &chord, 0.016, false),
            [
                Input::Build(Build::Duplicate),
                Input::Build(Build::Undo),
                Input::Build(Build::Redo),
                Input::Build(Build::Resize)
            ]
        );
        assert_eq!(c.events(&mut menu, &keys(&[("Escape", true)]), 0.016, false), [Input::Back]);
        assert_eq!(c.events(&mut menu, &buttons(1 << 11), 0.016, false), [Input::Toggle]);
        assert_eq!(c.events(&mut menu, &buttons(CHORD), RESET_SECONDS, false), [Input::Reset]);
    }

    #[test]
    fn build_controls_take_priority_over_an_overlapping_opener() {
        use mvs_ui::menu::screens::sandbox::BuildInput as Build;
        let mut c = Controls::default();
        c.resume_lab(0);
        let mut menu = SandboxMenu::default();
        let mut b = Bindings::new(&Default::default());
        b.add_action_mapping("Lab Tools-P0", "R");
        b.add_action_mapping("Lab Tools-P0", PAD_BUTTONS[5]);
        c.bind(&b, &mut menu);
        let r = keys(&[("R", true)]);
        let rb = buttons(1 << 5);
        assert_eq!(c.events(&mut menu, &r, 0.016, false), [Input::Toggle]);
        assert_eq!(c.events(&mut menu, &rb, 0.016, false), [Input::Toggle]);
        menu.open = true;
        menu.build.active = true;
        assert_eq!(c.events(&mut menu, &r, 0.016, false), [Input::Build(Build::Rotate)]);
        assert_eq!(c.events(&mut menu, &rb, 0.016, false), [Input::Build(Build::Rotate)]);
        c.events(&mut menu, &buttons(0), 0.016, false);
        menu.build.picker = Some(menu.build.kind);
        assert!(c.events(&mut menu, &rb, 0.016, false).is_empty());
        assert_ne!(menu.build.picker, Some(menu.build.kind));
    }

    #[test]
    fn build_picker_consumes_confirmation_and_leaves_zoom_alone() {
        use mvs_sim::sandbox::build::Kind;
        use mvs_ui::menu::screens::sandbox::BuildInput as Build;
        let mut c = Controls::default();
        c.resume_lab(0);
        let mut menu = SandboxMenu::default();
        menu.open = true;
        menu.build.active = true;
        let mut zoom = buttons(VIEW);
        zoom.pad.as_mut().unwrap().axes[3] = 1.;
        assert!(matches!(c.events(&mut menu, &zoom, 0.016, false).as_slice(), [Input::Build(Build::Zoom(_))]));
        assert!(c.events(&mut menu, &buttons(0), 0.016, false).is_empty());
        assert_eq!(menu.build.picker, None);
        for button in [VIEW, 0, 1 << 15, 0] {
            assert!(c.events(&mut menu, &buttons(button), 0.016, false).is_empty());
        }
        assert_eq!(menu.build.picker, Some(Kind::Portal));
        assert_eq!(c.events(&mut menu, &buttons(1), 0.016, false), [Input::Build(Build::Choose(Kind::Portal))]);
        assert!(c.events(&mut menu, &buttons(0), 0.016, false).is_empty());
        assert_eq!(menu.build.picker, None);
        assert!(c.events(&mut menu, &keys(&[("Tab", true)]), 0.016, false).is_empty());
        let mut click = FrameIn {
            menu: vec![
                MenuInput::MouseMove { x: 1330., y: 750. },
                MenuInput::MouseButton { button: 0, down: true },
                MenuInput::MouseButton { button: 0, down: false },
            ],
            ..Default::default()
        };
        assert!(c.events(&mut menu, &click, 0.016, false).is_empty());
        assert_eq!(menu.build.picker, Some(Kind::ShieldPlatform));
        click.menu[0] = MenuInput::MouseMove { x: 1210., y: 750. };
        assert_eq!(c.events(&mut menu, &click, 0.016, false), [Input::Build(Build::Choose(Kind::Tunnel))]);
        assert_eq!(menu.build.picker, None);
    }

    #[test]
    fn emergency_reset_suppresses_the_tap_action() {
        let mut c = Controls::default();
        let mut menu = SandboxMenu::default();
        let press = keys(&[("End", true)]);
        let release = keys(&[("End", false)]);
        assert!(c.events(&mut menu, &press, 0.016, true).is_empty());
        assert_eq!(c.events(&mut menu, &release, 0.016, false), [Input::Refill]);
        assert!(c.events(&mut menu, &press, 0.016, true).is_empty());
        assert_eq!(c.events(&mut menu, &FrameIn::default(), RESET_SECONDS, true), [Input::Reset]);
        assert!(c.events(&mut menu, &release, 0.016, false).is_empty());
        assert_eq!(c.events(&mut menu, &buttons(CHORD), RESET_SECONDS, false), [Input::Reset]);
    }

    #[test]
    fn reset_chord_accepts_either_button_first_without_pausing() {
        for first in [MENU, VIEW] {
            let mut c = Controls::default();
            let mut menu = SandboxMenu::default();
            c.resume_lab(0);
            assert!(c.events(&mut menu, &buttons(first), 0.016, false).is_empty());
            assert_eq!(c.events(&mut menu, &buttons(CHORD), RESET_SECONDS, false), [Input::Reset]);
            assert!(c.events(&mut menu, &buttons(MENU), 0.016, false).is_empty());
            assert!(c.events(&mut menu, &buttons(0), 0.016, false).is_empty());
        }
    }

    #[test]
    fn emergency_fires_once_per_hold() {
        let mut c = Controls::default();
        for _ in 0..2 {
            assert!(!c.emergency(true, 0.05));
            assert!(!c.resetting());
            assert!(!c.emergency(true, 0.2));
            assert!(c.resetting());
            assert!(c.emergency(true, 0.6));
            assert!(!c.resetting());
            assert!(!c.emergency(true, 0.6));
            assert!(!c.emergency(false, 0.1));
        }
    }
}
