//! Build owns the stage while it is active. Only release a gesture begun here.
use super::{Controls, FrameIn, Input, MENU, SandboxMenu, VIEW};
use mvs_ui::menu::MenuInput;
use mvs_ui::menu::input::{LEFT_STICK_DEAD_ZONE, RIGHT_STICK_DEAD_ZONE, mouse_button_key};
use mvs_ui::menu::screens::sandbox::{BuildInput as Build, BuildView};

const ERASE_SECONDS: f64 = 0.6;

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Mouse,
    Enter,
    Pad,
}

#[derive(Default)]
pub(super) struct Gestures {
    drawing: Option<Source>,
    view_tap: bool,
    erase: Option<f64>,
    wheel: f64,
    ctrl: [bool; 2],
    pan: [i32; 2],
    nudge: [i32; 2],
    repeat: f64,
    duplicate: bool,
}

impl Gestures {
    pub(super) fn keyboard(&mut self, held: impl Fn(&str) -> bool, events: &[MenuInput]) {
        // The held snapshot is the state *after* this poll. Replay modifier edges in order
        // so Ctrl+Z followed by Ctrl-up in the same frame still undoes.
        for (i, name) in ["LeftControl", "RightControl"].into_iter().enumerate() {
            if !events.iter().any(|e| matches!(e, MenuInput::Key { key, .. } if *key == name)) {
                self.ctrl[i] = held(name);
            }
        }
        self.duplicate &= held("D");
        self.pan = [
            i32::from(held("D") && !self.duplicate) - i32::from(held("A")),
            i32::from(held("S")) - i32::from(held("W")),
        ];
    }

    fn draw(&mut self, source: Source, down: bool, out: &mut Vec<Input>) {
        if down && self.drawing.is_none() {
            self.drawing = Some(source);
            out.push(Input::Build(Build::Press));
        } else if !down && self.drawing == Some(source) {
            self.drawing = None;
            out.push(Input::Build(Build::Release));
        }
    }

    /// Only a fresh press unused by Build may toggle the editor.
    fn key(&mut self, key: &str, down: bool, repeat: bool, out: &mut Vec<Input>) -> bool {
        match key {
            "LeftControl" => self.ctrl[0] = down,
            "RightControl" => self.ctrl[1] = down,
            "Enter" if !repeat => self.draw(Source::Enter, down, out),
            _ if !down => {}
            _ => {
                let ctrl = self.ctrl.contains(&true);
                out.push(Input::Build(match key {
                    "Up" => Build::Nudge([0, -1]),
                    "Down" => Build::Nudge([0, 1]),
                    "Left" => Build::Nudge([-1, 0]),
                    "Right" => Build::Nudge([1, 0]),
                    "Equals" | "Add" => Build::Zoom(1.),
                    "Hyphen" | "Subtract" => Build::Zoom(-1.),
                    _ if repeat => return true,
                    "R" => Build::Rotate,
                    "Delete" => Build::Delete,
                    "G" => Build::Snap,
                    "X" => Build::Resize,
                    "Z" if ctrl => Build::Undo,
                    "Y" if ctrl => Build::Redo,
                    "D" if ctrl => {
                        self.duplicate = true;
                        Build::Duplicate
                    }
                    // Panning and picking are handled separately.
                    "W" | "A" | "S" | "D" | "Tab" | "Q" | "E" => return true,
                    _ => return false,
                }));
            }
        }
        true
    }

    fn resize(&mut self, pressed: u32, down: u32, dt: f64, menu: &mut SandboxMenu, out: &mut Vec<Input>) {
        if pressed & 4 != 0 {
            // A long frame before the press cannot count toward erasing a piece.
            self.erase = Some(0.);
            menu.build.erase_progress = 0.;
            return;
        }
        let Some(elapsed) = &mut self.erase else { return };
        if down & 4 == 0 {
            if *elapsed < ERASE_SECONDS {
                out.push(Input::Build(Build::Resize));
            }
            self.erase = None;
            menu.build.erase_progress = 0.;
        } else if *elapsed < ERASE_SECONDS {
            *elapsed += dt;
            menu.build.erase_progress = (*elapsed / ERASE_SECONDS).min(1.) as f32;
            if *elapsed >= ERASE_SECONDS {
                out.push(Input::Build(Build::Delete));
            }
        }
    }

    fn dpad(&mut self, down: u32, dt: f64, out: &mut Vec<Input>) {
        let bit = |i: u32| i32::from(down & (1u32 << i) != 0);
        let dir = [bit(15) - bit(14), bit(13) - bit(12)];
        self.repeat -= dt;
        if dir != [0, 0] && (dir != self.nudge || self.repeat <= 0.) {
            self.repeat = if dir == self.nudge { 0.09 } else { 0.3 };
            out.push(Input::Build(Build::Nudge(dir)));
        }
        self.nudge = dir;
    }
}

