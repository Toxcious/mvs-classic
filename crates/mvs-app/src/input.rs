//! Keyboard, mouse and controller input mapped through the player's bindings to the sim's InputState.

pub mod controller;
pub mod keyboards;
pub mod keys;
pub mod mapping;
pub mod pad;
#[cfg(windows)]
pub mod sony;
pub mod stick;
#[cfg(test)]
mod virtual_tests;

use std::sync::Arc;

use mvs_sim::InputState;
use mvs_sim::input::{AttackBtn, Btn, Order, canon_input};

use mvs_ui::bindings::{Bindings, PAD_BUTTONS};
use mvs_ui::menu::input::{LEFT_STICK_DEAD_ZONE, RIGHT_STICK_DEAD_ZONE, STICK_MOUSE_GRACE, Touch};
use mvs_ui::menu::local_play_match::{InputSource, keyboard_source, local_player_of};
use mvs_ui::menu::training_config::LabGuest;
use pad::{PadState, Pads};
use stick::{DirKey, MoveStick, massage_axis};

/// The actions a device reads (the build's action names of PFGPlayerController's
/// "{Action}-P<n>" events).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Dir(DirKey),
    Attack,
    Special,
    Dodge,
    Jump,
    Item,
    /// Up / Down / Right / Left / Neutral Attack: InputDirection 0..4.
    Atk(u8),
    Spc(u8),
    NeutralEvade,
    Taunt(u8),
    /// The right stick's tilt in a direction (0 up, 1 down, 2 right, 3 left): HandleRightStickTilt.
    Rs(u8),
}

impl Action {
    fn attack_button(self, stick: AttackBtn) -> Option<AttackBtn> {
        match self {
            Self::Rs(_) => Some(stick),
            Self::Attack | Self::Atk(_) => Some(AttackBtn::Attack),
            Self::Special | Self::Spc(_) => Some(AttackBtn::Special),
            _ => None,
        }
    }

    /// The action of a build action name; None for an action the match does not read.
    pub fn of(name: &str) -> Option<Action> {
        Some(match name {
            "Left" => Action::Dir(DirKey::Left),
            "Right" => Action::Dir(DirKey::Right),
            "Up" => Action::Dir(DirKey::Up),
            "Down" => Action::Dir(DirKey::Down),
            "Attack" => Action::Attack,
            "Special" => Action::Special,
            "Evade" => Action::Dodge,
            "Jump" => Action::Jump,
            "Pickup Item" => Action::Item,
            "Up Attack" => Action::Atk(0),
            "Down Attack" => Action::Atk(1),
            "Right Attack" => Action::Atk(2),
            "Left Attack" => Action::Atk(3),
            "Neutral Attack" => Action::Atk(4),
            "Up Special" => Action::Spc(0),
            "Down Special" => Action::Spc(1),
            "Right Special" => Action::Spc(2),
            "Left Special" => Action::Spc(3),
            "Neutral Special" => Action::Spc(4),
            "Neutral Evade" => Action::NeutralEvade,
            "Taunt1" => Action::Taunt(0),
            "Taunt2" => Action::Taunt(1),
            "Taunt3" => Action::Taunt(2),
            "Taunt4" => Action::Taunt(3),
            _ => return None,
        })
    }
}

/// What a player's device reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    /// The keyboard and the mouse alone.
    Kbm,
    /// The build's device 0: the keyboard, the mouse and the main pad. The Lab starts here.
    KbmPad0,
    /// The Lab host after the keyboard and mouse have been assigned to a guest.
    MainPad,
    /// Controller id n's pad alone.
    Pad(usize),
    /// (the port's own) Keyboard n (the window's numbering) alone: a Local Play player on a keyboard of its own.
    /// The device with the mouse ('kbm', 'kbm+pad0') reads every keyboard no device reads as its own.
    Keyboard(usize),
}

impl DeviceKind {
    /// The device reads the mouse.
    pub fn reads_mouse(self) -> bool {
        matches!(self, DeviceKind::Kbm | DeviceKind::KbmPad0)
    }
}

/// The input preferences a device reads (Struct_Preferences_Input), its binding set's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputPrefs {
    /// Get-Input-Horizontal / VerticalDeadzone (percent / 100).
    pub dead_zone: [f64; 2],
    /// Get-Input-RightStickStyle: 0 attacks, 1 specials.
    pub right_stick_style: u8,
    pub up_to_jump: bool,
    pub vibration: bool,
}

impl Default for InputPrefs {
    fn default() -> InputPrefs {
        InputPrefs { dead_zone: [0.3, 0.3], right_stick_style: 0, up_to_jump: false, vibration: true }
    }
}

impl InputPrefs {
    /// A local player's saved preferences.
    pub fn of(p: &mvs_settings::InputPlayerSettings) -> InputPrefs {
        InputPrefs {
            dead_zone: p.dead_zone(),
            right_stick_style: p.right_stick_style,
            up_to_jump: p.up_to_jump,
            vibration: p.vibration,
        }
    }
}

/// The right stick's dead zone (PFGPlayerController UpdateDeadzone: SetControllerDeadzone(Gamepad_RightX / RightY,
/// 0.1)), and HandleRightStickTilt's RightStickTiltDeadzone and RightStickReleaseDeadzone.
const RS_DEAD: f64 = 0.1;
const RS_TILT: f64 = 0.7;
const RS_RELEASE: f64 = 0.6;
/// Up To Jump's Delay(0.06) in reads: JumpPressed comes 3 reads after the press read.
const UP_JUMP_DELAY_READS: u8 = 3;

fn rs_axis(v: f64) -> f64 {
    if v.abs() <= RS_DEAD { 0.0 } else { v.signum() * (v.abs() - RS_DEAD) / (1.0 - RS_DEAD) }
}

/// Up To Jump: the Delays of the Up-Pn key and of Gamepad_LeftStick_Up, and the jump level
/// they hold.
// Deviation: the fighter makes JumpPressed / JumpReleased from the jump level's edges, so Up To Jump is ORed into
// that level.
#[derive(Clone, Copy, Debug, Default)]
struct UpToJump {
    key: u8,
    stick: u8,
    level: bool,
}

impl UpToJump {
    fn tick(&mut self) {
        for d in [&mut self.key, &mut self.stick] {
            if *d > 0 {
                *d -= 1;
                if *d == 0 {
                    self.level = true;
                }
            }
        }
    }
    fn press(&mut self, stick: bool, on: bool) {
        let d = if stick { &mut self.stick } else { &mut self.key };
        if on && *d == 0 {
            *d = UP_JUMP_DELAY_READS;
        }
    }
    fn release(&mut self, on: bool) {
        if on {
            self.level = false;
        }
    }
}

/// An ordered set of actions (kept in insertion order).
#[derive(Clone, Debug, Default, PartialEq)]
struct Actions(Vec<Action>);

impl Actions {
    fn has(&self, a: Action) -> bool {
        self.0.contains(&a)
    }
    fn add(&mut self, a: Action) {
        if !self.has(a) {
            self.0.push(a);
        }
    }
    fn delete(&mut self, a: Action) -> bool {
        let n = self.0.len();
        self.0.retain(|x| *x != a);
        self.0.len() != n
    }
    fn clear(&mut self) {
        self.0.clear();
    }
}

/// A player's input device: its held / tapped / untapped actions, its left stick and
/// direction keys, its right stick's tilt, isGamePadKey and LastInteractionType. The keyboard's and the mouse's
/// events reach it through `Devices`; its pad's state is set once a tick before `read`.
#[derive(Debug)]
pub struct InputDevice {
    pub kind: DeviceKind,
    /// The binding set (the human's local player index).
    pub set: usize,
    pub prefs: InputPrefs,
    bindings: Arc<Bindings>,
    held: Actions,
    /// Pressed since the last read, so sub-tick taps still register; released since the last read.
    tapped: Actions,
    untapped: Actions,
    repressed: [bool; 2],
    pub stick: MoveStick,
    /// PFGPlayerController isGamePadKey (written by the Attack action's press and release and the Special
    /// action's release; read by the rumble's gates).
    pub is_game_pad_key: bool,
    /// UI_Manager's LastInteractionType (0 gamepad, 1 keyboard, 2 mouse).
    pub last_interaction: u8,
    /// The pad's state at this tick (`Devices::poll` sets it), None with no pad.
    pub pad: Option<PadState>,
    pad_owner: Option<pad::Owner>,
    rs_tilted: bool,
    rsx: f64,
    rsy: f64,
    lsx: f64,
    lsy: f64,
    stick_up: bool,
    stick_up_prev: bool,
    up_jump: UpToJump,
    pad_down: u32,
    pad_buttons: Actions,
    pad_prev: Actions,
}

impl InputDevice {
    pub fn new(kind: DeviceKind, set: usize, bindings: Arc<Bindings>) -> InputDevice {
        InputDevice {
            kind,
            set,
            prefs: InputPrefs::default(),
            bindings,
            held: Actions::default(),
            tapped: Actions::default(),
            untapped: Actions::default(),
            repressed: [false; 2],
            stick: MoveStick::default(),
            is_game_pad_key: false,
            last_interaction: if matches!(kind, DeviceKind::Kbm | DeviceKind::Keyboard(_)) { 1 } else { 0 },
            pad: None,
            pad_owner: None,
            rs_tilted: false,
            rsx: 0.0,
            rsy: 0.0,
            lsx: 0.0,
            lsy: 0.0,
            stick_up: false,
            stick_up_prev: false,
            up_jump: UpToJump::default(),
            pad_down: 0,
            pad_buttons: Actions::default(),
            pad_prev: Actions::default(),
        }
    }

    /// The device reads a keyboard.
    pub fn keyboard(&self) -> bool {
        matches!(self.kind, DeviceKind::Kbm | DeviceKind::KbmPad0 | DeviceKind::Keyboard(_))
    }

    /// The actions of a key of binding set `set`.
    fn actions(&self, key: &str, set: usize) -> Vec<Action> {
        self.bindings.actions_of(key, set).iter().filter_map(|a| Action::of(a)).collect()
    }

    /// A keyboard key's or mouse button's actions: set P0's on every keyboard. Sets 1..3 hold no keyboard key (the
    /// build's bindings with multi keyboard off drop them), so (the port's own) a Local Play player on a keyboard of
    /// its own reads P0's keyboard keys too; its pad settings are its own set's.
    pub fn key_actions(&self, key: &str) -> Vec<Action> {
        self.actions(key, 0)
    }

    // The logical button follows the last ButtonPress or ButtonRelease across its bindings.
    // Keep an up after a tap, but do not replay an earlier up after a newer press.
    fn press(&mut self, k: Action) {
        let stick = self.stick_button();
        if let Some(b) = k.attack_button(stick)
            && self.untapped.0.iter().any(|a| a.attack_button(stick) == Some(b))
        {
            self.repressed[b as usize] = true;
            self.untapped.0.retain(|a| a.attack_button(stick) != Some(b));
        }
        self.tapped.add(k);
    }

    fn stick_button(&self) -> AttackBtn {
        if self.prefs.right_stick_style == 1 { AttackBtn::Special } else { AttackBtn::Attack }
    }

    pub fn key_down(&mut self, ks: &[Action], repeat: bool) {
        if !repeat && ks.contains(&Action::Attack) {
            self.is_game_pad_key = false;
        }
        for &k in ks {
            if !repeat {
                self.press(k);
            }
            self.held.add(k);
            // (a repeat of a key dropped at a blur or a match's start holds it again, as `held` does)
            if let Action::Dir(d) = k
                && (!repeat || !self.stick.held(d))
            {
                self.stick.dir_action(d, true);
            }
        }
    }

    pub fn key_up(&mut self, ks: &[Action]) {
        if ks.contains(&Action::Attack) || ks.contains(&Action::Special) {
            self.is_game_pad_key = false;
        }
        for &k in ks {
            self.held.delete(k);
            self.untapped.add(k);
            if let Action::Dir(d) = k {
                self.stick.dir_action(d, false);
            }
        }
    }

    pub fn mouse_down(&mut self, ks: &[Action]) {
        if ks.contains(&Action::Attack) {
            self.is_game_pad_key = false;
        }
        for &k in ks {
            self.press(k);
            self.held.add(k);
            if let Action::Dir(d) = k {
                self.stick.dir_action(d, true);
            }
        }
    }

    pub fn mouse_up(&mut self, ks: &[Action]) {
        for &k in ks {
            if !self.held.delete(k) {
                continue;
            }
            if k == Action::Attack || k == Action::Special {
                self.is_game_pad_key = false;
            }
            self.untapped.add(k);
            if let Action::Dir(d) = k {
                self.stick.dir_action(d, false);
            }
        }
    }

    /// The window lost the keyboard, so no key up will come: every held key is let go.
    pub fn blur(&mut self) {
        self.held.clear();
        self.stick.clear();
        self.up_jump.key = 0;
        self.up_jump.level = false;
    }

    /// ResetInputs (PC @0-1796): the presses and releases queued since the last read dropped
    /// (a paused controller fires none of them); the held keys stay.
    pub fn drop_queued(&mut self) {
        self.tapped.clear();
        self.untapped.clear();
        self.repressed = [false; 2];
    }

    /// (the port's own; at an unpause and the Lab's pause and unpause) what was pressed on the
    /// menu is not a game press: the keys let go as at a blur, the queued presses dropped, and the pad's buttons held
    /// now taken as held at the last read, so a button pressed on the menu is no tap at the next read.
    pub fn resume(&mut self) {
        self.blur();
        self.drop_queued();
        self.pad_buttons.clear();
        self.pad_prev = self.pad_state();
    }

    /// At a match's start: a new controller has no key flagged and isGamePadKey false.
    pub fn reset(&mut self) {
        self.held.clear();
        self.stick.clear();
        self.is_game_pad_key = false;
        self.tapped.clear();
        self.untapped.clear();
        self.repressed = [false; 2];
        self.up_jump = UpToJump::default();
        self.stick_up = false;
        self.stick_up_prev = false;
    }

    /// The pad's actions of this read: its buttons through the bindings, the direction
    /// buttons as direction actions, the massaged left stick, Gamepad_LeftStick_Up, the right stick's tilt.
    fn pad_state(&mut self) -> Actions {
        let mut s = Actions::default();
        let Some(p) = self.pad else {
            self.pad_down = 0;
            self.lsx = 0.0;
            self.lsy = 0.0;
            self.rsx = 0.;
            self.rsy = 0.;
            self.rs_tilted = false;
            self.stick_up = false;
            for d in DirKey::ALL {
                if self.pad_buttons.has(Action::Dir(d)) {
                    self.stick.dir_action(d, false);
                }
            }
            self.pad_buttons.clear();
            return s;
        };
        let mut buttons = Actions::default();
        let mut down = 0u32;
        for (i, key) in PAD_BUTTONS.iter().enumerate() {
            if p.buttons & (1 << i) == 0 {
                continue;
            }
            down |= 1 << i;
            for a in self.actions(key, self.set) {
                buttons.add(a);
            }
        }
        let (ax, ay) = (p.lx, p.ly);
        if ax.abs() > 0.5 || ay.abs() > 0.5 {
            down |= 1 << 30;
        }
        if down & !self.pad_down != 0 {
            self.last_interaction = 0;
        }
        self.pad_down = down;
        for d in DirKey::ALL {
            let on = buttons.has(Action::Dir(d));
            if on != self.pad_buttons.has(Action::Dir(d)) {
                self.stick.dir_action(d, on);
            }
        }
        s.0.clone_from(&buttons.0);
        self.pad_buttons = buttons;
        // MoveX = Gamepad_LeftX, MoveY = Gamepad_LeftY at scale 1 (DefaultInput.ini 280-283), up positive; each axis
        // its own dead zone.
        let [dx, dy] = self.prefs.dead_zone;
        self.lsx = massage_axis(ax, dx);
        self.lsy = massage_axis(ay, dy);
        // Gamepad_LeftStick_Up as a key: the pad reader's stick-as-button, before any dead zone.
        self.stick_up = p.stick_up;
        // NormalAttackX = Gamepad_RightX, NormalAttackY = Gamepad_RightY (up positive), each past its 0.1 dead zone.
        self.rsx = rs_axis(p.rx);
        self.rsy = rs_axis(p.ry);
        let rsy = self.rsy;
        let m = self.rsx.abs().max(rsy.abs());
        if !self.rs_tilted && m >= RS_TILT {
            self.rs_tilted = true;
            // DetermineRightStickDir: |X| > |Y| -> X < 0 ? left 3 : right 2, else Y < 0 ? down 1 : up 0.
            let dir = if self.rsx.abs() > rsy.abs() {
                if self.rsx < 0.0 { 3 } else { 2 }
            } else if rsy < 0.0 {
                1
            } else {
                0
            };
            s.add(Action::Rs(dir));
        } else if self.rs_tilted && m <= RS_RELEASE {
            self.rs_tilted = false;
        } else if self.rs_tilted {
            for &k in &self.pad_prev.0 {
                if matches!(k, Action::Rs(_)) {
                    s.add(k);
                }
            }
        }
        s
    }

    /// The device's InputState for a sim tick (InputDevice.read): its pad's actions, its keys' and buttons' taps
    /// since the last read, as `canonInput` gives it.
    pub fn read(&mut self) -> InputState {
        let pad = self.pad_state();
        // Unverified: when two pad bindings swap in one poll, take the old binding up first.
        for &k in &self.pad_prev.0 {
            if !pad.has(k) {
                self.untapped.add(k);
            }
        }
        for &k in &pad.0 {
            if !self.pad_prev.has(k) {
                self.press(k);
            }
        }
        // (isGamePadKey: the pad's Attack pressed or released, its Special released; the port's own pad binding of a
        // directional attack or special counts as its Attack or Special)
        let attack = |s: &Actions| s.0.iter().any(|a| matches!(a, Action::Attack | Action::Atk(_)));
        let special = |s: &Actions| s.0.iter().any(|a| matches!(a, Action::Special | Action::Spc(_)));
        if attack(&pad) != attack(&self.pad_prev) || (special(&self.pad_prev) && !special(&pad)) {
            self.is_game_pad_key = true;
        }
        self.stick.axis_events(self.lsx, self.lsy);
        let on = |k: Action| self.held.has(k) || self.tapped.has(k) || pad.has(k);
        // HandleRightStickTilt's button by Get-Input-RightStickStyle (0 NormalAttack, 1 SpecialAttack).
        let rs_button = self.stick_button();
        let mut directions = InputState::default();
        let (mut atk_held, mut spc_held) = (false, false);
        // A directional action pressed this tick passes its direction; holding it holds the button.
        for (b, d, k) in (0..5u8)
            .map(|d| (AttackBtn::Attack, d, Action::Atk(d)))
            .chain((0..5u8).map(|d| (AttackBtn::Special, d, Action::Spc(d))))
        {
            if !on(k) {
                continue;
            }
            match b {
                AttackBtn::Attack => atk_held = true,
                AttackBtn::Special => spc_held = true,
            }
            if self.tapped.has(k) {
                directions.set_press_dir(b, d, d != 4);
            }
        }
        // Each attack action (and the right stick's release) fires its own Released on key up.
        for &k in &self.untapped.0 {
            if let Some(b) = k.attack_button(rs_button) {
                directions.release(b);
            }
        }
        for &k in &pad.0 {
            let Action::Rs(d) = k else { continue };
            match rs_button {
                AttackBtn::Attack => atk_held = true,
                AttackBtn::Special => spc_held = true,
            }
            if self.tapped.has(k) {
                directions.set_press_dir(rs_button, d, true);
            }
        }
        // The presses of this tick in key event order.
        let mut order = Order::default();
        for &k in &self.tapped.0 {
            let b = match k {
                Action::Jump => Some(Btn::Jump),
                Action::Item => Some(Btn::Item),
                Action::Dodge | Action::NeutralEvade => Some(Btn::Dodge),
                Action::Rs(_) => Some(match rs_button {
                    AttackBtn::Attack => Btn::Attack,
                    AttackBtn::Special => Btn::Special,
                }),
                Action::Attack | Action::Atk(_) => Some(Btn::Attack),
                Action::Special | Action::Spc(_) => Some(Btn::Special),
                _ => None,
            };
            if let Some(b) = b
                && !order.iter().any(|x| x == b)
                && (order.len as usize) < order.btns.len()
            {
                order.btns[order.len as usize] = Some(b);
                order.len += 1;
            }
        }
        for b in [AttackBtn::Attack, AttackBtn::Special] {
            if self.repressed[b as usize] && !directions.released_last(b) {
                order.repress(b);
            }
        }
        // Up To Jump: the Delays ending this read, then this read's presses and releases.
        let utj = self.prefs.up_to_jump;
        self.up_jump.tick();
        if self.tapped.has(Action::Dir(DirKey::Up)) {
            self.up_jump.press(false, utj);
        }
        if self.untapped.has(Action::Dir(DirKey::Up)) {
            self.up_jump.release(utj);
        }
        if self.stick_up && !self.stick_up_prev {
            self.up_jump.press(true, utj);
        } else if !self.stick_up && self.stick_up_prev {
            self.up_jump.release(utj);
        }
        self.stick_up_prev = self.stick_up;
        if self.untapped.has(Action::Jump) {
            self.up_jump.level = false;
        }
        let taunt = (0..4u8).find(|&n| self.tapped.has(Action::Taunt(n)));
        let taunt_held = (0..4u8).any(|n| on(Action::Taunt(n)));
        let inp = InputState {
            x: mvs_sim::math::narrow(self.stick.x),
            y: mvs_sim::math::narrow(self.stick.y),
            attack: on(Action::Attack) || atk_held,
            special: on(Action::Special) || spc_held,
            rsx: Some(mvs_sim::math::narrow(self.rsx)),
            rsy: Some(mvs_sim::math::narrow(self.rsy)),
            jump: on(Action::Jump) || self.up_jump.level,
            dodge: on(Action::Dodge) || on(Action::NeutralEvade),
            neutral_evade: self.tapped.has(Action::NeutralEvade),
            taunt,
            taunt_held,
            item: on(Action::Item),
            order: Some(order),
            axis: self.stick.game_pad,
            ..directions
        };
        self.pad_prev = pad;
        self.tapped.clear();
        self.untapped.clear();
        self.repressed = [false; 2];
        canon_input(&inp)
    }
}