fn stick(value: f64, dead: f64) -> f32 {
    if !value.is_finite() || value.abs() <= dead {
        return 0.;
    }
    (value.signum() * (value.abs().min(1.) - dead) / (1. - dead)) as f32
}

impl Controls {
    fn open_picker(&mut self, menu: &mut SandboxMenu) -> Vec<Input> {
        self.build = Gestures::default();
        menu.build.erase_progress = 0.;
        menu.build.picker = Some(menu.build.kind);
        Vec::new()
    }

    fn pick_object(
        &mut self,
        menu: &mut SandboxMenu,
        raw: &FrameIn,
        dt: f64,
        pressed: u32,
        pad_used: bool,
    ) -> Vec<Input> {
        let Some(mut kind) = menu.build.picker else { return Vec::new() };
        let mut choose = false;
        for &event in &raw.menu {
            match event {
                MenuInput::Key { key, down: true, repeat, .. } => {
                    menu.pad = false;
                    match key {
                        "Escape" | "Tab" if !repeat => return self.leave_build(menu, Input::Back),
                        "Enter" | "SpaceBar" if !repeat => {
                            choose = true;
                            break;
                        }
                        "Left" | "A" | "Q" => kind = BuildView::cycle(kind, -1),
                        "Right" | "D" | "E" => kind = BuildView::cycle(kind, 1),
                        "Up" | "Down" if !repeat => kind = BuildView::cycle(kind, 6),
                        _ if !repeat && self.open_key(menu, key) => return self.leave_build(menu, Input::Toggle),
                        _ => {}
                    }
                }
                MenuInput::MouseMove { x, y } => {
                    if let Some(p) = self.move_pointer(menu, x, y)
                        && let Some(k) = menu.build_hit(p)
                    {
                        kind = k;
                    }
                }
                MenuInput::MouseButton { button, down: true } => {
                    menu.pad = false;
                    if button != 0 {
                        return self.leave_build(menu, Input::Back);
                    }
                    if let Some(p) = self.cursor {
                        if let Some(k) = menu.build_hit(p) {
                            kind = k;
                            choose = true;
                            break;
                        }
                        if let Some(delta) = menu.build_page_hit(p) {
                            kind = BuildView::cycle(kind, delta);
                        } else {
                            return self.leave_build(menu, Input::Back);
                        }
                    }
                }
                MenuInput::Wheel { notches } if notches.is_finite() && notches != 0. => {
                    menu.pad = false;
                    self.build.wheel += notches;
                    let steps = self.build.wheel.trunc().clamp(-12., 12.) as i32;
                    self.build.wheel = self.build.wheel.fract();
                    kind = BuildView::cycle(kind, -steps);
                }
                _ => {}
            }
            menu.build.picker = Some(kind);
        }
        if pad_used {
            menu.pad = true;
        }
        if pressed & (2 | VIEW | MENU) != 0 {
            return self.leave_build(menu, Input::Back);
        }
        if pressed & self.open_buttons(menu) & !(super::DPAD | 1 | (3 << 4)) != 0 {
            return self.leave_build(menu, Input::Toggle);
        }
        if choose || pressed & 1 != 0 {
            menu.build.picker = None;
            self.build = Gestures::default();
            return vec![Input::Build(Build::Choose(kind))];
        }
        if menu.pad {
            let pad = raw.pad.unwrap_or_default();
            let x = pad.axes[0];
            let right = x > 0.5 || pad.buttons & (1 << 15) != 0;
            let left = x < -0.5 || pad.buttons & (1 << 14) != 0;
            let step = i32::from(right) - i32::from(left);
            self.build.repeat -= dt;
            if pressed & ((1 << 4) | (1 << 5) | (1 << 12) | (1 << 13)) != 0 {
                kind = BuildView::cycle(kind, 6);
            } else if step != 0 && (self.build.nudge[0] != step || self.build.repeat <= 0.) {
                kind = BuildView::cycle(kind, step);
                self.build.repeat = if self.build.nudge[0] == step { 0.12 } else { 0.32 };
            }
            self.build.nudge[0] = step;
        }
        menu.build.picker = Some(kind);
        Vec::new()
    }