/// The buttons and sticks down when Lab Tools gives play back to the main pad.
/// Leave the raw sample intact for menus. Release each control independently.
#[derive(Debug)]
struct SandboxPad {
    slot: usize,
    buttons: u16,
    left: bool,
    right: bool,
}

impl SandboxPad {
    fn held(slot: usize, p: PadState) -> Self {
        Self {
            slot,
            buttons: p.buttons,
            left: p.lx.abs().max(p.ly.abs()) > LEFT_STICK_DEAD_ZONE,
            right: p.rx.abs().max(p.ry.abs()) > RIGHT_STICK_DEAD_ZONE,
        }
    }

    fn filter(&mut self, p: &mut PadState) {
        let now = Self::held(self.slot, *p);
        self.buttons &= now.buttons;
        self.left &= now.left;
        self.right &= now.right;
        p.buttons &= !self.buttons;
        if self.left {
            p.lx = 0.;
            p.ly = 0.;
            p.stick_up = false;
        }
        if self.right {
            p.rx = 0.;
            p.ry = 0.;
        }
    }
}

/// The Lab's menu changes before the roster swap completes. During the swap, neither the
/// newly selected guests nor those still playing should drive the host's menus or fighter.
#[derive(Debug)]
struct LabDevices {
    keyboard_selected: bool,
    keyboard_reserved: bool,
    selected: [bool; pad::SLOTS],
    reserved: [bool; pad::SLOTS],
}