    pub(super) fn build_events(
        &mut self,
        menu: &mut SandboxMenu,
        raw: &FrameIn,
        dt: f64,
        pressed: u32,
        pad_used: bool,
    ) -> Vec<Input> {
        if menu.build.picker.is_some() {
            return self.pick_object(menu, raw, dt, pressed, pad_used);
        }
        let mut out = Vec::new();
        let pad = raw.pad.unwrap_or_default();
        let down = pad.buttons;
        let can_pick = !menu.build.turning && !menu.build.dragging && self.build.drawing.is_none();
        if pressed & VIEW != 0 {
            self.build.view_tap = can_pick;
        }
        // View + right stick zooms. Only a separate tap opens the object picker.
        if self.build.view_tap {
            if raw.pad.is_none() || pad.axes[3].abs() > RIGHT_STICK_DEAD_ZONE || !can_pick || pressed & !VIEW != 0 {
                self.build.view_tap = false;
            } else if down & VIEW == 0 {
                return self.open_picker(menu);
            }
        }
        if raw.pad.is_none() {
            self.build.erase = None;
            menu.build.erase_progress = 0.;
            if self.build.drawing == Some(Source::Pad) {
                self.build = Gestures::default();
                return vec![Input::Back];
            }
        }
        for &event in &raw.menu {
            match event {
                MenuInput::Key { key, down, repeat, .. } => {
                    if down && !repeat {
                        menu.pad = false;
                        if key == "Escape" {
                            return self.leave_build(menu, Input::Back);
                        }
                    }
                    if can_pick && self.build.drawing.is_none() && down && !repeat {
                        match key {
                            "Tab" => return self.open_picker(menu),
                            "Q" => out.push(Input::Build(Build::Switch(-1))),
                            "E" => out.push(Input::Build(Build::Switch(1))),
                            _ => {}
                        }
                    }
                    if !self.build.key(key, down, repeat, &mut out) && self.open_key(menu, key) {
                        return self.leave_build(menu, Input::Toggle);
                    }
                }
                MenuInput::MouseMove { x, y } => {
                    if let Some(p) = self.move_pointer(menu, x, y) {
                        if matches!(out.last(), Some(Input::Build(Build::Pointer(_)))) {
                            out.pop();
                        }
                        out.push(Input::Build(Build::Pointer(p)));
                    }
                }
                MenuInput::MouseButton { button, down } => {
                    if down {
                        menu.pad = false;
                        if button > 2 && self.open_key(menu, mouse_button_key(button)) {
                            return self.leave_build(menu, Input::Toggle);
                        }
                        if can_pick && self.build.drawing.is_none() && button == 1 {
                            return self.open_picker(menu);
                        }
                        if let Some(p) = self.cursor
                            && !matches!(out.last(), Some(Input::Build(Build::Pointer(_))))
                        {
                            out.push(Input::Build(Build::Pointer(p)));
                        }
                    }
                    if button == 0 {
                        self.build.draw(Source::Mouse, down, &mut out);
                    } else if button == 2 && down {
                        out.push(Input::Build(Build::Delete));
                    }
                }
                MenuInput::Wheel { notches } if notches.is_finite() && notches != 0. => {
                    menu.pad = false;
                    if self.build.ctrl.contains(&true) {
                        out.push(Input::Build(Build::Zoom(notches.clamp(-8., 8.) as f32)));
                    } else {
                        self.build.wheel += notches.abs();
                        if self.build.wheel >= 1. {
                            self.build.wheel = self.build.wheel.fract();
                            out.push(Input::Build(Build::Cycle));
                        }
                    }
                }
                _ => {}
            }
        }
        if pad_used {
            menu.pad = true;
        }
        if pressed & (2 | MENU) != 0 {
            return self.leave_build(menu, Input::Back);
        }
        // Every button except the right stick press has a Build action.
        if pressed & self.open_buttons(menu) & (1 << 11) != 0 {
            return self.leave_build(menu, Input::Toggle);
        }
        if pressed & 1 != 0 {
            self.build.draw(Source::Pad, true, &mut out);
        }
        for (button, action) in [
            (3, Build::Duplicate),
            (4, Build::Cycle),
            (5, Build::Rotate),
            (6, Build::Undo),
            (7, Build::Redo),
            (10, Build::Snap),
        ] {
            if pressed & (1 << button) != 0 {
                out.push(Input::Build(action));
            }
        }
        self.build.resize(pressed, down, dt, menu, &mut out);
        self.build.dpad(down, dt, &mut out);
        let elapsed = dt.clamp(0., 0.1) as f32;
        let mut pan = [0.; 2];
        if menu.pad {
            let [x, y, rx, ry] = pad.axes;
            let step =
                [0.55 * stick(x, LEFT_STICK_DEAD_ZONE) * elapsed, 0.85 * stick(y, LEFT_STICK_DEAD_ZONE) * elapsed];
            if step != [0.; 2] {
                out.push(Input::Build(Build::Move(step)));
            }
            let right = [stick(rx, RIGHT_STICK_DEAD_ZONE), stick(ry, RIGHT_STICK_DEAD_ZONE)];
            if down & VIEW == 0 {
                pan = right;
            } else if right[1] != 0. {
                out.push(Input::Build(Build::Zoom(-right[1] * elapsed * 3.)));
            }
        } else if !self.build.ctrl.contains(&true) && !self.build.duplicate {
            pan = self.build.pan.map(|v| v as f32);
        }
        if pan != [0.; 2] {
            out.push(Input::Build(Build::Pan(pan.map(|v| v * elapsed * 0.65))));
        }
        if down & 1 == 0 {
            self.build.draw(Source::Pad, false, &mut out);
        }
        out
    }

    fn leave_build(&mut self, menu: &mut SandboxMenu, event: Input) -> Vec<Input> {
        self.build = Gestures::default();
        menu.build.erase_progress = 0.;
        vec![event]
    }
}