/// The match's humans' devices and the raw events the window hands them.
#[derive(Debug, Default)]
pub struct Devices {
    /// Per player slot: its device (None: no human there).
    slots: Vec<Option<InputDevice>>,
    pads: Pads,
    profiles: controller::Profiles,
    /// Last owners published to the devices. Setup can reassign slots between hardware polls.
    pad_owners: [Option<pad::Owner>; pad::SLOTS],
    /// The keyboards' keys down, by keyboard (the window's numbering; a repeat is a key already down on its
    /// keyboard).
    keys_down: Vec<(usize, &'static str)>,
    sandbox_keys: Vec<(usize, &'static str)>,
    sandbox_pad: Option<SandboxPad>,
    /// The mouse pointer in client pixels of the window (WM_MOUSEMOVE); None while it is outside the window.
    pub pointer: Option<(f32, f32)>,
    /// The wheel's notches since the last `take_wheel` (up positive).
    pub wheel: f32,
    /// The characters typed since the last `take_chars` (WM_CHAR), for a text box.
    pub chars: Vec<char>,
    /// When a pad last had a stick past its dead zone.
    stick_at: Option<std::time::Instant>,
    /// What the player touched since the last `take_touches`, in order: the window's one record of the device last
    /// used, which the menus' pointer takes in a frame no screen took input in (app.rs).
    touches: Vec<Touch>,
    /// Each pad's buttons and left stick keys (Gamepad_LeftStick_Left, Right, Up, Down as bits 0..3) at the last
    /// poll: a touch is one going down.
    pads_down: [(u16, u8); pad::SLOTS],
    /// 'kbm+pad0''s pad (`main_pad`), and when it was last in use (None: not since it became the main one).
    main: Option<usize>,
    main_used: Option<std::time::Instant>,
    lab_guests: Option<LabDevices>,
    /// A scripted run's pads (`script_pads`): Some, the poll gives controller id 0 this state (None: no pad) and
    /// reads no hardware.
    scripted: Option<Option<PadState>>,
}

/// How long the main pad is idle before a press on another pad makes that one the main pad.
const MAIN_PAD_IDLE: std::time::Duration = std::time::Duration::from_secs(1);

/// The left stick's directions as keys (past LEFT_STICK_DEAD_ZONE, the engine's key threshold): axis (0 X, 1 Y up
/// positive), sign, key.
const STICK_KEYS: [(usize, f64, &str); 4] = [
    (0, -1.0, "Gamepad_LeftStick_Left"),
    (0, 1.0, "Gamepad_LeftStick_Right"),
    (1, 1.0, "Gamepad_LeftStick_Up"),
    (1, -1.0, "Gamepad_LeftStick_Down"),
];

impl Devices {
    /// The devices of the match's humans: (player slot, device, binding set) each.
    pub fn new(bindings: Bindings, humans: &[(usize, DeviceKind, usize)]) -> Devices {
        let bindings = Arc::new(bindings);
        let mut d = Devices::default();
        for &(slot, kind, set) in humans {
            if d.slots.len() <= slot {
                d.slots.resize_with(slot + 1, || None);
            }
            d.slots[slot] = Some(InputDevice::new(kind, set, bindings.clone()));
        }
        d
    }

    /// The next match's humans seated (`new`'s set-up) on the pads already open: the slots made anew, the keys down
    /// forgotten.
    pub fn seat(&mut self, bindings: Bindings, humans: &[(usize, DeviceKind, usize)]) {
        let pads = std::mem::take(&mut self.pads);
        let (pointer, stick_at, touches, pads_down, scripted) =
            (self.pointer, self.stick_at, std::mem::take(&mut self.touches), self.pads_down, self.scripted);
        let (main, main_used) = (self.main, self.main_used);
        *self = Devices {
            pads,
            profiles: std::mem::take(&mut self.profiles),
            pad_owners: self.pad_owners,
            pointer,
            stick_at,
            touches,
            pads_down,
            main,
            main_used,
            scripted,
            ..Devices::new(bindings, humans)
        };
    }

    /// The bindings as they are now, on every seated device (a rebind made while the match runs). A held key may be
    /// another action's from here on: what the devices hold is let go, as at an unpause.
    pub fn rebind(&mut self, bindings: &Bindings) {
        let bindings = Arc::new(bindings.clone());
        for d in self.slots.iter_mut().flatten() {
            d.bindings = bindings.clone();
            d.resume();
        }
    }

    /// What the player touched since the last call, in order.
    pub fn take_touches(&mut self) -> Vec<Touch> {
        std::mem::take(&mut self.touches)
    }

    /// Every device's `InputDevice::resume`.
    pub fn resume_all(&mut self) {
        for d in self.slots.iter_mut().flatten() {
            d.resume();
        }
    }

    /// Lab Tools may resume on a held attack or jump binding. Neither an OS repeat
    /// nor a later gamepad poll should turn the held control into another press.
    pub(crate) fn resume_sandbox(&mut self) {
        // A guest keyboard can open the menu after the host pad disconnects.
        // Its fighter still holds the keys and needs to see their releases.
        if !self.lab_guests.as_ref().is_some_and(|g| g.keyboard_reserved) {
            self.sandbox_keys.clone_from(&self.keys_down);
        }
        self.sandbox_pad = match self.scripted {
            Some(p) => p.map(|p| SandboxPad::held(0, p)),
            None => self.main.and_then(|k| self.pads.state[k].map(|p| SandboxPad::held(k, p))),
        };
        for d in self.slots.iter_mut().flatten().filter(|d| matches!(d.kind, DeviceKind::KbmPad0 | DeviceKind::MainPad))
        {
            // Only the host used the menu. Keep the guests' inputs, including any held attacks.
            // The next poll supplies the filtered sample. Keep no delayed stick jump or tilt.
            d.pad = None;
            d.stick_up_prev = false;
            d.up_jump = UpToJump::default();
            d.resume();
        }
    }

    /// Player `slot`'s device's `InputDevice::resume` (the primary device's).
    pub fn resume(&mut self, slot: usize) {
        if let Some(d) = self.device(slot) {
            d.resume();
        }
    }

    /// ResetInputs on every device: the queued presses and releases dropped.
    pub fn drop_queued(&mut self) {
        for d in self.slots.iter_mut().flatten() {
            d.drop_queued();
        }
    }

    /// Whether `s`'s input is menu player 0's: the one whose last device the menus keep.
    fn player_0s(&self, s: InputSource) -> bool {
        if self.lab_guests.is_some() {
            if let InputSource::Pad(k) = s {
                return Some(k) == self.main;
            }
            if self.lab_keyboard_reserved() {
                return false;
            }
        }
        let main = self.main.map_or(-1, |k| k as i64);
        local_player_of(s, main) == Some(0)
    }

    /// Each device's preferences, its binding set's (read at each read: a change made during a match
    /// holds from the next tick).
    pub fn read_prefs(&mut self, s: &mvs_settings::InputSettings) {
        for d in self.slots.iter_mut().flatten() {
            d.prefs = s.players.get(d.set).map_or_else(InputPrefs::default, InputPrefs::of);
        }
    }

    /// The wheel's notches since the last call.
    pub fn take_wheel(&mut self) -> f32 {
        std::mem::take(&mut self.wheel)
    }

    /// The characters typed since the last call.
    pub fn take_chars(&mut self) -> Vec<char> {
        std::mem::take(&mut self.chars)
    }

    /// The device of player slot `slot`, if one is bound.
    pub fn device(&mut self, slot: usize) -> Option<&mut InputDevice> {
        self.slots.get_mut(slot).and_then(Option::as_mut)
    }

    /// The device of player slot `slot`, if one is bound, to read.
    pub fn get(&self, slot: usize) -> Option<&InputDevice> {
        self.slots.get(slot).and_then(Option::as_ref)
    }

    /// The device whose input the HUD's labels of player index `player` show: the
    /// player's own; outside Local Play index 0 reads the local human's (`me`) as well, the literal an item's label
    /// passes (ItemActorParent @947).
    pub fn label_device(&self, player: usize, me: usize, local_play: bool) -> Option<&InputDevice> {
        self.get(player).or_else(|| if player == 0 && !local_play { self.get(me) } else { None })
    }

    /// The device with the mouse (the first that reads it).
    fn mouse_device(&mut self) -> Option<&mut InputDevice> {
        self.slots.iter_mut().flatten().find(|d| d.kind.reads_mouse())
    }

    /// The player slot whose device reads keyboard `n`: the one holding it as its own (`DeviceKind::Keyboard`), else
    /// the one with the mouse, which reads every other keyboard (outside Local Play every keyboard is the one
    /// device's).
    pub fn keyboard_slot(&self, n: usize) -> Option<usize> {
        let at = |f: &dyn Fn(DeviceKind) -> bool| self.slots.iter().position(|d| d.as_ref().is_some_and(|d| f(d.kind)));
        at(&|k| k == DeviceKind::Keyboard(n)).or_else(|| at(&DeviceKind::reads_mouse))
    }

    /// The device that reads keyboard `n` (`keyboard_slot`).
    fn keyboard_device(&mut self, n: usize) -> Option<&mut InputDevice> {
        let slot = self.keyboard_slot(n)?;
        self.device(slot)
    }

    /// A key of keyboard 0 went down or up (`key_on`).
    pub fn key(&mut self, name: &'static str, down: bool) {
        self.key_on(0, name, down);
    }

    /// A key of keyboard `n` (the window's numbering) went down or up (its FKey name). A down of a key already down
    /// on that keyboard is a repeat.
    pub fn key_on(&mut self, n: usize, name: &'static str, down: bool) {
        let repeat = down && self.keys_down.contains(&(n, name));
        if down {
            if !repeat {
                self.keys_down.push((n, name));
            }
        } else {
            self.keys_down.retain(|k| *k != (n, name));
        }
        if let Some(i) = self.sandbox_keys.iter().position(|k| *k == (n, name)) {
            if !down {
                self.sandbox_keys.swap_remove(i);
            }
            return;
        }
        if down && !repeat && self.player_0s(keyboard_source(n)) {
            self.touches.push(Touch::Key(name));
        }
        let Some(d) = self.keyboard_device(n) else { return };
        if down && name != "Escape" && name != "Tab" {
            d.last_interaction = 1;
        }
        let ks = d.key_actions(name);
        if down { d.key_down(&ks, repeat) } else { d.key_up(&ks) }
    }

    /// A mouse button (its FKey name) went down or up over the window.
    pub fn mouse(&mut self, name: &'static str, down: bool) {
        if down && self.player_0s(InputSource::Kbm) {
            self.touches.push(Touch::MouseButton);
        }
        let Some(d) = self.mouse_device() else { return };
        d.last_interaction = 2;
        let ks = d.key_actions(name);
        if down { d.mouse_down(&ks) } else { d.mouse_up(&ks) }
    }

    /// (the port's own, dev) A keyboard key (its FKey name) is held, on any keyboard.
    pub fn key_held(&self, name: &str) -> bool {
        self.keys_down.iter().any(|&(_, k)| k == name)
    }

    /// The mouse moved `dist` pixels. False: a pad's stick made it through a pointer
    /// layer of the OS or Steam, no mouse move for the window (it moves no pointer and
    /// reaches no screen). Else the mouse is the keyboard device's last interaction and the window's touch, unless the
    /// move is shorter than 2 pixels.
    pub fn mouse_moved(&mut self, dist: f64) -> bool {
        // A pad and a mouse drive separate pointers on the Local Play screen. Suppressing mouse motion on a
        // stick press there would keep the mouse player from moving whenever the pad player does.
        if self.stick_at.is_some_and(|t| t.elapsed().as_secs_f64() < STICK_MOUSE_GRACE)
            && !mvs_ui::menu::local_play_match::separate_pointers()
        {
            return false;
        }
        if dist > 1.0 {
            if self.player_0s(InputSource::Kbm) {
                self.touches.push(Touch::MouseMove);
            }
            if let Some(d) = self.mouse_device() {
                d.last_interaction = 2;
            }
        }
        true
    }

    /// The window lost the keyboard: every held key of every keyboard let go.
    pub fn blur(&mut self) {
        self.keys_down.clear();
        self.sandbox_keys.clear();
        for d in self.slots.iter_mut().flatten().filter(|d| d.keyboard()) {
            d.blur();
        }
    }

    /// The pads polled and each device's pad state of this tick set ('kbm+pad0' the main pad, a pad device its
    /// controller id's).
    pub fn poll(&mut self) {
        match self.scripted {
            Some(p) => {
                self.pads.state = [None; pad::SLOTS];
                self.pads.state[0] = p;
            }
            None => {
                self.pads.poll();
                self.profiles.apply(&mut self.pads);
                for (id, owner) in self.pads.owner.into_iter().enumerate() {
                    if owner != self.pad_owners[id] {
                        self.pad_owners[id] = owner;
                        self.pads_down[id] = (0, 0);
                        if self.main == Some(id) {
                            self.main_used = None;
                            self.sandbox_pad = None;
                        }
                    }
                }
            }
        }
        self.give_pads();
        controller::update_styles(self);
    }

    /// A scripted run's pads from now on: controller id 0 holds `pad` (None: no pad), the hardware is not read.
    pub fn script_pads(&mut self, pad: Option<PadState>) {
        self.scripted = Some(pad);
    }

    /// An input script's events of a frame, as the window's raw input (`platform::Window::pump`): the keys and
    /// buttons at once, the pad at the next poll.
    pub fn script_input(&mut self, input: impl IntoIterator<Item = crate::script::DeviceInput>) {
        use crate::script::DeviceInput;
        for i in input {
            match i {
                DeviceInput::Key(k, down, n) => self.key_on(n, k, down),
                DeviceInput::Mouse(k, down) => self.mouse(k, down),
                DeviceInput::Pad(p) => self.script_pads(Some(PadState::of_page(p.axes, p.buttons))),
            }
        }
    }

    /// The pads' states set from elsewhere than the readers (a replayed input tape), and each device's pad state set as
    /// `poll` does.
    pub fn set_pads(&mut self, state: [Option<PadState>; pad::SLOTS]) {
        self.pads.state = state;
        self.give_pads();
    }

    /// Update the menu's reservations before polling or returning to play. A newly assigned guest
    /// stops driving the host immediately, even during the delay before spawning.
    pub(crate) fn reserve_lab_devices(&mut self, guests: impl IntoIterator<Item = LabGuest>) {
        let mut selected = [false; pad::SLOTS];
        let mut keyboard_selected = false;
        for guest in guests {
            match guest {
                LabGuest::Pad(k) if k < pad::SLOTS => selected[k] = true,
                LabGuest::Pad(_) => {}
                LabGuest::KeyboardMouse => keyboard_selected = true,
            }
        }
        let mut keyboard_reserved = keyboard_selected;
        let mut reserved = selected;
        for d in self.slots.iter().flatten() {
            keyboard_reserved |= d.kind == DeviceKind::Kbm;
            if let DeviceKind::Pad(k) = d.kind
                && let Some(slot) = reserved.get_mut(k)
            {
                *slot = true;
            }
        }
        self.lab_guests = Some(LabDevices { selected, reserved, keyboard_selected, keyboard_reserved });
        if let Some(k) = self.main
            && reserved[k]
        {
            self.pads.rumble(k, 0., 0.);
            self.main = None;
            self.main_used = None;
            self.stick_at = None;
            self.sandbox_pad = None;
            if let Some(host) = self.device(0) {
                host.pad = None;
            }
        }
        // A new keyboard-and-pad device starts with gamepad labels, even if a guest took the only pad.
        if self.main.is_none()
            && reserved.contains(&true)
            && let Some(host) = self.device(0)
            && host.kind == DeviceKind::KbmPad0
            && host.last_interaction == 0
        {
            host.last_interaction = 1;
        }
    }

    /// The script feeds its own menu samples, so it must also skip the active and pending guests.
    pub(crate) fn lab_pad_reserved(&self, id: usize) -> bool {
        self.lab_guests.as_ref().is_some_and(|g| g.reserved.get(id) == Some(&true))
    }

    /// A disconnected host can still get back to the menu and remove a keyboard guest.
    pub(crate) fn lab_keyboard_reserved(&self) -> bool {
        self.main.is_some() && self.lab_guests.as_ref().is_some_and(|g| g.keyboard_reserved)
    }

    /// Prefer a spare pad. With one controller, split the host's default pair,
    /// keeping the device they used to play. A removed guest can change seats.
    pub(crate) fn lab_guest_device(&self, keyboard_host: bool) -> Option<LabGuest> {
        let g = self.lab_guests.as_ref()?;
        if let Some(k) =
            (0..pad::SLOTS).find(|&k| self.pads.state[k].is_some() && !g.selected[k] && Some(k) != self.main)
        {
            return Some(LabGuest::Pad(k));
        }
        let main = self.main?;
        if g.keyboard_selected {
            return None;
        }
        Some(if keyboard_host && !g.keyboard_reserved { LabGuest::Pad(main) } else { LabGuest::KeyboardMouse })
    }

    /// After leaving the Lab the menus can use any connected pad again, even before the next match seats players.
    pub(crate) fn release_lab_pads(&mut self) {
        if self.lab_guests.take().is_some() {
            for slot in &mut self.slots {
                if let Some(d) = slot {
                    match d.kind {
                        DeviceKind::Pad(_) | DeviceKind::Kbm => *slot = None,
                        DeviceKind::MainPad => d.kind = DeviceKind::KbmPad0,
                        _ => {}
                    }
                }
            }
        }
    }

    /// The keyboard and mouse player's pad, if one is available.
    pub fn main_pad(&self) -> Option<usize> {
        self.main
    }

    /// The main pad chosen at a poll: the one it was while it is connected (the lowest controller id with a pad
    /// otherwise), until a button goes down on another one after the main pad was idle for MAIN_PAD_IDLE. A stick
    /// alone takes nothing over (one that drifts would), nor does a press while the main pad is in use: a pad that
    /// another program also shows as a virtual one is two pads with the same presses, and one of them is to be read.
    /// A match with a pad device of its own (Local Play) keeps the main pad: the other pads are its players'.
    // Deviation: the build's player 0 reads controller id 0 alone, so a virtual or unused pad that took id 0 leaves
    // the player's own pad unread.
    fn choose_main(&mut self, now: std::time::Instant) {
        let mut state = self.pads.state;
        if let Some(guests) = &self.lab_guests {
            // Only the host's candidate list changes. Guest devices still read the raw states.
            for (pad, reserved) in state.iter_mut().zip(guests.reserved) {
                if reserved {
                    *pad = None;
                }
            }
        }
        if self.main.is_none_or(|k| state[k].is_none()) {
            self.main = state.iter().position(Option::is_some);
            self.main_used = None;
        }
        let Some(main) = self.main else { return };
        let in_use = state[main].is_some_and(|p| {
            p.buttons != 0
                || p.lx.abs().max(p.ly.abs()) > LEFT_STICK_DEAD_ZONE
                || p.rx.abs().max(p.ry.abs()) > RIGHT_STICK_DEAD_ZONE
        });
        if in_use {
            self.main_used = Some(now);
            return;
        }
        if self.main_used.is_some_and(|t| now.duration_since(t) < MAIN_PAD_IDLE)
            || (self.lab_guests.is_none() && self.slots.iter().flatten().any(|d| matches!(d.kind, DeviceKind::Pad(_))))
        {
            return;
        }
        let pressed = |k: usize| state[k].is_some_and(|p| p.buttons & !self.pads_down[k].0 != 0);
        if let Some(k) = (0..pad::SLOTS).find(|&k| k != main && pressed(k)) {
            // (the pad left behind would keep its motors running)
            self.pads.rumble(main, 0.0, 0.0);
            self.main = Some(k);
            self.main_used = Some(now);
        }
    }

    fn give_pads(&mut self) {
        self.choose_main(std::time::Instant::now());
        let mut main = self.main.and_then(|k| self.pads.state[k]);
        if let Some(mut held) = self.sandbox_pad.take()
            && Some(held.slot) == self.main
            && let Some(p) = &mut main
        {
            held.filter(p);
            if held.buttons != 0 || held.left || held.right {
                self.sandbox_pad = Some(held);
            }
        }
        for d in self.slots.iter_mut().flatten() {
            let (slot, state) = match d.kind {
                DeviceKind::Kbm | DeviceKind::Keyboard(_) => (None, None),
                DeviceKind::KbmPad0 | DeviceKind::MainPad => (self.main, main),
                DeviceKind::Pad(k) => (Some(k), self.pads.state.get(k).copied().flatten()),
            };
            let owner = slot.and_then(|i| self.pads.owner.get(i).copied().flatten());
            if d.pad_owner != owner {
                // A waiting pad can take a vacated slot in this very poll, with no neutral tick.
                // Keep pad_prev for the old releases, but determine the new stick direction afresh.
                d.rs_tilted = false;
                d.pad_down = 0;
                d.stick_up_prev = false;
                d.pad_owner = owner;
            }
            d.pad = state;
        }
        for k in 0..pad::SLOTS {
            let p = self.pads.state[k];
            self.pad_touches(k, p);
        }
    }

    /// Pad `k`'s poll as the window's record: a button or a left stick key going down is a touch; a stick past its
    /// dead zone makes the mouse moves of the next STICK_MOUSE_GRACE s the stick's. Only the pad of menu player 0
    /// counts (a pad no local player holds is not read; the cursor and the last device are player 0's).
    // Deviation: the usual stick-moved test checks the left stick at the menus' 0.25 and the right at Detect Scroll's
    // 0.15;
    // here each stick at the engine's own dead zone (7849 / 8689 of 32767, past which its analog event comes every
    // frame), so a right stick that rests a little off centre does not keep the mouse from the menus.
    fn pad_touches(&mut self, k: usize, p: Option<PadState>) {
        let Some(p) = p else {
            self.pads_down[k] = (0, 0);
            return;
        };
        let (was_buttons, was_stick) = self.pads_down[k];
        let mine = self.player_0s(InputSource::Pad(k));
        let mut stick = 0u8;
        for (bit, &(axis, sign, _)) in STICK_KEYS.iter().enumerate() {
            if (if axis == 1 { p.ly } else { p.lx }) * sign > LEFT_STICK_DEAD_ZONE {
                stick |= 1 << bit;
            }
        }
        self.pads_down[k] = (p.buttons, stick);
        if !mine {
            return;
        }
        for (i, key) in PAD_BUTTONS.iter().enumerate() {
            if p.buttons & !was_buttons & (1 << i) != 0 {
                self.touches.push(Touch::Key(key));
            }
        }
        for (bit, &(_, _, key)) in STICK_KEYS.iter().enumerate() {
            if stick & !was_stick & (1 << bit) != 0 {
                self.touches.push(Touch::Key(key));
            }
        }
        if stick != 0 || p.rx.abs() > RIGHT_STICK_DEAD_ZONE || p.ry.abs() > RIGHT_STICK_DEAD_ZONE {
            self.stick_at = Some(std::time::Instant::now());
        }
    }

    /// The controller id a player's device rumbles, if it has a pad now.
    pub fn pad_slot(&self, slot: usize) -> Option<usize> {
        let d = self.slots.get(slot)?.as_ref()?;
        match d.kind {
            DeviceKind::Kbm | DeviceKind::Keyboard(_) => None,
            DeviceKind::KbmPad0 | DeviceKind::MainPad => self.main,
            DeviceKind::Pad(k) => self.pads.state.get(k)?.map(|_| k),
        }
    }

    /// The player's pad is a PlayStation one (its buttons go by other names).
    pub fn sony_pad(&self, slot: usize) -> bool {
        self.pad_slot(slot).is_some_and(|id| self.pads.is_sony(id))
    }

    /// The pads' rumble sender.
    pub fn pads_mut(&mut self) -> &mut Pads {
        &mut self.pads
    }

    /// Every player slot with a device.
    pub fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        self.slots.iter().enumerate().filter(|(_, d)| d.is_some()).map(|(i, _)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_data::InputDefaults;

    fn devices() -> Devices {
        let mut d = InputDefaults::default();
        let row: indexmap::IndexMap<String, Vec<String>> = [
            ("Attack", vec!["J", "Gamepad_FaceButton_Left", "LeftMouseButton"]),
            ("Jump", vec!["SpaceBar", "Gamepad_FaceButton_Bottom"]),
            ("Left", vec!["A", "Gamepad_DPad_Left"]),
            ("Up Attack", vec!["I"]),
        ]
        .into_iter()
        .map(|(a, k)| (a.to_owned(), k.into_iter().map(str::to_owned).collect()))
        .collect();
        d.rows.insert("Default-P0".into(), row);
        Devices::new(Bindings::new(&d), &[(0, DeviceKind::KbmPad0, 0)])
    }

    #[test]
    fn a_mouse_move_makes_the_mouse_the_last_interaction() {
        let mut d = devices();
        d.key("J", true);
        assert_eq!(d.get(0).unwrap().last_interaction, 1);
        d.mouse_moved(1.0);
        assert_eq!(d.get(0).unwrap().last_interaction, 1);
        d.mouse_moved(3.0);
        assert_eq!(d.get(0).unwrap().last_interaction, 2);
        // (a move while the pad's stick is out is the stick's)
        d.key("J", true);
        d.set_pads([Some(PadState { lx: 0.8, ..PadState::default() }), None, None, None]);
        d.mouse_moved(30.0);
        assert_eq!(d.get(0).unwrap().last_interaction, 1);
    }

    #[test]
    fn a_rebind_reaches_the_seated_device_and_lets_its_held_keys_go() {
        let mut d = devices();
        let held = |d: &Devices| d.get(0).unwrap().held.has(Action::Attack);
        d.key("J", true);
        assert!(held(&d));
        // Attack from J to K, as the Controls screen edits the bindings
        let mut b = (*d.get(0).unwrap().bindings).clone();
        b.remove_action_mapping("Attack-P0", "J");
        b.add_action_mapping("Attack-P0", "K");
        d.rebind(&b);
        assert!(!held(&d), "the old key's hold is let go");
        d.key("J", false);
        d.key("J", true);
        assert!(!held(&d), "the old key is Attack's no more");
        d.key("K", true);
        assert!(held(&d));
    }

    /// The window's record as the menus' pointer takes it (app.rs, a frame no screen took input in).
    fn record(d: &mut Devices, p: &mut mvs_ui::menu::input::Pointer) {
        p.touched(&d.take_touches());
    }

    fn pad(buttons: u16, lx: f64) -> [Option<PadState>; pad::SLOTS] {
        [Some(PadState { buttons, lx, ..PadState::default() }), None, None, None]
    }

    #[test]
    fn a_mouse_move_after_a_pad_makes_the_mouse_the_last_interaction() {
        let mut d = devices();
        let mut p = mvs_ui::menu::input::Pointer::default();
        d.set_pads(pad(1, 0.0));
        assert_eq!(d.take_touches(), [Touch::Key(PAD_BUTTONS[0])]);
        d.set_pads(pad(1, 0.0));
        assert!(d.take_touches().is_empty(), "a button held is no new touch");
        d.set_pads(pad(0, 0.0));
        d.set_pads(pad(1, 0.0));
        record(&mut d, &mut p);
        assert_eq!(p.interaction.last_type, 0);
        // no stick out: the move is the mouse's
        assert!(d.mouse_moved(30.0));
        record(&mut d, &mut p);
        assert_eq!(p.interaction.last_type, 2);
    }

    #[test]
    fn a_pad_stick_after_the_mouse_makes_the_pad_the_last_interaction() {
        let mut d = devices();
        let mut p = mvs_ui::menu::input::Pointer::default();
        assert!(d.mouse_moved(30.0));
        record(&mut d, &mut p);
        assert_eq!(p.interaction.last_type, 2);
        // a stick inside its dead zone is no touch
        d.set_pads(pad(0, 0.2));
        assert!(d.take_touches().is_empty());
        d.set_pads(pad(0, 0.8));
        assert_eq!(d.take_touches(), [Touch::Key("Gamepad_LeftStick_Right")]);
        d.set_pads(pad(0, 0.0));
        d.set_pads(pad(0, 0.8));
        record(&mut d, &mut p);
        assert_eq!(p.interaction.last_type, 0);
        // a mouse move inside the stick's grace is the stick's own (a pointer layer of the OS or Steam): dropped
        assert!(!d.mouse_moved(30.0));
        assert!(d.take_touches().is_empty());
    }

    #[test]
    fn a_key_after_a_pad_makes_the_keyboard_the_last_interaction() {
        let mut d = devices();
        let mut p = mvs_ui::menu::input::Pointer::default();
        d.set_pads(pad(1, 0.0));
        d.key("F1", true);
        let touches = d.take_touches();
        assert_eq!(touches, [Touch::Key(PAD_BUTTONS[0]), Touch::Key("F1")]);
        // (the menus' cursor mode as a mouse move in a menu left it)
        p.interaction = mvs_ui::menu::manager::Interaction { last_type: 2, input_type: 2, cursor_mode: true };
        p.touched(&touches);
        // Play changes the device type alone. Opening Lab Tools with F1 still shows the cursor.
        assert_eq!(
            p.interaction,
            mvs_ui::menu::manager::Interaction { last_type: 1, input_type: 2, cursor_mode: true }
        );
        // a held key's repeat is no touch
        d.key("F1", true);
        assert!(d.take_touches().is_empty());
    }

    #[test]
    fn local_play_pad_movement_does_not_block_another_players_mouse() {
        use mvs_ui::menu::local_play_match::{listen_pads, set_last_menu_device, toggle_multi_input};
        let mut d = devices();
        set_last_menu_device(InputSource::Pad(0));
        toggle_multi_input(true);
        listen_pads(true);
        d.set_pads(pad(0, 0.9));
        assert!(d.mouse_moved(30.0));
        // Begin Match: the screen closes, its players keep their devices
        listen_pads(false);
        d.set_pads(pad(0, 0.9));
        assert!(!d.mouse_moved(30.0), "in the match the move is the stick's own again");
        toggle_multi_input(false);
        set_last_menu_device(InputSource::Kbm);
        toggle_multi_input(true);
        listen_pads(true);
        d.set_pads(pad(0, 0.9));
        assert!(d.mouse_moved(30.0));
        listen_pads(false);
        toggle_multi_input(false);
    }

    #[test]
    fn a_pad_no_menu_player_holds_touches_nothing() {
        let mut d = devices();
        // a second pad, no menu player's ('kbm+pad0' holds the first, in use): its presses and its stick's drift are
        // not read
        d.set_pads([Some(PadState { buttons: 2, ..PadState::default() }), Some(PadState::default()), None, None]);
        d.take_touches();
        d.set_pads([
            Some(PadState::default()),
            Some(PadState { buttons: 1, lx: 0.9, ..PadState::default() }),
            None,
            None,
        ]);
        assert!(d.take_touches().is_empty());
        assert!(d.mouse_moved(30.0), "the second pad's stick keeps no mouse move from the menus");
    }

    fn pressed(buttons: u16) -> Option<PadState> {
        Some(PadState { buttons, ..PadState::default() })
    }

    #[test]
    fn a_press_on_another_pad_takes_over_from_an_idle_one() {
        let mut d = devices();
        // (an unused pad with the lowest id, and the player's own)
        d.set_pads([pressed(0), pressed(0), None, None]);
        assert_eq!(d.main_pad(), Some(0));
        d.set_pads([pressed(0), Some(PadState { lx: 0.9, ..PadState::default() }), None, None]);
        assert_eq!(d.main_pad(), Some(0), "a stick alone takes nothing over");
        d.set_pads([pressed(0), pressed(1), None, None]);
        assert_eq!((d.main_pad(), d.pad_slot(0)), (Some(1), Some(1)));
        assert_eq!(d.device(0).unwrap().pad, pressed(1), "the press that takes over is read");
        // (it stays the player's after its release and for the next match; unplugged, the other pad is)
        d.set_pads([pressed(0), pressed(0), None, None]);
        d.seat(Bindings::default(), &[(0, DeviceKind::KbmPad0, 0)]);
        assert_eq!(d.main_pad(), Some(1));
        d.set_pads([pressed(0), None, None, None]);
        assert_eq!(d.main_pad(), Some(0));
        d.set_pads([None; 4]);
        assert_eq!(d.main_pad(), None);
    }

    #[test]
    fn one_pad_shown_as_two_is_read_once() {
        let mut d = devices();
        d.set_pads([pressed(0), pressed(0), None, None]);
        // (the second shows each press a poll before the first)
        for buttons in [[0, 1], [1, 1], [1, 0], [0, 0], [0, 1], [1, 1], [0, 0]] {
            d.set_pads([pressed(buttons[0]), pressed(buttons[1]), None, None]);
            assert_eq!(d.main_pad(), Some(1));
        }
    }

    #[test]
    fn the_main_pad_is_kept_while_in_use_and_until_it_was_idle_for_a_while() {
        let mut d = devices();
        let t = std::time::Instant::now();
        let mut at = |state: [Option<PadState>; pad::SLOTS], ms: u64| {
            d.pads.state = state;
            d.choose_main(t + std::time::Duration::from_millis(ms));
            for (k, p) in state.iter().enumerate() {
                d.pads_down[k] = (p.map_or(0, |p| p.buttons), 0);
            }
            d.main_pad()
        };
        let held = Some(PadState { lx: -0.8, ..PadState::default() });
        assert_eq!(at([held, pressed(0), None, None], 0), Some(0));
        assert_eq!(at([held, pressed(0), None, None], 3000), Some(0));
        assert_eq!(at([held, pressed(1), None, None], 3010), Some(0), "a held stick is use");
        assert_eq!(at([pressed(0), pressed(0), None, None], 3020), Some(0));
        assert_eq!(at([pressed(0), pressed(1), None, None], 3900), Some(0), "idle too short");
        assert_eq!(at([pressed(0), pressed(1), None, None], 5000), Some(0), "a held button is no press");
        assert_eq!(at([pressed(0), pressed(0), None, None], 5010), Some(0));
        assert_eq!(at([pressed(0), pressed(1), None, None], 5020), Some(1));
    }

    /// `devices()`'s bindings with these humans.
    fn seated(humans: &[(usize, DeviceKind, usize)]) -> Devices {
        let mut d = devices();
        let b = d.get(0).unwrap().bindings.as_ref().clone();
        d.seat(b, humans);
        d
    }

    fn attacks(d: &Devices, slot: usize) -> bool {
        d.get(slot).unwrap().held.has(Action::Attack)
    }

    #[test]
    fn two_keyboards_drive_their_own_local_play_players() {
        let mut d =
            seated(&[(0, DeviceKind::Kbm, 0), (1, DeviceKind::Keyboard(1), 1), (2, DeviceKind::Keyboard(2), 2)]);
        // each keyboard reads set P0's keys: J is Attack on every one
        d.key_on(1, "J", true);
        assert_eq!([0, 1, 2].map(|s| attacks(&d, s)), [false, true, false]);
        // the same key on another keyboard is that keyboard's press, no repeat, and its release lets go of its own
        d.key_on(2, "J", true);
        assert!(d.get(2).unwrap().tapped.has(Action::Attack));
        d.key_on(1, "J", false);
        assert_eq!([0, 1, 2].map(|s| attacks(&d, s)), [false, false, true]);
        // a key no keyboard sent (an injected one: keyboard 0) is 'kbm''s player's
        d.key("J", true);
        assert!(attacks(&d, 0));
        // the mouse is 'kbm''s
        d.mouse("LeftMouseButton", true);
        assert_eq!(d.get(0).unwrap().last_interaction, 2);
        assert_eq!(d.get(1).unwrap().last_interaction, 1);
        // a keyboard no player holds as its own (a mouse's keyboard interface, one never pressed on the Local Play
        // screen) is 'kbm''s player's
        d.key_on(3, "A", true);
        assert!(d.get(0).unwrap().held.has(Action::Dir(DirKey::Left)));
        assert!((1..3).all(|s| !d.get(s).unwrap().held.has(Action::Dir(DirKey::Left))));
        assert_eq!((d.keyboard_slot(3), d.keyboard_slot(2)), (Some(0), Some(2)));
        d.blur();
        assert!((0..3).all(|s| !attacks(&d, s)), "a blur lets every keyboard's keys go");
    }

    #[test]
    fn outside_local_play_every_keyboard_is_the_one_device() {
        let mut d = devices();
        d.key_on(2, "J", true);
        assert!(attacks(&d, 0));
        d.key_on(1, "A", true);
        assert!(d.get(0).unwrap().held.has(Action::Dir(DirKey::Left)));
        assert_eq!(d.take_touches(), [Touch::Key("J"), Touch::Key("A")], "player 0's touches");
    }

    #[test]
    fn local_play_pads_stay_their_players() {
        let mut d = Devices::new(Bindings::default(), &[(0, DeviceKind::Pad(0), 0), (1, DeviceKind::Pad(1), 1)]);
        d.set_pads([pressed(0), pressed(0), None, None]);
        d.set_pads([pressed(0), pressed(1), None, None]);
        assert_eq!(d.main_pad(), Some(0));
        assert_eq!((d.pad_slot(0), d.pad_slot(1)), (Some(0), Some(1)));
        assert_eq!((d.device(0).unwrap().pad, d.device(1).unwrap().pad), (pressed(0), pressed(1)));
    }

    #[test]
    fn lab_keyboard_guest_keeps_gameplay_input_without_taking_over_the_host_pad() {
        let mut d = devices();
        d.reserve_lab_devices([]);
        d.set_pads([None, pressed(0), None, None]);
        assert_eq!(d.lab_guest_device(false), Some(LabGuest::KeyboardMouse));
        d.reserve_lab_devices([LabGuest::KeyboardMouse]);
        assert_eq!(d.lab_guest_device(true), None);
        assert!(d.lab_keyboard_reserved());
        let bindings = (*d.get(0).unwrap().bindings).clone();
        d.seat(bindings, &[(0, DeviceKind::MainPad, 0), (2, DeviceKind::Kbm, 3)]);
        d.reserve_lab_devices([LabGuest::KeyboardMouse]);
        d.key("A", true);
        d.mouse("LeftMouseButton", true);
        assert!(d.take_touches().is_empty());
        d.set_pads([None, pressed(1), None, None]);
        assert_eq!(d.pad_slot(0), Some(1));
        assert_eq!(d.keyboard_slot(0), Some(2));
        assert!(!d.take_touches().is_empty());
        let host = d.device(0).unwrap().read();
        assert!(host.jump && !host.attack && host.x == 0.);
        d.resume_sandbox();
        let guest = d.device(2).unwrap().read();
        assert!(!guest.jump && guest.attack && guest.x < 0.);
        d.set_pads([None; pad::SLOTS]);
        assert!(!d.lab_keyboard_reserved(), "escape route when the host pad disconnects");
        d.resume_sandbox();
        d.key("A", false);
        assert_eq!(d.device(2).unwrap().read().x, 0., "the guest can release a direction in the editor");
        d.set_pads([None, pressed(0), None, pressed(0)]);
        assert!(d.lab_keyboard_reserved());
        assert_eq!(d.lab_guest_device(false), Some(LabGuest::Pad(3)));
        d.release_lab_pads();
        assert_eq!(d.keyboard_slot(0), Some(0));
        assert!(d.get(2).is_none());
    }

    #[test]
    fn lab_guests_can_take_the_keyboard_hosts_only_pad_without_controlling_the_menu() {
        let mut d = devices();
        d.reserve_lab_devices([]);
        d.set_pads([None, pressed(0), None, None]);
        assert_eq!(d.lab_guest_device(false), Some(LabGuest::KeyboardMouse));
        assert_eq!(d.lab_guest_device(true), Some(LabGuest::Pad(1)));
        d.reserve_lab_devices([LabGuest::Pad(1)]);
        assert_eq!(d.pad_slot(0), None);
        assert_eq!(d.get(0).unwrap().last_interaction, 1, "keyboard labels for the host");
        assert!(d.get(0).unwrap().pad.is_none());
        d.set_pads([None, Some(PadState { buttons: 4, lx: 0.9, ..Default::default() }), None, None]);
        assert!(d.take_touches().is_empty());
        assert!(d.mouse_moved(30.));
        assert_eq!(d.lab_guest_device(true), None);
        assert_eq!(d.main_pad(), None);
        let host = d.device(0).unwrap().read();
        assert!(!host.attack && host.x == 0.);
        d.set_pads([pressed(0), pressed(0), None, pressed(0)]);
        assert_eq!(d.main_pad(), Some(0));
        assert_eq!(d.lab_guest_device(true), Some(LabGuest::Pad(3)), "prefer a spare pad");
        assert_eq!(d.lab_guest_device(false), Some(LabGuest::Pad(3)));
        d.reserve_lab_devices([LabGuest::Pad(1), LabGuest::Pad(3)]);
        d.set_pads([pressed(0), pressed(0), None, pressed(1)]);
        assert_eq!(d.main_pad(), Some(0), "a pending guest never takes over an idle host");
    }

    #[test]
    fn lab_guests_keep_their_pads_across_disconnects_and_roster_changes() {
        let mut d = devices();
        d.set_pads([pressed(0), pressed(0), None, None]);
        let seats = [(0, DeviceKind::KbmPad0, 0), (2, DeviceKind::Pad(0), 1)];
        d.seat(Bindings::default(), &seats);
        d.reserve_lab_devices([]);
        assert_eq!(d.main_pad(), None, "the remembered main is now a guest");
        d.reserve_lab_devices([LabGuest::Pad(0)]);
        d.set_pads([pressed(4), pressed(0), None, None]);
        assert_eq!((d.pad_slot(0), d.pad_slot(2)), (Some(1), Some(0)));
        assert_eq!(d.get(2).unwrap().pad, pressed(4));
        d.set_pads([pressed(0), None, None, None]);
        assert_eq!((d.pad_slot(0), d.pad_slot(2)), (None, Some(0)));
        d.set_pads([None, pressed(0), None, None]);
        assert_eq!((d.pad_slot(0), d.pad_slot(2)), (Some(1), None));
        d.set_pads([pressed(1), pressed(0), None, None]);
        assert_eq!((d.pad_slot(0), d.pad_slot(2)), (Some(1), Some(0)));
        d.reserve_lab_devices([]);
        assert_eq!(d.lab_guest_device(false), Some(LabGuest::Pad(0)), "can change the guest's seat");
        assert!(d.lab_pad_reserved(0), "a script's guest stays out of the host's menus until the swap");
        d.set_pads([pressed(1), None, None, None]);
        assert_eq!(d.main_pad(), None, "the previous guest still plays until the roster swap");
        d.release_lab_pads();
        assert!(!d.lab_pad_reserved(0));
        d.set_pads([pressed(0), None, None, None]);
        assert_eq!((d.main_pad(), d.pad_slot(2)), (Some(0), None));
    }

    #[test]
    fn a_press_on_the_pause_menu_is_no_game_press_after_the_resume() {
        let mut d = devices();
        // a click on Resume (the left button is Attack's) and a key, while the match is paused (no read)
        d.mouse("LeftMouseButton", true);
        d.mouse("LeftMouseButton", false);
        d.key("J", true);
        d.key("J", false);
        d.resume_all();
        let i = d.device(0).unwrap().read();
        assert!(!i.attack, "no Attack on the first tick after the resume");
        // (without the resume the click is the game's)
        d.mouse("LeftMouseButton", true);
        d.mouse("LeftMouseButton", false);
        assert!(d.device(0).unwrap().read().attack);
    }

    #[test]
    fn sandbox_ignores_held_menu_keys_until_release() {
        let mut d = devices();
        d.key_on(2, "J", true);
        d.key("SpaceBar", true);
        d.resume_sandbox();
        assert!(d.key_held("SpaceBar"), "the menu still sees the hold");
        d.key_on(2, "J", true);
        d.key("SpaceBar", true);
        d.key("A", true);
        let i = d.device(0).unwrap().read();
        assert!(!i.jump && !i.attack && i.x < 0., "repeats stay out, a fresh direction works");

        d.key("J", true);
        d.key_on(2, "J", false);
        let i = d.device(0).unwrap().read();
        assert!(i.attack && i.force_release.is_none(), "the menu key cannot release a new attack");
        d.key("SpaceBar", false);
        d.key("SpaceBar", true);
        assert!(d.device(0).unwrap().read().jump);
        d.resume_sandbox();
        d.blur();
        d.key("J", true);
        assert!(d.device(0).unwrap().read().attack);
    }

    #[test]
    fn sandbox_holds_only_the_menu_buttons_and_sticks() {
        let mut d = devices();
        d.set_pads(pad(1, -1.));
        d.resume_sandbox();
        d.set_pads(pad(1 | 4, -1.));
        let i = d.device(0).unwrap().read();
        assert!(!i.jump && i.attack && i.x == 0.);
        assert_eq!(d.pads.state, pad(1 | 4, -1.), "menus still see the physical pad");
        d.set_pads(pad(0, 0.));
        d.set_pads(pad(1, -1.));
        let i = d.device(0).unwrap().read();
        assert!(i.jump && i.x < 0.);

        // A scripted menu may hand off before the game's first poll.
        let mut d = devices();
        d.script_pads(Some(PadState::of_page([0., -1., 1., 0.], 1)));
        d.resume_sandbox();
        d.poll();
        let i = d.device(0).unwrap().read();
        assert!(!i.jump && !i.attack && i.y == 0.);
        d.script_pads(None);
        d.poll();
        d.script_pads(pressed(1));
        d.poll();
        assert!(d.device(0).unwrap().read().jump, "reconnecting clears the mask");
    }

    #[test]
    fn lab_tools_capture_only_the_hosts_pad() {
        let mut d = seated(&[(0, DeviceKind::KbmPad0, 0), (1, DeviceKind::Pad(1), 0)]);
        d.reserve_lab_devices([LabGuest::Pad(1)]);
        d.set_pads([pressed(1), pressed(4), None, None]);
        d.resume_sandbox();
        assert_eq!(d.get(1).unwrap().pad, pressed(4));
        d.set_pads([pressed(1), pressed(4), None, None]);
        assert!(!d.device(0).unwrap().read().jump);
        assert!(d.device(1).unwrap().read().attack);
    }

    #[test]
    fn a_click_the_lab_tools_took_is_no_game_press() {
        let mut d = devices();
        d.mouse("LeftMouseButton", true);
        d.resume_sandbox();
        assert!(!d.device(0).unwrap().read().attack);
        d.mouse("LeftMouseButton", false);
        assert!(!d.device(0).unwrap().read().attack);
        d.mouse("LeftMouseButton", true);
        assert!(d.device(0).unwrap().read().attack);
    }

    #[test]
    fn a_tap_inside_a_tick_registers_once() {
        let mut d = devices();
        d.key("J", true);
        d.key("J", false);
        let i = d.device(0).unwrap().read();
        assert!(i.attack);
        assert_eq!(i.force_release, Some(AttackBtn::Attack));
        assert_eq!(i.order.unwrap().iter().collect::<Vec<_>>(), [Btn::Attack]);
        let i = d.device(0).unwrap().read();
        assert!(!i.attack);
        assert_eq!(i.order.unwrap().len, 0);
    }

    #[test]
    fn a_directional_attack_forces_its_direction() {
        let mut d = devices();
        d.key("I", true);
        let i = d.device(0).unwrap().read();
        assert_eq!((i.force_dir, i.force_press, i.force), (Some(0), Some(AttackBtn::Attack), true));
        assert!(i.attack);

        // Attack-P0 is a fresh press even with Up Attack-P0 still held.
        d.key("J", true);
        let i = d.device(0).unwrap().read();
        assert_eq!((i.force_dir, i.force_press, i.force), (None, None, false));
        assert_eq!(i.order.unwrap().iter().collect::<Vec<_>>(), [Btn::Attack]);
        let held = d.device(0).unwrap().read();
        assert!(held.attack && held.force_press.is_none());
        d.key("J", false);
        let released = d.device(0).unwrap().read();
        assert!(released.attack && released.force_release == Some(AttackBtn::Attack));

        // Release Up Attack, then press Attack before the next read. The new press wins.
        d.key("I", false);
        d.key("J", true);
        let switched = d.device(0).unwrap().read();
        assert_eq!(switched.order.unwrap().iter().collect::<Vec<_>>(), [Btn::Attack]);
        assert!(switched.attack && switched.force_release.is_none());
        assert_eq!(switched.order.unwrap().repressed, Some(AttackBtn::Attack));
        d.key("J", false);
        d.device(0).unwrap().read();
        // A fresh right-stick tilt keeps its direction even with an ordinary press on the same tick.
        d.key("J", true);
        let dev = d.device(0).unwrap();
        dev.pad = Some(PadState { rx: 1.0, ..PadState::default() });
        let i = dev.read();
        assert_eq!((i.force_dir, i.force_press, i.force), (Some(2), Some(AttackBtn::Attack), true));
        d.key("J", false);
        d.device(0).unwrap().read();
        d.mouse("LeftMouseButton", true);
        let i = d.device(0).unwrap().read();
        assert_eq!(i.order.unwrap().iter().collect::<Vec<_>>(), [Btn::Attack]);
        d.mouse("LeftMouseButton", false);
        d.mouse("LeftMouseButton", true);
        let i = d.device(0).unwrap().read();
        assert!(i.attack && i.force_release.is_none());
    }

    #[test]
    fn unplugging_clears_the_right_stick_and_a_new_pad_can_tilt_at_once() {
        let mut d = devices();
        let dev = d.device(0).unwrap();
        dev.pad = Some(PadState { rx: 1., ..PadState::default() });
        assert_eq!(dev.read().force_dir, Some(2));
        dev.pad = None;
        let release = dev.read();
        assert_eq!(release.force_release, Some(AttackBtn::Attack));
        assert_eq!(release.rsx.unwrap_or_default(), 0.);
        dev.pad = Some(PadState { rx: -1., ..PadState::default() });
        assert_eq!(dev.read().force_dir, Some(3));
    }

    #[test]
    fn attack_and_special_keep_their_own_direction_in_either_order() {
        let mut d = devices();
        let mut b = (*d.get(0).unwrap().bindings).clone();
        b.add_action_mapping("Left Special-P0", "F9");
        b.add_action_mapping("Neutral Special-P0", "F10");
        d.rebind(&b);
        for (special, dir) in [("F9", 3), ("F10", 4)] {
            for (keys, order) in
                [(["I", special], [Btn::Attack, Btn::Special]), ([special, "I"], [Btn::Special, Btn::Attack])]
            {
                for key in keys {
                    d.key(key, true);
                }
                let i = d.device(0).unwrap().read();
                assert_eq!(i.order.unwrap().iter().collect::<Vec<_>>(), order);
                assert_eq!(i.press_dir(AttackBtn::Attack), Some((0, true)));
                assert_eq!(i.press_dir(AttackBtn::Special), Some((dir, dir != 4)));
                let held = d.device(0).unwrap().read();
                assert!(held.attack && held.special && held.force_dir.is_none() && held.other_force_dir.is_none());
                for key in keys {
                    d.key(key, false);
                }
                d.device(0).unwrap().read();
            }
        }
    }

    #[test]
    fn the_pad_moves_the_stick_and_presses() {
        let mut d = devices();
        d.key("A", true);
        let dev = d.device(0).unwrap();
        assert_eq!(dev.read().x, -1.0);
        dev.pad = Some(PadState { buttons: 1, lx: 1.0, ..PadState::default() });
        let i = dev.read();
        assert_eq!(i.x, 1.0);
        assert!(i.axis && i.jump);
        dev.pad = Some(PadState::default());
        let i = dev.read();
        // (pad mode: the centred stick writes 0 over the held key)
        assert_eq!(i.x, 0.0);
        assert!(!i.jump);
    }

    #[test]
    fn a_pad_button_bound_to_a_directional_special_forces_it() {
        let mut d = devices();
        let mut b = (*d.get(0).unwrap().bindings).clone();
        b.add_action_mapping("Up Special-P0", "Gamepad_RightShoulder");
        b.add_action_mapping("Special-P0", "Gamepad_FaceButton_Top");
        d.rebind(&b);
        let dev = d.device(0).unwrap();
        let rb = 1 << PAD_BUTTONS.iter().position(|k| *k == "Gamepad_RightShoulder").unwrap();
        dev.pad = Some(PadState { buttons: rb, ..PadState::default() });
        let i = dev.read();
        assert_eq!((i.force_dir, i.force_press, i.force), (Some(0), Some(AttackBtn::Special), true));
        assert!(i.special);

        let attack = 1 << PAD_BUTTONS.iter().position(|k| *k == "Gamepad_FaceButton_Left").unwrap();
        let special = 1 << PAD_BUTTONS.iter().position(|k| *k == "Gamepad_FaceButton_Top").unwrap();
        dev.pad = Some(PadState { buttons: rb | attack, ..PadState::default() });
        let i = dev.read();
        assert!(i.attack && i.special && i.force_press.is_none(), "Up Special does not repeat Attack");
        dev.pad = Some(PadState { buttons: rb | special, ..PadState::default() });
        let i = dev.read();
        assert_eq!((i.force_dir, i.force_press, i.force), (None, None, false));
        assert_eq!(i.force_release, Some(AttackBtn::Attack));
        assert_eq!(i.order.unwrap().iter().collect::<Vec<_>>(), [Btn::Special]);
        let held = dev.read();
        assert!(held.special && held.force_press.is_none());
        dev.pad = Some(PadState { buttons: rb, ..PadState::default() });
        let released = dev.read();
        assert!(released.special && released.force_release == Some(AttackBtn::Special));
        dev.pad = Some(PadState { buttons: special, ..PadState::default() });
        let switched = dev.read();
        assert!(switched.special && switched.force_release.is_none());
        assert_eq!(switched.order.unwrap().repressed, Some(AttackBtn::Special));

        dev.pad = Some(PadState::default());
        let i = dev.read();
        assert_eq!(i.force_release, Some(AttackBtn::Special));
        assert!(dev.is_game_pad_key, "the release of a pad special counts for the rumble");

        // The pad releases two actions in one poll. Up Special still holds the Special level.
        dev.pad = pressed(rb | special | attack);
        dev.read();
        dev.pad = pressed(rb);
        let pair = dev.read();
        assert!(pair.special && !pair.attack);
        assert!(pair.released_last(AttackBtn::Attack) && pair.released_last(AttackBtn::Special));
        assert!(!dev.read().released(AttackBtn::Special));
    }

    #[test]
    fn both_releases_can_precede_fresh_presses_in_one_read() {
        let mut d = devices();
        let dev = d.device(0).unwrap();
        let keys = [Action::Special, Action::Attack];
        dev.key_down(&keys, false);
        dev.read();
        dev.key_up(&keys);
        dev.key_down(&keys, false);
        let next = dev.read();
        assert_eq!(next.order.unwrap().iter().collect::<Vec<_>>(), [Btn::Special, Btn::Attack]);
        for button in [AttackBtn::Attack, AttackBtn::Special] {
            assert!(next.released(button) && !next.released_last(button));
        }
    }
}
